use super::*;

#[test]
fn hello_emits_zero_module_assets_or_script() {
    let temp = tempfile::tempdir().unwrap();
    let app = Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/hello");
    let out = temp.path().join("hello");
    let html = crate::tests::publish(&app, &out);
    assert!(!out.join("exact-modules.mjs").exists());
    assert!(!out.join("exact-pkg").exists());
    assert!(!html.contains("$modHost"));
    assert!(!html.contains("exact-modules.mjs"));
}

#[test]
fn beta_package_keyboard_and_clipboard_bundle_pay_for_use() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    std::fs::create_dir(&app).unwrap();
    let (kb_pkg, clip_pkg) = (
        format!("{}/keyboard", "@exact"),
        format!("{}/clipboard", "@exact"),
    );
    std::fs::write(
            app.join("app.json"),
            format!(
                r#"{{"app":{{"id":"dev.exact.modtest","name":"ModTest"}},"packages":["{kb_pkg}","{clip_pkg}"],"grants":["clipboard.write"]}}"#
            ),
        )
        .unwrap();
    std::fs::write(
        app.join("app.contract"),
        format!(
            r#"use dismiss from "{kb_pkg}"
use writeText from "{clip_pkg}"

component App
  state copied = false
  action copy
    writeText(text="hello")
    dismiss()
    copied = true
  view
    column
      button press=copy testId="copy"
        text (copied ? "Copied" : "Copy")
"#
        ),
    )
    .unwrap();
    let out = temp.path().join("out");
    let html = crate::tests::publish(&app, &out);
    assert!(out.join("exact-modules.mjs").is_file());
    assert!(out.join("exact-pkg/keyboard/keyboard.mjs").is_file());
    assert!(out.join("exact-pkg/clipboard/clipboard.mjs").is_file());
    // Pay-for-use: unused packages and auth callback are not emitted.
    assert!(!out.join("exact-pkg/oauth").exists());
    assert!(!out.join(".exact/auth/callback").exists());
    assert!(html.contains("./exact-modules.mjs"), "{html}");
    assert!(html.contains("./exact-pkg/keyboard/keyboard.mjs"), "{html}");
    assert!(
        html.contains("./exact-pkg/clipboard/clipboard.mjs"),
        "{html}"
    );
}

#[test]
fn app_owned_native_view_bundles_modules_web_and_refuses_missing_module() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    crate::tests::app_files(&app, &[
        ("app.json", r#"{"name":"MapApp","app":{"id":"dev.exact.mapapp","name":"MapApp"},"modules":["map-view"]}"#),
        ("modules/web/index.js", "export const abi = 1;\nexport const roster = { 'map-view': {} };\nexport function create(tag, el, props, emit) { el.textContent = props; return { el }; }\nexport function setProps(h, props) { h.el.textContent = props; }\nexport function destroy(h) { h.el.textContent = ''; }\n"),
        ("modules/web/helper.js", "export const version = 1;\n"),
        ("app.contract", r#"component App
  state zoom = 12
  state last = ""
  action onMsg(msg: string)
    last = msg
  action zoomIn
    zoom = zoom + 1
  view
    column
      map-view city="sf" level=zoom message=onMsg width=300 height=200 testId="map"
      button press=zoomIn testId="zoom"
        text "Zoom"
      text last testId="last"
"#),
    ]);
    let out = temp.path().join("site");
    let html = crate::tests::publish(&app, &out);
    assert!(out.join("exact-modules.mjs").is_file());
    let host = std::fs::read_to_string(out.join("exact-modules.mjs")).unwrap();
    for helper in [
        "function pinned",
        "function latestValues",
        "function localCall",
        "function convert",
    ] {
        assert!(!host.contains(helper), "legacy view loaded {helper}");
    }
    assert!(host.len() < 13_000, "legacy host: {} bytes", host.len());
    assert!(out.join("exact-app-modules/index.js").is_file());
    assert!(out.join("exact-app-modules/helper.js").is_file());
    assert!(html.contains("<map-view"), "{html}");
    assert!(html.contains("$modMountView("), "{html}");
    assert!(html.contains("$modUnmountView("), "{html}");
    assert!(html.contains("./exact-app-modules/index.js"), "{html}");

    // W1 negative control: removing modules/web/index.js causes build refusal for NativeView.
    std::fs::remove_file(app.join("modules/web/index.js")).unwrap();
    let missing = crate::build(&crate::tests::options(
        &app,
        &temp.path().join("site-missing"),
    ));
    assert_ne!(
        missing.exit_code, 0,
        "NativeView without modules/web/index.js must refuse"
    );
}
