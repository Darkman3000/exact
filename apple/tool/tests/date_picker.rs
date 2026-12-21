#![cfg(target_os = "macos")]

use exact_apple_tool::build::{self, Options};
use std::{fs, process::Command};

#[test]
fn date_picker_release_links_only_for_date_inputs() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("app.contract");
    fs::write(&source, r#"component App:
  state day = "2024-02-29"
  action choose(v: string):
    day = v
  view:
    input type="date" value=day min="2024-01-01" max="2024-12-31" input=choose change=choose aria-label="Sample date"
"#).unwrap();
    let time = dir.path().join("time.contract");
    fs::write(
        &time,
        "component App:\n  view:\n    input type=\"time\" aria-label=\"Start\"\n",
    )
    .unwrap();
    let picker = dir.path().join("pick.contract");
    fs::write(
        &picker,
        r#"component App:
  state count = 0
  action files(values: Picked[]):
    count = values.length
  view:
    input type="file" multiple accept="image/*" change=files aria-label="Upload"
"#,
    )
    .unwrap();
    for (name, entry) in [
        (
            "date-plain",
            exact_apple_tool::root().join("apps/hello/app.contract"),
        ),
        ("date-control", source),
        ("time-control", time),
        ("file-control", picker),
    ] {
        build::compile_app_from(
            Options {
                simulator: false,
                development: false,
                reference: false,
            },
            name,
            &entry,
        )
        .unwrap();
        let obj = build::product_directory("compile-only")
            .join(format!("device-{name}-release/ExactHello.o"));
        let nm = Command::new("xcrun").arg("nm").arg(&obj).output().unwrap();
        assert!(nm.status.success());
        let symbols = String::from_utf8(nm.stdout).unwrap();
        for symbol in ["UIDocumentPickerViewController", "SceneFilePicker"] {
            assert_eq!(
                symbols.contains(symbol),
                name == "file-control",
                "{name} {symbol}"
            );
        }
        assert_eq!(
            symbols.contains("ScenePickerButton"),
            matches!(name, "date-control" | "file-control"),
            "{name}"
        );
        for (kind, controls) in [
            ("date-control", ["UICalendarView", "SceneDatePicker"]),
            ("time-control", ["UIDatePicker", "SceneTimePicker"]),
        ] {
            for symbol in controls {
                assert_eq!(symbols.contains(symbol), name == kind, "{name} {symbol}");
            }
        }
    }
}

#[test]
fn date_picker_round_trips_iso_days_without_feedback() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("main.swift");
    let picker =
        fs::read_to_string(exact_apple_tool::root().join("apple/swift/TimePicker.swift")).unwrap();
    fs::write(
        &source,
        picker.replace("import UIKit", include_str!("DatePickerHarness.swift")),
    )
    .unwrap();
    let binary = dir.path().join("date-test");
    assert!(Command::new("xcrun")
        .arg("swiftc")
        .arg(exact_apple_tool::root().join("apple/scene/PickerValue.swift"))
        .arg(&source)
        .arg("-o")
        .arg(&binary)
        .status()
        .unwrap()
        .success());
    for zone in [
        "Asia/Taipei",
        "America/Los_Angeles",
        "America/Sao_Paulo",
        "Asia/Kathmandu",
        "Pacific/Kiritimati",
        "Pacific/Pago_Pago",
        "Pacific/Apia",
    ] {
        assert!(
            Command::new(&binary)
                .env("TZ", zone)
                .status()
                .unwrap()
                .success(),
            "{zone}"
        );
    }
}

#[test]
fn file_picker_copies_all_files_or_none() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("main.swift");
    let picker =
        fs::read_to_string(exact_apple_tool::root().join("apple/swift/FilePicker.swift")).unwrap();
    let (request, _) = picker.split_once("final class SceneFilePicker").unwrap();
    fs::write(
        &source,
        request.replace(
            "import UIKit",
            include_str!("../../scene/PickedFiles.swift"),
        ) + include_str!("FilePickerHarness.swift"),
    )
    .unwrap();
    assert!(Command::new("xcrun")
        .arg("swift")
        .arg(&source)
        .status()
        .unwrap()
        .success());
}

