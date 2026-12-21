//! Formatting module keywords preserves their dotted names.

const HEAD: &str = "use getCurrentPosition, geolocationStatus, GeolocationPosition, GeolocationStatus from \"@exact/geolocation\"\n";

fn locate(call: &str) -> String {
    format!(
        "component App\n  mutation located as shape GeolocationPosition\n  action locate\n    send located = {call}\n  view\n    button press=locate\n      text \"go\"\n"
    )
}

#[test]
fn fmt_keeps_a_dotted_keyword_tight() {
    let src = format!(
        "{HEAD}{}",
        locate("getCurrentPosition(maximumAge=600000, apple.desiredAccuracy=\"threeKilometers\")")
    );
    let out = contract_syntax::fmt::format(&src).unwrap();
    assert!(
        out.contains("apple.desiredAccuracy=\"threeKilometers\""),
        "{out}"
    );
}

fn bell_app(name: &str) -> crate::diagnostics::App {
    let app = crate::diagnostics::App::new(name);
    app.write(
        "app.json",
        r#"{"app":{"id":"com.example.reader","name":"Reader"},"packages":{"@fixture/bell":{}}}"#,
    );
    app.write(
        "node_modules/@fixture/bell/package.json",
        include_str!("../bell/package.json"),
    );
    app.write(
        "node_modules/@fixture/bell/exact.json",
        include_str!("../bell/exact.json"),
    );
    for (path, contents) in [
        ("apple/exact.json", include_str!("../bell/apple/exact.json")),
        ("web/exact.json", include_str!("../bell/web/exact.json")),
        ("apple/Bell.swift", include_str!("../bell/apple/Bell.swift")),
        ("web/index.js", include_str!("../bell/web/index.js")),
    ] {
        app.write(&format!("node_modules/@fixture/bell/{path}"), contents);
    }
    app
}

