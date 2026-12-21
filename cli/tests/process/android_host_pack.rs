use std::process::Command;

#[test]
fn refuses_unsupported_inputs_before_packaging() {
    let app = tempfile::tempdir().unwrap();
    let refuse = |args: &[&str], reason: &str| {
        let output = Command::new(env!("CARGO_BIN_EXE_exact"))
            .current_dir(app.path())
            .args(["build", "android", "--json", "--host-pack", "missing"])
            .args(args)
            .output()
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(output.status.code(), Some(2), "{json}");
        assert!(
            json["findings"][0]["message"]
                .as_str()
                .unwrap()
                .contains(reason),
            "{json}"
        );
    };
    for host in ["android", "web", "ios"] {
        let result = Command::new(env!("CARGO_BIN_EXE_exact"))
            .current_dir(app.path())
            .args(["build", host, "--link-resources", "--json"])
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(2));
        assert!(String::from_utf8(result.stdout)
            .unwrap()
            .contains("requires android --host-pack"));
    }
    for option in ["--store-input", "--expect"] {
        refuse(&[option, "input"], "store exports");
    }
    if cfg!(windows) {
        refuse(&["--profile", "app-drop"], "direct profile");
        refuse(&["--release"], "development build");
        std::fs::write(
            app.path().join("app.contract"),
            include_str!("../../../apps/hello/app.contract"),
        )
        .unwrap();
        let manifest = app.path().join("app.json");
        std::fs::write(
            &manifest,
            include_bytes!("../../../apps/plant-life/app.json"),
        )
        .unwrap();
        refuse(&["--plan"], "embedded worlds");
        refuse(&[], "embedded worlds");
        std::fs::write(manifest, "{}").unwrap();
        std::fs::write(app.path().join("app.ts"), "").unwrap();
        refuse(&[], "TypeScript");
    } else {
        refuse(&[], "Windows development build");
    }
}

#[cfg(windows)]
#[test]
#[ignore = "requires the Android SDK, JDK and EXACT_ANDROID_HELLO_STAGE"]
fn windows_preserves_last_apk_on_stale_plan() {
    let pack = std::env::var_os("EXACT_ANDROID_HELLO_STAGE").unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    let source = include_str!("../../../apps/hello/app.contract");
    std::fs::write(
        app.join("app.json"),
        include_bytes!("../../../apps/hello/app.json"),
    )
    .unwrap();
    std::fs::write(app.join("app.contract"), source).unwrap();
    let build = |args: &[&str], exit| {
        let output = Command::new(env!("CARGO_BIN_EXE_exact"))
            .current_dir(app)
            .env_remove("EXACT_TOOLCHAIN_ROOT")
            .env(
                "PATH",
                std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32"),
            )
            .args(["build", "android", "--json", "--host-pack"])
            .arg(&pack)
            .args(["--out", "APK output"])
            .args(args)
            .output()
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(output.status.code(), Some(exit), "{json}");
        json
    };
    let out = app.join("APK output");
    assert_eq!(build(&["--plan"], 0)["result"]["state"], "prepared");
    assert!(!out.exists());
    let result = build(&[], 0);
    let path = out.join("app.apk");
    let apk = std::fs::read(&path).unwrap();
    assert_eq!(
        result["artifacts"][0]["revision"],
        exact_toolchain::digest(&apk)
    );
    assert_eq!(result["result"]["signing"], "local-test");
    std::fs::write(
        app.join("app.contract"),
        source.replace("Hello world", "Changed"),
    )
    .unwrap();
    let refused = build(&[], 1);
    assert_eq!(refused["findings"][0]["id"], "build.android-refused");
    assert!(refused["findings"][0]["message"]
        .as_str()
        .unwrap()
        .contains("app.plan"));
    assert_eq!(std::fs::read(&path).unwrap(), apk);
    assert_eq!(
        build(&["--plan", "--link-resources"], 0)["result"]["state"],
        "prepared"
    );
    build(&["--link-resources"], 0);
    let rebuilt = std::fs::read(&path).unwrap();
    assert!(rebuilt.windows(7).any(|bytes| bytes == b"Changed"));
    std::fs::write(
        app.join("app.contract"),
        source.replace("    text ", "    column:\n      text "),
    )
    .unwrap();
    assert_eq!(
        build(&["--plan", "--link-resources"], 0)["result"]["state"],
        "blocked"
    );
    let changed = build(&["--link-resources"], 1);
    assert!(
        changed["findings"][0]["message"]
            .as_str()
            .unwrap()
            .contains("Restage"),
        "{changed}"
    );
    assert_eq!(std::fs::read(path).unwrap(), rebuilt);
}

#[cfg(windows)]
#[test]
fn kotlin_plan_requires_a_complete_compiler_and_jdk() {
    use std::{fs, path::Path};
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::write(
        root.join("app.json"),
        include_bytes!("../../../apps/hello/app.json"),
    )
    .unwrap();
    fs::write(
        root.join("app.contract"),
        include_bytes!("../../../apps/hello/app.contract"),
    )
    .unwrap();
    let sdk = root.join("sdk");
    super::android::install(root, &sdk);
    for name in [
        "sdk/platforms/android-37/android.jar",
        "pack/unsigned.apk",
        "pack/unstripped/libexact_android.so",
        "pack/kotlin/ExactActivity.kt",
    ] {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, []).unwrap();
    }
    let plan = |home: Option<&Path>, missing: Option<&str>| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_exact"));
        super::android::configure(&mut cmd, root);
        cmd.current_dir(root)
            .env_remove("EXACT_TOOLCHAIN_ROOT")
            .env("ANDROID_HOME", &sdk)
            .env_remove("KOTLIN_HOME");
        if let Some(home) = home {
            cmd.env("KOTLIN_HOME", home);
        }
        let output = cmd
            .args([
                "build",
                "android",
                "--host-pack",
                "pack",
                "--plan",
                "--json",
            ])
            .output()
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(output.status.success(), "{json}");
        let result = &json["result"];
        if let Some(reason) = missing {
            assert_eq!(result["state"], "blocked", "{json}");
            assert!(
                result["blockers"][0].as_str().unwrap().contains(reason),
                "{json}"
            );
        } else {
            assert_eq!(result["state"], "prepared", "{json}");
        }
        assert!(!root.join("jdk/invoked").exists());
    };
    let kotlin = root.join("Kotlin compiler");
    let lib = kotlin.join("lib");
    fs::create_dir_all(&lib).unwrap();
    let jar = super::android::executable(&root.join("jdk/bin/jar"));
    let compiler = lib.join("kotlin-compiler.jar");
    let runtime = lib.join("kotlin-stdlib.jar");
    fs::write(&compiler, []).unwrap();
    fs::write(&runtime, []).unwrap();
    let home = Some(kotlin.as_path());
    plan(home, None);
    plan(None, Some("KOTLIN_HOME"));
    plan(Some(Path::new("Kotlin compiler")), Some("KOTLIN_HOME"));
    for (file, reason) in [
        (compiler, "KOTLIN_HOME"),
        (runtime, "KOTLIN_HOME"),
        (jar, "jar.exe"),
    ] {
        let hidden = file.with_extension("off");
        fs::rename(&file, &hidden).unwrap();
        plan(home, Some(reason));
        fs::rename(hidden, file).unwrap();
    }
}
