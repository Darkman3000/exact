#[test]
fn hello_emits_zero_media_runtime() {
    let html = crate::tests::app_index("hello");
    assert!(!html.contains("mediaSync"));
    assert!(!html.contains("mediaDestroyAll"));
}

#[test]
fn video_hashes_local_assets_and_wires_controlled_playback_runtime() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    crate::tests::app_files(
        &app,
        &[
            (
                "app.json",
                r#"{"name":"Clip","app":{"id":"dev.exact.clip","name":"Clip"}}"#,
            ),
            ("assets/clip.mp4", "fake-mp4-bytes"),
            (
                "assets/poster.svg",
                "<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'></svg>",
            ),
            (
                "app.contract",
                r#"component App
  state paused = true
  state current = 0
  action toggle
    paused = !paused
  action onTime(t: number)
    current = t
  view
    column
      video src="assets/clip.mp4" poster="assets/poster.svg" muted=true playsinline=true loop=true paused=paused timeupdate=onTime testId="player" width=320 height=180
      button press=toggle testId="toggle"
        text (paused ? "Play" : "Pause")
"#,
            ),
        ],
    );
    let out = temp.path().join("site");
    let html = crate::tests::publish(&app, &out);
    assert!(html.contains("<video"), "{html}");
    assert!(html.contains("mediaSync("), "{html}");
    assert!(html.contains("mediaDestroyAll()"), "{html}");
    assert!(html.contains("mediaUnmount("), "{html}");
    assert!(html.contains("mediaSyncAll()"), "{html}");
    // Local video and poster assets are content-hashed and copied into out/assets/.
    let assets: Vec<_> = std::fs::read_dir(out.join("assets"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        assets
            .iter()
            .any(|f| f.starts_with("clip.") && f.ends_with(".mp4")),
        "{assets:?}"
    );
    assert!(
        assets
            .iter()
            .any(|f| f.starts_with("poster.") && f.ends_with(".svg")),
        "{assets:?}"
    );
}

#[test]
fn media_refuses_javascript_and_data_src_urls() {
    for bad in [
        "javascript:alert(1)",
        "data:video/mp4;base64,AAAA",
        "//evil.example/a.mp4",
    ] {
        assert!(
            crate::projection::props::media_url(bad).is_err(),
            "expected refusal for {bad}"
        );
    }
    assert!(crate::projection::props::media_url("https://example.com/a.mp4").is_ok());
    assert!(crate::projection::props::media_url("assets/a.mp4").is_ok());
}

#[test]
#[ignore = "invoked by web/tests/media-native-views-browser.test.mjs"]
fn export_site_for_browser_test() {
    let app = std::path::PathBuf::from(std::env::var("EXACT_BROWSER_APP").unwrap());
    let out = std::path::PathBuf::from(std::env::var("EXACT_BROWSER_OUT").unwrap());
    crate::tests::publish(&app, &out);
}
