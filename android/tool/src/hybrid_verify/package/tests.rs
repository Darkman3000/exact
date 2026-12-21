use super::*;
use std::process::Command;

fn prepare_stage(sdk: &Sdk, stage: &Path) {
    fs::create_dir_all(stage.join("unstripped")).unwrap();
    let ndk = sdk.strip.parent().unwrap().parent().unwrap();
    fs::copy(
        ndk.join("sysroot/usr/lib/aarch64-linux-android/libc++_shared.so"),
        stage.join("unstripped/libexact_android.so"),
    )
    .unwrap();
    fs::create_dir_all(stage.join("assets")).unwrap();
    let bytes = crate::hybrid_fixture::minimal_plan_bytes();
    fs::write(stage.join(HYBRID_PLAN), bytes).unwrap();
    fs::write(stage.join(HYBRID_ADMISSION), b"{}").unwrap();
    fs::write(
        stage.join("AndroidManifest.xml"),
        r#"<manifest package="com.exact.test"><application/></manifest>"#,
    )
    .unwrap();
    assert!(Command::new(&sdk.aapt2)
        .current_dir(stage)
        .args([
            "link",
            "--manifest",
            "AndroidManifest.xml",
            "-A",
            "assets",
            "-0",
            ".plan",
            "-o",
            "unsigned.apk"
        ])
        .status()
        .unwrap()
        .success());
}

#[test]
#[ignore = "requires ANDROID_HOME, JAVA_HOME and Android build tools"]
fn align_hybrid_stores_only_selected_payloads_and_rejects_dex_gaps() {
    let scratch = tempfile::tempdir().unwrap();
    let stage = scratch.path().join("hybrid stage");
    fs::create_dir_all(stage.join("dex")).unwrap();
    let mut sdk = Sdk::for_verification(None).unwrap();
    if cfg!(unix) {
        sdk.zip = sdk.aapt2.with_file_name("aapt");
    }
    prepare_stage(&sdk, &stage);
    let bytes = crate::hybrid_fixture::minimal_plan_bytes();
    let original = fs::read(stage.join("unsigned.apk")).unwrap();
    let lib = "lib/arm64-v8a/libexact_android.so";
    for name in [
        "dex/classes.dex",
        "dex/classes2.dex",
        "unstripped/private.so",
        "dex/debug.txt",
    ] {
        fs::write(stage.join(name), [42; 4096]).unwrap();
    }
    let dir = tempfile::tempdir_in(&stage).unwrap();
    fs::write(
        stage.join("app.json"),
        r#"{"app":{"id":"com.exact.test","name":"Test"}}"#,
    )
    .unwrap();
    let plan = Plan::decode(bytes).unwrap();
    link(&sdk, &stage, &stage, dir.path(), &plan).unwrap();
    let resources = stage.join("resources");
    let images = ["icons", "_shared", "CVS"].map(|dir| format!("assets/app_assets/{dir}/card.png"));
    for image in &images {
        let path = resources.join(image);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"replacement").unwrap();
    }
    fs::write(resources.join(HYBRID_PLAN), bytes).unwrap();
    assert!(!assemble(&sdk, &stage, dir.path(), Some(&resources)).unwrap());
    let apk = dir.path().join("aligned.apk");
    let list = Command::new(&sdk.zip)
        .args(["list", "-v"])
        .arg(&apk)
        .output()
        .unwrap();
    assert!(list.status.success());
    let entries = String::from_utf8(list.stdout).unwrap();
    for name in ["classes.dex", "classes2.dex", lib, "assets/app.plan"] {
        assert!(
            entries
                .lines()
                .any(|line| line.ends_with(name) && line.contains("Stored")),
            "{entries}"
        );
    }
    for image in images {
        assert!(
            entries.lines().any(|line| line.ends_with(&image)),
            "missing {image} in {entries}"
        );
    }
    assert!(!entries.contains(HYBRID_ADMISSION));
    assert!(!entries.contains("private.so") && !entries.contains("debug.txt"));
    assert!(Command::new(&sdk.zipalign)
        .args(["-c", "-P", "16", "4"])
        .arg(&apk)
        .status()
        .unwrap()
        .success());
    let signed = stage.join("signed.apk");
    fs::write(&signed, b"last good build").unwrap();
    fs::write(stage.join("app.json"), b"{").unwrap();
    let error = package_hybrid_to(&stage, &stage, &signed, None, None).unwrap_err();
    assert!(error.contains("app.json"), "{error}");
    assert_eq!(fs::read(&signed).unwrap(), b"last good build");
    // Updating an archive can retain old code, even if the staged files have changed.
    for entry in ["classes.dex", "classes3.dex", lib] {
        let path = stage.join(entry);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"old code").unwrap();
        assert!(Command::new(&sdk.zip)
            .current_dir(&stage)
            .args(["add", "unsigned.apk", entry])
            .status()
            .unwrap()
            .success());
        let error = package_hybrid_to(&stage, &stage, &signed, None, None).unwrap_err();
        assert!(
            error.contains("unsigned.apk") && error.contains(entry),
            "{error}"
        );
        assert_eq!(fs::read(&signed).unwrap(), b"last good build");
        fs::write(stage.join("unsigned.apk"), &original).unwrap();
    }
    fs::rename(
        stage.join("dex/classes2.dex"),
        stage.join("dex/classes3.dex"),
    )
    .unwrap();
    let error = package_hybrid_to(&stage, &stage, &signed, None, None).unwrap_err();
    assert!(error.contains("contiguous"), "{error}");
    assert_eq!(fs::read(signed).unwrap(), b"last good build");
    assert_eq!(fs::read(stage.join("unsigned.apk")).unwrap(), original);
}

