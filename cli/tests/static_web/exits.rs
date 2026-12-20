use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, path::Path, process::Command};
use tempfile::TempDir;

const EXIT: &str = r#"-exact-exit-animation="leave 1s""#;
const LEAVE: &str = "keyframes leave:\n  to opacity=0\n";

fn app(source: &str) -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("app.json"),
        r#"{"name":"Banner","app":{"name":"Banner","id":"com.example.banner"}}"#,
    )
    .unwrap();
    fs::write(dir.path().join("app.contract"), source).unwrap();
    dir
}

fn run(app: &Path, args: &[&str]) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_exact"))
        .current_dir(app)
        .args(args)
        .arg("--json")
        .output()
        .unwrap();
    let report: Value = serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|_| panic!("{args:?}: {}", String::from_utf8_lossy(&output.stderr)));
    assert_eq!(report["exit_code"], output.status.code().unwrap());
    report
}

fn notes(report: &Value, source: &str) {
    assert_eq!(report["exit_code"], 0, "{}", report["findings"][0]);
    let mut starts = vec![];
    for note in report["findings"].as_array().unwrap() {
        assert_eq!(note["id"], "web.exit-skipped");
        assert_eq!(note["severity"], "warning");
        let range = &note["range"];
        assert!(Path::new(range["file"].as_str().unwrap()).ends_with("app.contract"));
        starts.push(range["start"].as_u64().unwrap() as usize);
    }
    starts.sort_unstable();
    let authored = source
        .match_indices("-exact-exit-animation=")
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    assert_eq!(starts, authored, "one note per authored exit");
}

fn expanded() -> String {
    let calls = "      Banner()\n".repeat(32);
    format!(
        r#"{LEAVE}style Spare:
  {EXIT}
style Fast:
  {EXIT}
style Slow:
  -exact-exit-animation="leave 2s"
component App:
  state show = true
  view:
    column:
      text "First" class=(show ? Fast : Slow)
      text "Second" class=Fast
{calls}component Banner:
  props:
    exit: string = "leave 1s"
  view:
    text "Banner" -exact-exit-animation=exit
"#
    )
}

#[test]
#[should_panic(expected = "The web publisher cannot emit the exit_animation style")]
fn check_counts_authored_exits_across_class_choices_and_expansions() {
    let source = expanded();
    let app = app(&source);
    notes(&run(app.path(), &["check", "web", "app.contract"]), &source);
}

#[test]
#[should_panic(expected = "The web publisher cannot emit the exit_animation style")]
fn build_counts_authored_exits_across_class_choices_and_expansions() {
    let source = expanded();
    let app = app(&source);
    notes(
        &run(app.path(), &["build", "web", "--out", "site"]),
        &source,
    );
}

#[test]
#[should_panic(expected = "The web publisher cannot emit the exit_animation style")]
fn once_reports_an_expanded_exit_once() {
    let source = expanded();
    let app = app(&source);
    notes(&run(app.path(), &["dev", "web", "--once"]), &source);
}

fn unused(args: &[&str]) {
    let source =
        format!("{LEAVE}style Spare:\n  {EXIT}\ncomponent App:\n  view:\n    text \"Bye\"\n");
    let app = app(&source);
    let report = run(app.path(), args);
    notes(&report, &source);
    let message = report["findings"][0]["message"].as_str().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_exact"))
        .current_dir(app.path())
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    assert_eq!(text.matches(message).count(), 1, "{text}");
}

#[test]
#[should_panic(expected = "one note per authored exit")]
fn check_reports_an_unused_style() {
    unused(&["check", "web", "app.contract"]);
}

#[test]
#[should_panic(expected = "one note per authored exit")]
fn build_reports_an_unused_style() {
    unused(&["build", "web", "--release", "--out", "site"]);
}

#[test]
#[should_panic(expected = "one note per authored exit")]
fn once_forwards_a_successful_build_note() {
    unused(&["dev", "web", "--once"]);
}

fn banner(exit: &str) -> String {
    // Leave the surviving ranges fixed, even for the enclosing column.
    let width = EXIT.len();
    format!(
        r#"{LEAVE}style Spare:
  {exit:width$}
component App:
  state shown = true
  action toggle:
    shown = !shown
  view:
    column:
      button "Toggle" press=toggle
      if shown:
        text "Banner" {exit:width$} testId="banner"
"#
    )
}

