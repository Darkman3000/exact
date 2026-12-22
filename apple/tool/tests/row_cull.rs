//! XCTest reads a list whose far rows are culled from the render tree (expo/exact#8564).
//! Seeded by hand: without the `isHidden` override in Style.swift, the last row is missing.
use exact_apple_tool::{
    build::{self, Options},
    root, run,
    simulator::Simulator,
    strings, Result,
};
use std::fs;

#[test]
#[ignore = "requires the simulator catalogue and an outside XCTest reader"]
fn culled_rows_stay_in_the_accessibility_tree() -> Result<()> {
    let tests = root().join("apple/tool/tests");
    let fixture = tests.join("row_cull");
    let temp = root()
        .join("target/row-cull-xctest")
        .join(std::process::id().to_string());
    let project = temp.join("Observe.xcodeproj");
    let scheme = "xcshareddata/xcschemes/Observe.xcscheme";
    fs::create_dir_all(project.join(scheme).parent().unwrap()).map_err(|e| e.to_string())?;
    let template = tests.join("dialog_access/Observe.xcodeproj");
    for path in ["project.pbxproj", scheme] {
        fs::copy(template.join(path), project.join(path)).map_err(|e| e.to_string())?;
    }
    fs::copy(fixture.join("Observe.swift"), temp.join("Observe.swift"))
        .map_err(|e| e.to_string())?;
    let products = [build::build_app_from(
        Options {
            simulator: true,
            development: false,
            reference: false,
        },
        "row-cull",
        &fixture.join("app.contract"),
    )?];
    let derived = temp.join("build");
    let command = strings(&[
        "-project",
        project.to_str().unwrap(),
        "-scheme",
        "Observe",
        "-derivedDataPath",
        derived.to_str().unwrap(),
        "-jobs",
        "6",
        "-parallel-testing-enabled",
        "NO",
        "ARCHS=arm64",
        "CODE_SIGNING_ALLOWED=NO",
        "-destination",
        "generic/platform=iOS Simulator",
        "-quiet",
        "build-for-testing",
    ]);
    run("xcodebuild", &command)?;
    let builds = derived.join("Build/Products");
    let mut plans = Vec::new();
    for entry in fs::read_dir(&builds).map_err(|error| format!("{}: {error}", builds.display()))? {
        let path = entry.map_err(|error| error.to_string())?.path();
        if path.extension().is_some_and(|kind| kind == "xctestrun") {
            plans.push(path);
        }
    }
    let [plan] = plans.as_slice() else {
        return Err(format!(
            "expected one compiled XCTest plan in {}: {plans:?}",
            builds.display()
        )
        .into());
    };
    let device = Simulator::named_for_automation(&format!("row-cull-{}", std::process::id()))?;
    for product in &products {
        device.install(product)?;
    }
    let command = strings(&[
        "-xctestrun",
        plan.to_str().ok_or("XCTest plan path must be UTF-8")?,
        "-destination",
        &format!("id={}", device.id),
        "-parallel-testing-enabled",
        "NO",
        "test-without-building",
    ]);
    let report = run("xcodebuild", &command)?;
    for line in report
        .lines()
        .filter(|line| line.contains("ROW CULL ACCESS") || line.contains("Executed "))
    {
        eprintln!("{line}");
    }
    Ok(())
}
