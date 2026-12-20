#[test]
fn android_selects_root_settings_and_status_icons_independently() {
    let path = std::env::temp_dir().join(format!("exact-settings-{}.plan", std::process::id()));
    for (source, expected) in [
        (include_str!("../../../apps/hello/app.contract"), "0 0"),
        (
            "component App\n  state count = 0\n  view\n    text `${count}`\n",
            "0 0",
        ),
        (
            "component App\n  state count = 0 persist\n  view\n    text `${count}`\n",
            "1 0",
        ),
        (
            r#"component App:
  state night = true
  view:
    main status-bar-style=(night ? "light-content" : "dark-content")
"#,
            "0 1",
        ),
        (
            r#"component App:
  state detail = false
  view:
    main:
      if detail:
        column status-bar-style="light-content"
      else:
        text "Home"
"#,
            "0 1",
        ),
    ] {
        std::fs::write(&path, contract::compile(source).unwrap().encode()).unwrap();
        let result = std::process::Command::new(env!("CARGO_BIN_EXE_exact-core-link"))
            .args(["--has-root-settings", "--has-status-bar-style"])
            .arg(&path)
            .output()
            .unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(result.status.success(), "{result:?}");
        assert_eq!(String::from_utf8(result.stdout).unwrap().trim(), expected);
    }
}