#[test]
fn seeded_relink_keeps_program_and_rejects_stale_payloads() {
    use crate::hybrid_fixture::{build_zip, compile_android_plan_bytes};
    let app = |text: &str| {
        compile_android_plan_bytes(&format!("component App:\n  view:\n    text \"{text}\"\n"))
    };
    let grid = r#"component App:
  view:
    view display="grid" width=101 height=18:
      view width=80 height=5
      view width=70 height=5
"#;
    let flex = compile_android_plan_bytes(&grid.replace("grid", "flex"));
    let stage = build_zip(&[(HYBRID_PLAN, &flex, 0)], false);
    let changed = Plan::decode(&compile_android_plan_bytes(grid)).unwrap();
    assert!(check_plan(&stage, &changed)
        .unwrap_err()
        .contains("Restage"));
    let bytes = app("Before");
    let before = (HYBRID_PLAN, bytes.as_slice(), 0);
    let after = Plan::decode(&app("After")).unwrap();
    // Both ZIP counts must cover the full directory, including the last entry.
    let mut undercounted = build_zip(&[before, ("classes.dex", b"old", 0)], false);
    let counts = undercounted.len() - 14;
    undercounted[counts..counts + 4].copy_from_slice(&[1, 0, 1, 0]);
    assert_eq!(check_plan(&undercounted, &after).unwrap_err(), INVALID_ZIP);
    let clean = build_zip(&[before, (HYBRID_ADMISSION, b"{}", 0)], false);
    check_plan(&clean, &after).unwrap();
    for extra in [
        "classes.dex",
        "lib/arm64-v8a/other.so",
        "assets/app.ibc",
        HYBRID_PLAN,
    ] {
        assert!(check_plan(&build_zip(&[before, (extra, b"old", 0)], false), &after).is_err());
    }
    let other =
        compile_android_plan_bytes("component App:\n  view:\n    column:\n      text \"After\"\n");
    assert!(check_plan(&clean, &Plan::decode(&other).unwrap()).is_err());
}

