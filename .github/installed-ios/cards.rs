use super::*;
use exact_apple_tool::build::delivery::{LinkedExpressions, EXPRESSION_RECORD};
#[allow(dead_code)]
#[path = "signer.rs"]
mod signer;

type Assets = BTreeMap<String, Vec<u8>>;

fn directory(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("CARDS").unwrap()).join(name)
}

fn put(path: &Path, bytes: impl AsRef<[u8]>) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::File::create_new(path)
        .unwrap()
        .write_all(bytes.as_ref())
        .unwrap();
}

fn assets(path: &Path) -> Assets {
    let mut a = Assets::from([
        ("hello.plan".into(), fs::read(path.join("hello.plan")).unwrap()),
        ("evolution.json".into(), br#"{"collections":{},"byte_store":{"min_reader_version":1,"written_version":1},"game_save":null}"#.to_vec()),
    ]);
    let ibc = path.join("app.ibc");
    if ibc.try_exists().unwrap() {
        a.insert("app.ibc".into(), fs::read(ibc).unwrap());
    }
    a
}

fn sum(bytes: &[u8]) -> String {
    encode_hex(sha256(bytes))
}

fn blobs(a: &Assets) -> Assets {
    a.values().map(|b| (sum(b), b.clone())).collect()
}

fn sender(now: u64, origin: &Origin) -> (signer::Fixture, String) {
    let mut f = signer::Fixture::new();
    let rng = ring::rand::SystemRandom::new();
    let key = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
    f.key = Ed25519KeyPair::from_pkcs8(key.as_ref()).unwrap();
    let public_key = f.key.public_key().as_ref().try_into().unwrap();
    let role = exact_trust::RoleKeys {
        threshold: 1,
        keys: vec![exact_trust::PublicKeyEntry {
            key_id: exact_trust::key_id(&public_key),
            public_key,
        }],
    };
    f.root.root = role.clone();
    f.root.targets = role.clone();
    f.root.timestamp = role;
    f.root.issued_at = now - 60;
    f.root.expires_at = now + 86_400;
    f.envelope.target = "ios-arm64".into();
    f.envelope.runtime_abi = 1;
    f.envelope.plan_format = exact_plan::FORMAT_VERSION;
    f.envelope.grants.clear();
    f.envelope.linked_capabilities.clear();
    let boot = json!({
        "domain": f.root.domain,
        "channel": f.root.channel,
        "origin": format!("http://127.0.0.1:{}/metadata.json", origin.port),
        "root_version": f.root.version,
        "root_text": String::from_utf8(f.bootstrap().root_bytes).unwrap(),
        "time_floor": f.root.issued_at,
        "target": f.envelope.target,
        "runtime_abi": 1,
        "plan_format": exact_plan::FORMAT_VERSION,
        "schema_version": signer::SCHEMA,
    });
    (f, boot.to_string())
}

struct Revision {
    dir: PathBuf,
    sequence: u64,
    manifest: String,
    content: Assets,
}

impl Revision {
    fn sign(f: &signer::Fixture, dir: PathBuf, sequence: u64, content: Assets) -> Self {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let issued = now - 10 + sequence;
        let list: Vec<_> = content
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_slice()))
            .collect();
        let manifest = f.manifest(&list);
        let signed = f.signed_with(
            sequence,
            &manifest,
            |head| {
                head.issued_at = issued;
                head.expires_at = now + 3600;
            },
            |stamp| {
                stamp.issued_at = issued;
                stamp.expires_at = now + 3600;
            },
        );
        let metadata = SignedUpdateMetadata {
            root_chain: vec![],
            timestamp: Some(String::from_utf8(signed.timestamp).unwrap()),
            targets: String::from_utf8(signed.targets).unwrap(),
            manifest: String::from_utf8(signed.manifest).unwrap(),
        };
        put(
            &dir.join("update.json"),
            serde_json::to_vec(&metadata).unwrap(),
        );
        put(&dir.join("manifest.json"), &metadata.manifest);
        for (key, bytes) in blobs(&content) {
            put(&dir.join("blobs").join(key), bytes);
        }
        Self {
            dir,
            sequence,
            manifest: sum(metadata.manifest.as_bytes()),
            content,
        }
    }

    fn staged(&self) -> Vec<u8> {
        let stage = self.dir.join("approved");
        for (key, bytes) in blobs(&self.content) {
            assert_eq!(fs::read(stage.join("blobs").join(key)).unwrap(), bytes);
        }
        let saved = fs::read(stage.join("candidate.json")).unwrap();
        let update = fs::read(self.dir.join("update.json")).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&saved).unwrap(),
            serde_json::from_slice::<Value>(&update).unwrap()
        );
        saved
    }
}

