#[test]
fn appending_tab_keys_does_not_double_a_large_document() {
    let size = 256 * 1024;
    let mut html = vec![b'x'; size];
    crate::tab_keys::emit(&mut html, None, crate::tab_keys::Script::Tabs);
    html.extend_from_slice(super::DOCUMENT_END.as_bytes());
    assert!(html.capacity() < 2 * size);
}

#[test]
fn web_open_reports_publication_progress_without_measuring_compression() {
    use exact_session_host::stage;
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("web");
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/hello");
    let mut design = crate::Design::read_session(
        app.canonicalize().unwrap(),
        std::fs::read_to_string(app.join("app.contract")).unwrap(),
        None,
        String::new(),
        Default::default(),
    );
    stage::write(&dir, "compile").unwrap();
    let result = design.publish(&dir.join("publication"));
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    assert_eq!(result.result["compression_work"]["bytes"], 0);
    assert_eq!(stage::read(&dir).unwrap().name, "publish");
}

#[test]
fn identical_artifacts_share_brotli_measurement() {
    use super::{brotli_bytes, publish};
    let output = tempfile::tempdir().unwrap();
    let out = output.path().join("site");
    let one = b"home and the other route render the same HTML".to_vec();
    let two = b"different route bytes".to_vec();
    let files = [
        ("a.html".into(), one.clone()),
        ("b.html".into(), one.clone()),
        ("c.html".into(), two.clone()),
    ];
    let result = publish(&out, files.clone().into()).unwrap();
    assert_eq!(result.result["compression_work"]["artifacts"], 2);
    assert_eq!(
        result.result["compression_work"]["bytes"],
        one.len() + two.len()
    );
    for ((file, bytes), measured) in files.iter().zip(result.result["files"].as_array().unwrap()) {
        assert_eq!(std::fs::read(out.join(file)).unwrap(), *bytes);
        assert_eq!(measured["brotli"], brotli_bytes(bytes).unwrap());
    }
    assert_eq!(result.artifacts[0].revision, result.artifacts[1].revision);
    assert_ne!(result.artifacts[0].revision, result.artifacts[2].revision);
}

#[test]
fn unmeasured_publication_compresses_nothing() {
    use super::{publish_with_measure, Measure};
    let output = tempfile::tempdir().unwrap();
    let out = output.path().join("site");
    let a = b"<html><body>dev page A</body></html>".to_vec();
    let b = b"<html><body>dev page B</body></html>".to_vec();
    let files = [("a.html".into(), a.clone()), ("b.html".into(), b.clone())];
    let result = publish_with_measure(&out, files.into(), Measure::RawOnly).unwrap();
    assert_eq!(result.result["compression_work"]["artifacts"], 0);
    assert_eq!(result.result["compression_work"]["bytes"], 0);
    for row in result.result["files"].as_array().unwrap() {
        assert!(
            row.get("brotli").is_none(),
            "RawOnly must omit `brotli` instead of fabricating 0: {row}"
        );
        assert!(row["raw"].as_u64().unwrap() > 0);
    }
    assert_eq!(std::fs::read(out.join("a.html")).unwrap(), a);
    assert_eq!(std::fs::read(out.join("b.html")).unwrap(), b);
}

#[test]
fn parallel_measure_matches_sequential() {
    use super::{brotli_bytes, measure_brotli_parallel};
    let payloads: Vec<(String, Vec<u8>)> = (0..12)
        .map(|i| {
            let text = format!(
                "route-{i}: {}",
                "exact3 static web payload ".repeat(100 + i * 73)
            );
            (format!("rev-{i:02}"), text.into_bytes())
        })
        .collect();
    let seq: std::collections::BTreeMap<String, usize> = payloads
        .iter()
        .map(|(rev, bytes)| (rev.clone(), brotli_bytes(bytes).unwrap()))
        .collect();
    let (par, total) = measure_brotli_parallel(
        payloads
            .iter()
            .map(|(rev, bytes)| (rev.clone(), bytes.as_slice()))
            .collect(),
    )
    .unwrap();
    assert_eq!(
        par, seq,
        "parallel Brotli-11 must match sequential byte-for-byte"
    );
    assert_eq!(total, payloads.iter().map(|(_, b)| b.len()).sum::<usize>());
}

#[test]
fn hello_and_notes_build_without_a_runtime_on_path() {
    const CHILD: &str = "EXACT_BROTLI_NO_RUNTIME_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let empty = tempfile::tempdir().unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "output::tests::hello_and_notes_build_without_a_runtime_on_path",
                "--nocapture",
            ])
            .env("PATH", empty.path())
            .env(CHILD, "1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    assert_eq!(
        std::process::Command::new("bun")
            .status()
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::NotFound
    );
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap();
    for app in ["hello", "notes"] {
        let temp = tempfile::tempdir().unwrap();
        let result = crate::build(&crate::Build {
            app: root.join("apps").join(app),
            out: temp.path().join("site"),
            development: false,
            fragment: None,
        });
        assert_eq!(result.exit_code, 0, "{app}: {:?}", result.findings);
        let files = result.result["files"].as_array().unwrap();
        // Notes publishes three documents, its route table and four shared modules.
        assert_eq!(files.len(), if app == "hello" { 2 } else { 8 });
        for file in files {
            assert!(file["brotli"].as_u64().unwrap() > 0, "{app}: {file}");
        }
    }
}