#[test]
fn seeded_host_pack_selects_complete_dex_or_windows_jars() {
    let tmp = tempfile::tempdir().unwrap();
    let stage = tmp.path();
    fs::create_dir(stage.join("unstripped")).unwrap();
    for name in ["unsigned.apk", crate::STAGED_HOST] {
        fs::write(stage.join(name), b"fixture").unwrap();
    }
    let app = stage.join("app-classes.jar");
    let runtime = stage.join("kotlin-stdlib.jar");
    fs::write(&app, b"classes").unwrap();
    assert!(crate::check_stage(stage).is_err());
    fs::write(&runtime, b"runtime").unwrap();
    fs::remove_file(&app).unwrap();
    assert!(crate::check_stage(stage).is_err());
    fs::write(&app, b"classes").unwrap();
    assert_eq!(crate::check_stage(stage).is_ok(), cfg!(windows));
    fs::create_dir(stage.join("dex")).unwrap();
    assert!(crate::check_stage(stage).is_err());
    fs::write(stage.join("dex/classes.dex"), b"prebuilt").unwrap();
    crate::check_stage(stage).unwrap();
    assert!(!crate::use_host_jars(stage).unwrap());
    fs::remove_file(&app).unwrap();
    fs::remove_file(&runtime).unwrap();
    crate::check_stage(stage).unwrap();
}

#[cfg(windows)]
#[test]
#[ignore = "requires ANDROID_HOME, JAVA_HOME and Android build tools"]
fn windows_prepares_dex_from_host_jars_in_private_storage() {
    let tmp = tempfile::tempdir().unwrap();
    let stage = tmp.path().join("host pack");
    let sdk = Sdk::for_verification(None).unwrap();
    prepare_stage(&sdk, &stage);
    for (jar, class) in [
        ("app-classes.jar", "Activity"),
        ("kotlin-stdlib.jar", "Runtime"),
    ] {
        fs::write(
            stage.join(format!("{class}.java")),
            format!("class {class} {{}}"),
        )
        .unwrap();
        run(
            sdk.command(&sdk.javac)
                .current_dir(&stage)
                .args(["--release", "8"])
                .arg(format!("{class}.java")),
            "javac",
        )
        .unwrap();
        run(
            Command::new(sdk.javac.with_file_name("jar.exe"))
                .current_dir(&stage)
                .args(["cf", jar])
                .arg(format!("{class}.class")),
            "jar",
        )
        .unwrap();
    }
    let assemble_stage = |dir: &Path| {
        fs::copy(stage.join("unsigned.apk"), dir.join("unsigned.apk")).unwrap();
        assemble(&sdk, &stage, dir, None)
    };
    let scratch = tempfile::tempdir().unwrap();
    assert!(assemble_stage(scratch.path()).unwrap());
    let bytes = fs::read(scratch.path().join("payload/classes.dex")).unwrap();
    assert!(bytes.starts_with(b"dex\n"));
    // DEX 039 alone does not distinguish API 29 from higher minimums.
    let marker = bytes
        .split(|&b| b == 0)
        .find_map(|s| {
            let start = s.windows(4).position(|w| w == b"~~D8")?;
            serde_json::from_slice::<serde_json::Value>(&s[start + 4..]).ok()
        })
        .expect("D8 compiler marker");
    assert_eq!(marker["min-api"], 29);
    for name in [b"LActivity;".as_slice(), b"LRuntime;"] {
        assert!(bytes.windows(name.len()).any(|w| w == name));
    }
    assert!(!stage.join("dex").exists());
    fs::create_dir(stage.join("dex")).unwrap();
    let incomplete = tempfile::tempdir().unwrap();
    let error = assemble_stage(incomplete.path()).unwrap_err();
    assert!(error.contains("contiguous"), "{error}");
    fs::remove_dir(stage.join("dex")).unwrap();
    fs::write(stage.join("app-classes.jar"), b"not a jar").unwrap();
    let other = tempfile::tempdir().unwrap();
    let error = assemble_stage(other.path()).unwrap_err();
    assert!(error.contains("compile Android host DEX"), "{error}");
}
