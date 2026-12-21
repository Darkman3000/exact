use contract_lower::icons::current_color_symbol;
use exact_android_symbols::encode_symbol;
use std::fs;

#[test]
fn template_matches_android_contract() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let svg = r#"<svg viewBox="0 0 8 8" fill="currentColor" fill-rule="evenodd"><path d="M0 0H8V8H0Z M2 2H6V6H2Z"/></svg>"#;
    fs::create_dir(root.join("assets")).unwrap();
    fs::write(root.join("assets/frame.svg"), svg).unwrap();
    fs::write(
        root.join("app.forma"),
        "forma sample\nicons\n  icon.frame = icon(svg \"frame.svg\")\n",
    )
    .unwrap();
    fs::write(
        root.join("app.json"),
        r#"{"app":{"id":"dev.test.frames","name":"Frames"},"host":{"android":{}}}"#,
    )
    .unwrap();
    let file = root.join("app.contract");
    fs::write(
        &file,
        "component App\n  view\n    image \"symbol:icon.frame\"\n",
    )
    .unwrap();
    let plan = contract::compile_path(&file).unwrap();
    let symbol = plan
        .strings
        .iter()
        .filter_map(|s| s.strip_prefix("symbol:"))
        .find(|s| s.starts_with("icon|"))
        .unwrap();
    let encoded = encode_symbol(&current_color_symbol(svg).unwrap()).unwrap();
    assert!(encoded.starts_with("exact-vec:0,0,8,8,3:"));
    assert_eq!(Some(encoded), encode_symbol(symbol));
    assert!(current_color_symbol(&svg.replace("currentColor", "#000")).is_err());
    assert!(current_color_symbol(&svg.replace(" fill=\"currentColor\"", "")).is_err());
}