fn inspect(app: &Path, exe: &Path, prior: &Revision, next: &Revision, can_stage: bool) {
    let receipt = exe.parent().unwrap().with_file_name(EXPRESSION_RECORD);
    let record_hash = sum(&fs::read(receipt).unwrap());
    let select = format!("{record_hash}:{}", exe.display());

    let push = |name: &str, selection: bool, expect: Option<&str>| -> Value {
        let mut cmd = Command::new(std::env::var_os("PUSHER").unwrap());
        cmd.current_dir(&next.dir)
            .args(["push", "--json", "--bootstrap"])
            .arg(app.join("delivery.json"))
            .arg("--recovery")
            .arg(prior.dir.join("update.json"))
            .arg("--candidate");
        if let Some(approval) = expect {
            cmd.args([
                "update.json",
                "--stage",
                "--out",
                "approved",
                "--expect",
                approval,
            ]);
        } else {
            cmd.args(["manifest.json", "--check"]);
        }
        if selection {
            cmd.args(["--ios-build", &select]);
        }
        let args: Vec<_> = cmd
            .get_args()
            .map(|a| a.to_str().unwrap().to_owned())
            .collect();
        put(
            &next.dir.join(format!("{name}.args.json")),
            serde_json::to_vec(&args).unwrap(),
        );
        let out = cmd.output().unwrap();
        put(&next.dir.join(format!("{name}.stdout")), &out.stdout);
        put(&next.dir.join(format!("{name}.stderr")), &out.stderr);
        let parsed: Value = serde_json::from_slice(&out.stdout).unwrap();
        let ok = !selection || can_stage;
        assert_eq!(
            parsed["exit_code"].as_i64().unwrap(),
            out.status.code().unwrap() as i64
        );
        assert_eq!(out.status.success(), ok, "{parsed}");
        assert_eq!(
            parsed["verdict"],
            if ok { "pass" } else { "findings" },
            "{parsed}"
        );

        let result = &parsed["result"];
        if selection {
            let proof = &result["ios_expressions"];
            assert_eq!(
                proof["status"],
                if ok { "checked" } else { "refused" },
                "{parsed}"
            );
            assert_eq!(proof["missing_uses"] == 0, ok, "{parsed}");
            assert!(proof["not_checked"].to_string().contains("styles"));
            assert_eq!(proof["executable_sha256"], sum(&fs::read(exe).unwrap()));
            assert_eq!(proof["record_sha256"], record_hash);
            assert_eq!(
                proof["bootstrap_sha256"],
                sum(&fs::read(app.join("delivery.json")).unwrap())
            );
            if !ok {
                assert!(
                    parsed["findings"]
                        .to_string()
                        .contains("evaluator.body-unlinked"),
                    "{parsed}"
                );
            }
        }
        result.clone()
    };

    let no_check = push("default", false, None);
    let checked = push("selected", true, None);
    let approval = if can_stage { &checked } else { &no_check }["comparison"]
        .as_str()
        .unwrap();
    push("stage", true, Some(approval));
    if can_stage {
        next.staged();
    } else {
        assert!(!next.dir.join("approved").try_exists().unwrap());
    }
}

// The CLI's own cross-platform unit tests use a fixture executable. Keep this
// mode separate from the simulator test, which always uses the signed product.
fn fixture_record(app: &Path, embedded: &Assets) -> PathBuf {
    let fixture = b"Fixture for testing the CLI arguments on Linux.";
    let plan = exact_plan::Plan::decode(&embedded["hello.plan"]).unwrap();
    let boot = fs::read(app.join("delivery.json")).unwrap();
    let bodies = build::delivery::linked_bodies(&plan, false).unwrap();
    let raw = LinkedExpressions::new(fixture, Some(&boot), bodies);
    let root = app.join("fixture only");
    put(
        &root.join(EXPRESSION_RECORD),
        serde_json::to_vec(&raw).unwrap(),
    );
    let exe = root.join("Card.app/Card");
    put(&exe, fixture);
    exe
}

