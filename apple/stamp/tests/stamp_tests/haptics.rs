use super::*;
use serde_json::json;

#[test]
fn stock_patterns_require_a_reader_and_only_stage_validated_bindings() {
    let app = TempDir::new().unwrap();
    let mut manifest = json!({
        "app":{"id":"com.example.feedback","name":"Feedback"},
        "apple":{"haptics":{"impact":"haptics/snap.ahap"}}
    });
    let file = app.path().join("haptics/snap.ahap");
    fs::create_dir(file.parent().unwrap()).unwrap();
    fs::write(app.path().join("haptics/unused.ahap"), "unused").unwrap();
    let pattern = include_bytes!("../../../../apps/apple-gestures/haptics/snap.ahap");
    for (sdk, engine) in [
        (SdkTarget::Device, "core"),
        (SdkTarget::Simulator, "interim"),
    ] {
        write_hello_app(app.path(), manifest.clone());
        fs::write(app.path().join("app.contract"), "component App\n  action tap\n    haptic(\"impact\")\n  view\n    button \"Tap\" press=tap\n").unwrap();
        fs::write(&file, pattern).unwrap();
        let pack = TempDir::new().unwrap();
        let out = TempDir::new().unwrap();
        let host = build_host_pack(pack.path(), sdk, COMMIT_A, engine);
        let req = StampRequest {
            app_dir: app.path(),
            host_pack_dir: pack.path(),
            out_dir: out.path(),
            sdk,
            host_target: Target::LinuxX64,
            host_env: HostEnvironment::default(),
            expected_commit: Some(COMMIT_A),
            allow_unpinned_host_pack: false,
            bundle_id_override: None,
            version_override: None,
            build_number_override: None,
            part_pin: None,
        };
        let mut host = serde_json::to_value(host).unwrap();
        let save = |host: &serde_json::Value| {
            fs::write(pack.path().join(HOST_MANIFEST_REL_PATH), host.to_string()).unwrap()
        };
        host["hosts"][0]
            .as_object_mut()
            .unwrap()
            .remove("haptic_patterns");
        save(&host);
        assert!(stamp(&req, |_| {})
            .unwrap_err()
            .message
            .contains("apple.haptics"));
        host["hosts"][0]["haptic_patterns"] = json!(true);
        save(&host);
        let bundle = stamp(&req, |_| {}).unwrap().bundle_path;
        assert_eq!(fs::read(bundle.join("haptics/snap.ahap")).unwrap(), pattern);
        fs::write(&file, r#"{"Version":1,"Pattern":[{"Event":{"Time":0,"EventType":"AudioCustom","EventWaveformPath":"haptics/tap.wav"}}]}"#).unwrap();
        let audio = app.path().join("haptics/tap.wav");
        for invalid in [b"#!".as_slice(), b"\xcf\xfa\xed\xfe"] {
            fs::write(&audio, invalid).unwrap();
            assert!(stamp(&req, |_| {}).unwrap_err().message.contains("tap.wav"));
        }
        fs::write(&audio, b"RIFF").unwrap();
        let mixed = stamp(&req, |_| {}).unwrap().bundle_path;
        assert_eq!(fs::read(mixed.join("haptics/tap.wav")).unwrap(), b"RIFF");
        assert!(fs::read_to_string(mixed.join("Info.plist"))
            .unwrap()
            .contains("<key>ExactHapticAudio</key><true/>"));
        fs::write(&file, pattern).unwrap();
        stamp(&req, |_| {}).unwrap();
        assert!(!bundle.join("haptics/unused.ahap").exists());
        assert!(!bundle.join("haptics/tap.wav").exists());
        let info = fs::read_to_string(bundle.join("Info.plist")).unwrap();
        assert!(info.contains("<key>impact-medium</key><string>haptics/snap.ahap</string>"));
        manifest["apple"]["other"] = json!(true);
        fs::write(app.path().join("app.json"), manifest.to_string()).unwrap();
        assert!(stamp(&req, |_| {}).is_err());
        manifest["apple"].as_object_mut().unwrap().remove("other");
        fs::write(app.path().join("app.json"), manifest.to_string()).unwrap();
        fs::write(&file, "{}").unwrap();
        assert!(stamp(&req, |_| {})
            .unwrap_err()
            .message
            .contains("snap.ahap"));
        assert_eq!(fs::read(bundle.join("haptics/snap.ahap")).unwrap(), pattern);
    }
}