#[test]
fn only_a_used_module_name_consumes_the_fetch_grant() {
    let app = bell_app("bell-fetch");
    let path = app.write(
        "app.contract",
        r#"use bellStatus, BellStatus from "@fixture/bell"
component App:
  resource bell = bellStatus() as shape BellStatus else empty()
  resource answer = probe() as shape string else empty()
  view:
    text answer
"#,
    );
    app.write(
        "app.ts",
        r#"export const grants = "net.fetch https://api.example.test";
export function probe() { return typeof fetch; }"#,
    );
    let warnings = || {
        let report = contract::check_path(&path);
        assert!(report.ok, "{:?}", report.diagnostics);
        report
            .diagnostics
            .iter()
            .filter(|d| d.error.id == "grant-stateless-fetch")
            .count()
    };
    for (name, expected) in [("bellStatus", 0), ("ring", 1)] {
        let mut interface: serde_json::Value =
            serde_json::from_str(include_str!("../bell/exact.json")).unwrap();
        let row = interface["names"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|row| row["source"] == name || row["send"] == name)
            .unwrap();
        row["grants"] = serde_json::json!(["net.fetch"]);
        app.write(
            "node_modules/@fixture/bell/exact.json",
            &interface.to_string(),
        );
        assert_eq!(warnings(), expected, "{name}");
    }
    let client = r#"export { fetch } from "exact:http";"#;
    app.write("api.ts", "export const fetch = 0;");
    app.write("list.json", "{}");
    app.write("pkg/send.ts", client);
    app.write("pkg/index.ts", "export const fetch = 0;");
    app.write("api/index.ts", client);
    app.write("list/index.ts", client);
    for path in ["http.ts", "save.mts", "load.cts"] {
        app.write(path, client);
    }
    let check = |module, expected| {
        let source = format!(
            r#"export const grants = "net.fetch https://api.example.test";
import {{ fetch }} from "{module}";
export function probe() {{ return typeof fetch; }}"#
        );
        app.write("app.ts", &source);
        assert_eq!(warnings(), expected, "{module}");
    };
    check("./api/", 0);
    check("./api", 1);
    check("./list", 1);
    check("exact:http", 0);
    check("./http", 0);
    check("./save.mjs", 0);
    check("./load.cjs", 0);
    let metadata = "pkg/package.json";
    let package = app.write(metadata, r#"{"module":"send.js","main":"index.ts"}"#);
    check("./pkg", 0);
    assert!(contract::source_graph(&path).consulted.contains(&package));
    app.write(metadata, r#"{"module":"missing","main":"lib/../send"}"#);
    check("./pkg", 0);
    app.write(metadata, r#"{"main":"../http.ts"}"#);
    check("./pkg", 1);
    let manifest = app.write("package.json", r##"{"imports":{"#client":"./http.js"}}"##);
    check("#client", 0);
    assert!(contract::source_graph(&path).consulted.contains(&manifest));
    app.write("http.js.ts", "export const fetch = 0;");
    check("#client", 0);
    app.write("pkg/bridge.ts", r##"export { fetch } from "#client";"##);
    check("./pkg/bridge", 1);
    app.write(metadata, r##"{"imports":{"#client":"./send"}}"##);
    check("./pkg/bridge", 1);
    app.write(metadata, r##"{"imports":{"#client":"../http.ts"}}"##);
    check("./pkg/bridge", 1);
    app.write(metadata, r##"{"imports":{"#client":"./send.ts"}}"##);
    check("./pkg/bridge", 0);
    app.write(
        "package.json",
        r##"{"imports":{
            "#*":"./api.ts",
            "#api/*":"./pkg/*.ts",
            "#api/send":{"default":"./api.ts","import":"./http.ts"},
            "#api/deep":{"import":{"browser":"./api.ts","default":"./http.ts"}},
            "#api/*.js":{"types":"./api.ts","import":"./pkg/*.js","default":"./api.ts"}
        }}"##,
    );
    check("#api/send.js", 0);
    check("#api/send", 1);
    check("#api/deep", 0);
    check("#api/send.ts", 1);
    app.write(
        "package.json",
        r##"{"imports":{
            "#client":[false,"../outside.ts","./http.ts"],
            "#api/*":"./http.ts",
            "#sound/*.js":"./http.ts",
            "#lib":["library","./http.ts"]
        }}"##,
    );
    check("#client", 0);
    check("#lib", 1);
    check("#api/", 0);
    check("#sound/.js", 1);
}

#[test]
fn module_call_repairs_use_the_local_alias() {
    let app = bell_app("bell-alias");
    for (body, id, repair) in [
        (
            "resource last = chime(tag=\"hello\") as shape BellStatus",
            "contract-module-kind",
            "send m = chime(…)",
        ),
        (
            "mutation last as shape BellStatus\n  action go\n    send last = chime(tag=\"hello\")",
            "contract-module-answers",
            "`chime(…)`",
        ),
        (
            "mutation last as shape BellStatus\n  action go\n    send last = checkBell()",
            "contract-module-kind",
            "resource r = checkBell(…)",
        ),
        (
            "action go\n    checkBell()",
            "contract-module-kind",
            "resource r = checkBell(…)",
        ),
    ] {
        let src=format!("use bellStatus as checkBell, ring as chime, BellStatus from \"@fixture/bell\"\ncomponent App\n  {body}\n  view\n    text \"hello\"\n");
        let path = app.write("app.contract", &src);
        let error = contract::compile_path(&path).unwrap_err();
        assert_eq!(error.id, id, "{error:?}");
        assert!(error.message.contains(repair), "{error:?}");
    }
}

#[test]
fn a_mounted_http_client_shadows_the_local_directory() {
    let files = crate::diagnostics::App::new("http-mount");
    let path = files.write(
        "app/app.contract",
        r#"component App:
  mutation saved as shape string
  action save:
    send saved = load()
  view:
    button press=save:
      text "Save"
"#,
    );
    files.write(
        "app/app.ts",
        r#"export const grants = "net.fetch https://api.example.test";
import { send } from "./client";
export function load(): string { return send(); }"#,
    );
    files.write(
            "app/app.json",
            r#"{"app":{"id":"org.example.session","name":"Session"},"typescript":{"sources":{"client":"../shared"}}}"#,
        );
    let pkg = files.write("shared/package.json", r#"{"main":"actions.js"}"#);
    files.write("shared/actions.ts", r#"export { send } from "./send";"#);
    let http = r#"import { fetch } from "exact:http";
export function send() { return fetch("https://api.example.test", "POST"); }"#;
    let plain = r#"export function send() { return "ok"; }"#;
    for (mounted, local, warn) in [(http, plain, false), (plain, http, true)] {
        files.write("shared/send.ts", mounted);
        files.write("app/client/index.ts", local);
        let report = contract::check_path(&path);
        assert!(report.ok, "{:?}", report.diagnostics);
        assert_eq!(
            report
                .diagnostics
                .iter()
                .any(|d| d.error.id == "grant-stateless-fetch"),
            warn
        );
    }

    assert!(contract::source_graph(&path)
        .consulted
        .contains(&pkg.canonicalize().unwrap()));
    let policy = contract::WorkspacePolicy::new(path.parent().unwrap(), 16384, 262144).unwrap();
    let entry = std::fs::read_to_string(&path).unwrap();
    let limited = contract::check_path_source_with_policy(&path, &entry, &policy);
    assert!(limited
        .diagnostics
        .iter()
        .any(|d| d.error.id == "contract-use-path"));
}