fn run_card(native: bool, calendar: bool) {
    let (base, offers): (_, &[(&str, bool)]) = if calendar {
        ("today", &[("tomorrow", true)])
    } else {
        (
            "red",
            &[
                ("label", true),
                ("room", true),
                ("blue", true),
                ("condition", false),
                ("padding", false),
                ("safe", false),
            ],
        )
    };
    let root = directory(base);
    let app = root.join("source");
    let prepared = |name: &str| assets(&directory(name).join("compiled"));
    let mut to_serve = BTreeMap::new();
    for (card, selected) in offers {
        if *selected {
            to_serve.extend(blobs(&prepared(card)));
        }
    }
    let origin = Origin::start(to_serve.clone());
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let (f, boot) = sender(now, &origin);
    put(&app.join("delivery.json"), &boot);
    put(&root.join("bootstrap.json"), &boot);

    let product = native.then(|| {
        build::build_app_core_from(
            OPTIONS,
            &format!("issue-4989-{base}"),
            &app.join("app.contract"),
        )
        .unwrap()
    });
    let (embedded, exe) = if let Some(p) = &product {
        let proof = p.bundle.with_file_name(EXPRESSION_RECORD);
        put(&root.join(EXPRESSION_RECORD), fs::read(proof).unwrap());
        (assets(&p.bundle), p.executable.clone())
    } else {
        assert_eq!(std::env::consts::OS, "linux");
        let content = prepared(base);
        let exe = fixture_record(&app, &content);
        (content, exe)
    };
    let comparison: BTreeMap<_, _> = prepared(base)
        .iter()
        .map(|(k, v)| (k.clone(), [sum(v), sum(&embedded[k])]))
        .collect();
    put(
        &root.join("compiled-and-embedded.json"),
        serde_json::to_vec(&comparison).unwrap(),
    );

    let prior = Revision::sign(&f, root.join("prior"), 1, embedded);
    let mut approved = Vec::<Revision>::new();
    let mut approved_blobs = Assets::new();
    for (i, (card, select)) in offers.iter().enumerate() {
        let next = Revision::sign(
            &f,
            root.join("offers").join(card),
            2 + i as u64,
            prepared(card),
        );
        assert_ne!(next.content["hello.plan"], prior.content["hello.plan"]);
        assert_eq!(next.content.contains_key("app.ibc"), calendar);
        assert_eq!(prior.content.contains_key("app.ibc"), calendar);
        if calendar {
            assert_ne!(next.content["app.ibc"], prior.content["app.ibc"]);
        }
        inspect(
            &app,
            &exe,
            if *select {
                approved.last().unwrap_or(&prior)
            } else {
                &prior
            },
            &next,
            *select,
        );
        if *select {
            approved_blobs.extend(blobs(&next.content));
            approved.push(next);
        }
    }
    assert_eq!(to_serve, approved_blobs);
    if let Some(p) = product {
        open_offers(p, &root, &origin, &approved, calendar);
    }
}

#[test]
#[ignore = "Needs the signed feed fixtures"]
fn preflight_with_fixture_bytes() {
    assert_eq!(std::env::consts::OS, "linux");
    run_card(false, false);
    run_card(false, true);
}

#[test]
#[ignore = "Needs the pinned iOS Simulator"]
fn open_the_staged_style() {
    assert_eq!(std::env::consts::OS, "macos");
    run_card(true, false);
}

#[test]
#[ignore = "Needs the pinned iOS Simulator"]
fn open_the_staged_calendar() {
    assert_eq!(std::env::consts::OS, "macos");
    run_card(true, true);
}

fn inventory(path: &Path) -> BTreeMap<String, String> {
    bundle_files(path)
        .iter()
        .map(|(name, data)| (name.clone(), sum(data)))
        .collect()
}

fn verify(path: &Path) {
    assert!(Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(path)
        .status()
        .unwrap()
        .success());
}