/// The field fits the first box the worker gives it, even when the date wraps.
/// An empty field still opens the calendar with no day selected.
#[test]
#[ignore = "presents the native calendar on an iOS Simulator"]
fn empty_day_is_unselected_until_chosen() {
    use exact_apple_tool::{
        run, run_swift_in,
        simulator::{simctl, Simulator},
        strings,
    };
    let sim = Simulator::create().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let bundle = dir.path().join("Calendar.app");
    fs::create_dir(&bundle).unwrap();
    let id = format!("org.exact.calendar.test-{}", std::process::id());
    let languages = ["en", "de", "ar", "he", "ko", "ja", "th"];
    let info = serde_json::json!({
        "CFBundleExecutable": "Calendar",
        "CFBundleName": "Calendar",
        "CFBundleIdentifier": id,
        "CFBundleDevelopmentRegion": "en",
        "CFBundleLocalizations": languages,
        "CFBundlePackageType": "APPL",
        "CFBundleShortVersionString": "1",
        "CFBundleVersion": "1",
        "UIDeviceFamily": [1,2],
        "UILaunchScreen": {},
        "UIApplicationSceneManifest": {
            "UISceneConfigurations": {
                "UIWindowSceneSessionRoleApplication": [{"UISceneDelegateClassName": "CalendarScene"}]
            }
        }
    });
    let plist = bundle.join("Info.plist");
    fs::write(&plist, info.to_string()).unwrap();
    run(
        "plutil",
        &strings(&["-convert", "binary1", plist.to_str().unwrap()]),
    )
    .unwrap();
    let apple = exact_apple_tool::root().join("apple");
    let picker = dir.path().join("DatePicker.swift");
    let meter = dir.path().join("ButtonMetrics.swift");
    let compile = strings(&[
        "--sdk",
        "iphonesimulator",
        "swiftc",
        "-target",
        "arm64-apple-ios16.0-simulator",
        "scene/PickerValue.swift",
        "swift/PickerButton.swift",
        "tool/tests/CalendarProbe.swift",
        "-D",
        "DATE_METRICS",
        meter.to_str().unwrap(),
        picker.to_str().unwrap(),
        "-o",
        bundle.join("Calendar").to_str().unwrap(),
    ]);
    let app = bundle.to_str().unwrap();
    let source = fs::read_to_string(apple.join("swift/DatePicker.swift")).unwrap();
    let edit = |text: &str, old: &str, new: &str| {
        assert_eq!(text.matches(old).count(), 1, "{old}");
        text.replace(old, new)
    };
    let metrics = fs::read_to_string(apple.join("glass/ButtonMetrics.swift")).unwrap();
    let probe = "let button = UIButton(type: .system)";
    let metrics = edit(
        &metrics,
        probe,
        &format!("CalendarScene.didCapture()\n    {probe}"),
    );
    for seeded in [true, false] {
        let (picker_source, button_source, expected) = if seeded {
            (
                edit(&source, "value.valid ? components : nil", "components"),
                edit(
                    &metrics,
                    "symbol : .zero, width, title",
                    "symbol : .zero, -1, title",
                ),
                "Unexpected selected day",
            )
        } else {
            (source.clone(), metrics.clone(), "Calendar checks passed")
        };
        fs::write(&picker, picker_source).unwrap();
        fs::write(&meter, button_source).unwrap();
        run_swift_in(&apple, &compile, dir.path()).unwrap();
        run("codesign", &strings(&["--force", "--sign", "-", app])).unwrap();
        simctl(&["install", &sim.id, app]).unwrap();

        let check = |args: &[&str], expected: &str| {
            let mut command = vec!["launch", "--console", sim.id.as_str(), id.as_str()];
            command.extend_from_slice(args);
            let log = simctl(&command).map_err(|e| e.to_string())?;
            if !log.lines().any(|line| line.trim() == expected) {
                return Err(format!("Expected {expected}\n{log}"));
            }
            print!("{log}");
            Ok(())
        };
        let result = check(&[], expected).and_then(|()| {
            let cases = if seeded {
                &languages[..1]
            } else {
                &languages[..]
            };
            for &language in cases {
                let ok = format!("First dates fit in {language}");
                check(
                    &[
                        "--first-fit",
                        "-AppleLanguages",
                        &format!("({language})"),
                        "-AppleLocale",
                        language,
                    ],
                    if seeded {
                        "Date field would resize"
                    } else {
                        &ok
                    },
                )?;
            }
            Ok(())
        });
        simctl(&["uninstall", &sim.id, &id]).unwrap();
        result.unwrap();
    }
}