fn publication(args: &[&str], development: bool) {
    let app = app(&banner(""));
    let build = |out: &str, source: &str| {
        fs::write(app.path().join("app.contract"), source).unwrap();
        let report = run(app.path(), &[args, &["--out", out]].concat());
        notes(&report, source);
        let mut files = BTreeMap::new();
        let mut input_hash = None;
        for entry in fs::read_dir(app.path().join(out)).unwrap() {
            let entry = entry.unwrap();
            let mut bytes = fs::read(entry.path()).unwrap();
            if entry.file_name() == "provenance.json" {
                // The digest identifies the original inputs, including the exit.
                let table: Value = serde_json::from_slice(&bytes).unwrap();
                let digest = table["inputs_sha256"].as_str().unwrap();
                assert_eq!(digest.len(), 64);
                assert!(digest.bytes().all(|b| b.is_ascii_hexdigit()));
                if args[0] == "--static-web" {
                    assert_eq!(report["receipt"]["input"]["inputs_sha256"], digest);
                }
                input_hash = Some(digest.to_owned());
                bytes = std::str::from_utf8(&bytes)
                    .unwrap()
                    .replacen(digest, "", 1)
                    .into_bytes();
            }
            files.insert(entry.file_name(), bytes);
        }
        assert_eq!(
            files.contains_key(std::ffi::OsStr::new("provenance.json")),
            development
        );
        (files, input_hash)
    };
    let (plain, before) = build("plain", &banner(""));
    assert!(plain.contains_key(std::ffi::OsStr::new("index.html")));
    let (actual, after) = build("actual", &banner(EXIT));
    assert_eq!(before != after, development);
    assert!(plain.keys().eq(actual.keys()));
    for (name, bytes) in plain {
        assert!(actual[&name] == bytes, "{name:?} changed");
    }
}

#[test]
#[should_panic(expected = "The web publisher cannot emit the exit_animation style")]
fn release_matches_the_page_without_exits() {
    publication(&["build", "web", "--release"], false);
}

#[test]
#[should_panic(expected = "The web publisher cannot emit the exit_animation style")]
fn development_matches_the_page_without_exits() {
    publication(&["build", "web"], true);
}

#[test]
#[should_panic(expected = "The web publisher cannot emit the exit_animation style")]
fn standalone_matches_the_page_without_exits() {
    publication(&["--static-web", "build", "."], false);
}

#[test]
#[should_panic(expected = "The web publisher cannot emit the exit_animation style")]
fn standalone_development_matches_the_page_without_exits() {
    publication(&["--static-web", "build", ".", "--dev"], true);
}

#[test]
fn seeded_apple_hosts_still_admit_and_encode_the_exit() {
    let source = banner(EXIT);
    let app = app(&source);
    let entry = app.path().join("app.contract");
    for host in ["ios", "macos"] {
        let report = run(app.path(), &["check", host, "app.contract"]);
        assert_eq!(report["exit_code"], 0, "{report}");
        assert_eq!(report["findings"], serde_json::json!([]));
        let digest = || {
            let contract::PortCompiled::Ordinary(plan, _) =
                contract::compile_path_ported_for_target(&entry, host).unwrap()
            else {
                panic!("unexpected collection")
            };
            format!("{:x}", Sha256::digest(plan.encode()))
        };
        let expected = "009361ccb6f6b2dba9fa101d7a242a18652b00206ec65afdcde1ffb60981bad9";
        assert_eq!(digest(), expected, "{host}");
        fs::write(&entry, banner("")).unwrap();
        assert_ne!(digest(), expected);
        fs::write(&entry, &source).unwrap();
    }
}

fn native_refusal(body: &str, key: &str, line: u64) {
    let app = app(&format!("{LEAVE}component App:\n{body}\n"));
    for host in ["ios", "macos", "web"] {
        let report = run(app.path(), &["check", host, "app.contract"]);
        assert_eq!(report["exit_code"], 1);
        let error = &report["findings"][0];
        assert_eq!(error["actual"], key, "{host}: {error}");
        assert_eq!(error["range"]["line"], line);
        assert_eq!(error["range"]["column"], 16);
    }
}

#[test]
#[should_panic(expected = "The web publisher cannot emit the exit_animation style")]
fn unsupported_easing_keeps_native_admission() {
    native_refusal(
        "  view:\n    text \"Bye\" -exact-exit-animation=\"leave 1s steps(2)\"",
        "value.style.exit_animation",
        5,
    );
}

#[test]
#[should_panic(expected = "The web publisher cannot emit the exit_animation style")]
fn a_computed_exit_keeps_native_admission() {
    native_refusal(
        "  state s = \"missing 1s\"\n  view:\n    text \"Bye\" -exact-exit-animation=s",
        "style-binding.computed",
        6,
    );
}