fn open_offers(
    product: Product,
    root: &Path,
    origin: &Origin,
    offers: &[Revision],
    calendar: bool,
) {
    let built = inventory(&product.bundle);
    verify(&product.bundle);
    let device = Simulator::fresh_named(if calendar { "Calendar" } else { "Style" }).unwrap();
    device.install(&product).unwrap();
    let id = device.id.clone();
    put(
        &root.join("devices.json"),
        simctl(&["list", "devices", "--json"]).unwrap(),
    );
    let installed = simctl(&["get_app_container", &id, &product.identifier, "app"]).unwrap();
    let installed = Path::new(installed.trim());
    let present = inventory(installed);
    for (k, hash) in &built {
        assert_eq!(&present[k], hash, "{k}");
    }
    verify(installed);
    put(&root.join("device-id"), &id);
    put(
        &root.join("built.json"),
        serde_json::to_vec(&built).unwrap(),
    );
    put(
        &root.join("installed.json"),
        serde_json::to_vec(&present).unwrap(),
    );

    let mut app = Journey {
        device,
        app: product,
        evidence: root.into(),
        launches: 0,
    };
    let mut launches = Vec::new();
    enum Open {
        Stage(usize),
        Accept(usize),
        Refuse { candidate: usize, fallback: usize },
    }
    use Open::*;
    let steps: &[Open] = if calendar {
        &[Stage(0), Accept(0), Accept(0)]
    } else {
        &[
            Stage(0),
            Accept(0),
            Stage(1),
            Accept(1),
            Stage(2),
            Refuse {
                candidate: 2,
                fallback: 1,
            },
        ]
    };
    for (turn, step) in steps.iter().enumerate() {
        let (served, active) = match *step {
            Accept(i) | Stage(i) => (i, i),
            Refuse {
                candidate,
                fallback,
            } => (candidate, fallback),
        };
        let candidate = &offers[served];
        let active = &offers[active];
        origin.serve(candidate.staged());
        let launch = app.launch();
        assert!(!launches.contains(&launch.pid));
        launches.push(launch.pid);
        let label = match (calendar, turn) {
            (true, 0) => "Away",
            (true, _) => "Today",
            (false, 0) => "Today",
            (false, _) => "Home",
        };
        let texts = launch.screen(label);
        if calendar {
            let heading = if turn == 0 { "Calendar" } else { "Diary" };
            let stale = if turn == 0 { "Today" } else { "Away" };
            assert!(texts.iter().any(|t| t == heading) && !texts.iter().any(|t| t == stale));
        } else {
            assert_eq!(launch.texts(), [label]);
            assert_eq!(texts, [label]);
        }
        assert!(alive(launch.pid));
        let dir = root.join(format!("launch-{}", turn + 1));
        put(
            &dir.join("first-frame.json"),
            serde_json::to_vec(&launch.tree).unwrap(),
        );
        put(
            &dir.join("visible.json"),
            fs::read(&launch.tree_path).unwrap(),
        );
        put(&dir.join("process"), launch.pid.to_string());
        let photo = |name: &str| {
            simctl(&[
                "io",
                &id,
                "screenshot",
                "--type=png",
                dir.join(name).to_str().unwrap(),
            ])
            .unwrap();
        };
        photo("on-screen.png");

        let staged = matches!(step, Stage(_));
        let record = app.until("active signed offer", 45, |r| {
            sequence(&r["a"]) == Some(active.sequence)
                && r["a"]["d"] == active.manifest
                && (staged || blessed(r))
        });
        put(&dir.join("boot.json"), record.to_string());
        if matches!(step, Refuse { .. }) {
            assert_eq!(record["q"], 1);
            let entry = fs::read(app.store().join("quarantine-1.json")).unwrap();
            put(&dir.join("quarantine.json"), &entry);
            let saved: Value = serde_json::from_slice(&entry).unwrap();
            assert_eq!(saved["release"]["manifest_sha256"], candidate.manifest);
            assert_eq!(saved["release"]["sequence"], candidate.sequence);
            assert_eq!(saved["reason"], "session-creation");
            assert!(
                launch.log().contains("style.value-unlinked"),
                "{}",
                launch.log()
            );
        } else {
            assert!(!app.store().join("quarantine-1.json").try_exists().unwrap());
        }

        let limit = Instant::now() + Duration::from_secs(30);
        while origin.requests().is_empty() {
            assert!(Instant::now() < limit, "no check after launch");
            thread::sleep(Duration::from_millis(100));
        }
        let reads = origin.requests();
        assert_eq!(reads[0], "/metadata.json");
        if staged {
            for name in ["hello.plan", "app.ibc"] {
                if let Some(bytes) = active.content.get(name) {
                    assert!(reads.contains(&format!("/blobs/{}", sum(bytes))));
                }
            }
        } else {
            assert!(reads.iter().all(|path| path == "/metadata.json"));
        }
        put(
            &dir.join("requests.json"),
            serde_json::to_vec(&reads).unwrap(),
        );

        assert!(alive(launch.pid));
        assert_eq!(launch.screen(label), texts);
        photo("settled.png");
        assert_eq!(inventory(installed), present);
        verify(installed);
        app.stop(&launch);
    }
    assert_eq!(inventory(&app.app.bundle), built);
    put(
        &root.join("opened.json"),
        serde_json::to_vec(&launches).unwrap(),
    );
}
