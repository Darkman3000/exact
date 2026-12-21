use super::*;
use crate::activity::{manifest_link, write_manifest};
use crate::build::{align, development_key, io, sign_aligned};
use crate::sdk::tool_path;
use exact_core_plan::presentation::literals::text_interface;
use exact_plan::Plan;

#[cfg(windows)]
pub fn package_hybrid(stage: &Path, app: &Path) -> Result<HybridSizes> {
    package_hybrid_to(stage, app, &stage.join("signed.apk"), None, None)
}

/// Relink only when the caller provides fresh assets and the matching Contract plan.
pub fn package_hybrid_to(
    stage: &Path,
    app: &Path,
    output: &Path,
    plan: Option<&Plan>,
    assets: Option<&Path>,
) -> Result<HybridSizes> {
    let sdk = &Sdk::for_verification(None)?;
    let parent = output.parent().ok_or("Missing APK output directory")?;
    let scratch = io(tempfile::tempdir_in(parent), "create APK staging directory")?;
    let dir = &tool_path(scratch.path())?;
    if assets.is_some() {
        let plan = plan.ok_or("Missing Android plan")?;
        link(sdk, stage, app, dir, plan)?;
    } else {
        io(
            fs::copy(stage.join("unsigned.apk"), dir.join("unsigned.apk")),
            "copy linked resources",
        )?;
    }
    let from_host_jars = assemble(sdk, stage, dir, assets)?;
    let key = dir.join("development.p12");
    development_key(sdk, &key, "365")?;
    let opts = HybridVerifyOptions {
        from_host_jars,
        apk: sign_aligned(sdk, dir, &key)?,
        app_dir: Some(app.into()),
        unstripped_android: Some(dir.join("host.so")),
        ..HybridVerifyOptions::for_host_pack(plan)
    };
    let sizes = verify_hybrid_apk(&opts)?;
    io(fs::rename(opts.apk, output), "publish verified APK")?;
    Ok(sizes)
}

/// Return whether D8 compiled the payload so verification can check unshrunk classes.
fn assemble(sdk: &Sdk, stage: &Path, dir: &Path, assets: Option<&Path>) -> Result<bool> {
    use crate::HostCode;
    let code = crate::host_code(stage)?;
    let from_host_jars = !matches!(code, HostCode::Dex);
    let payload = dir.join("payload");
    let step = "stage hybrid APK inputs";
    io(fs::create_dir(&payload), step)?;
    let host = stage.join(crate::STAGED_HOST);
    io(fs::copy(host, dir.join("host.so")), step)?;
    if from_host_jars {
        let stage = io(std::path::absolute(stage), "resolve host JAR paths")?;
        let stage = tool_path(&stage)?;
        let jars = if let HostCode::Kotlin(lib) = code {
            compile_kotlin(sdk, &stage.join("kotlin"), dir, &tool_path(&lib)?)?
        } else {
            crate::HOST_JARS.map(|name| stage.join(name))
        };
        run(
            sdk.dex(dir, HYBRID_MIN_SDK, "payload").args(jars),
            "compile Android host DEX",
        )?;
    } else {
        io(copy_dex(&stage.join("dex"), &payload), step)?;
    }
    // aapt -u keeps extra entries and can skip replacements based on timestamps.
    #[cfg(windows)]
    let aapt = || sdk.command(&sdk.zip);
    #[cfg(unix)]
    let aapt = || sdk.command(&sdk.aapt2.with_file_name("aapt"));
    let entries = run(
        aapt().current_dir(dir).args(["list", "unsigned.apk"]),
        "inspect linked resources",
    )?;
    for name in entries.lines() {
        if name.ends_with(".dex") || name.starts_with("lib/") {
            return Err(format!(
                "unsigned.apk contains {name}. Link only resources and assets."
            ));
        }
    }
    let library = payload.join(HYBRID_LIB);
    crate::build::strip_library(sdk, &dir.join("host.so"), &library)?;
    // Windows AAPT2 -A writes backslashes in nested asset names. Package mode uses slashes.
    run(
        aapt()
            .current_dir(dir)
            .args(["package", "-u", "-0", "dex", "-0", "so", "-0", "plan"])
            // Staging already filtered the assets. AAPT defaults also drop _* and CVS directories.
            .args(["--ignore-assets", "!.git"])
            .args(["-F", "unsigned.apk", "payload"])
            .args(assets.map(tool_path).transpose()?),
        "store DEX and libraries",
    )?;
    check_hybrid_entries(&dir.join("unsigned.apk"))?;
    align(sdk, dir)?;
    Ok(from_host_jars)
}

fn compile_kotlin(sdk: &Sdk, src: &Path, dir: &Path, lib: &Path) -> Result<[PathBuf; 2]> {
    let mut sources = Vec::new();
    let stub = src.join("Tier2HostStub.kt").is_file();
    for entry in io(fs::read_dir(src), "list Kotlin sources")? {
        let file = io(entry, "read Kotlin source")?.path();
        if file.extension().is_some_and(|ext| ext == "kt")
            && !(stub && file.ends_with("Tier2Shaper.kt"))
            && file.is_file()
        {
            sources.push(file);
        }
    }
    sources.sort();
    let runtime = lib.join("kotlin-stdlib.jar");
    let cp = std::env::join_paths([&sdk.jar, &runtime]).map_err(|e| e.to_string())?;
    let compiler = std::env::join_paths([lib.join("*")]).map_err(|e| e.to_string())?;
    run(
        sdk.command(&sdk.javac.with_file_name("java.exe"))
            .current_dir(dir)
            .arg("-cp")
            .arg(compiler)
            .args([
                "org.jetbrains.kotlin.cli.jvm.K2JVMCompiler",
                "-jvm-target",
                "17",
                "-no-stdlib",
                "-no-reflect",
                "-classpath",
            ])
            .arg(cp)
            .args(["-d", "classes"])
            .args(sources),
        "compile Android host Kotlin",
    )?;
    let classes = dir.join("classes/exact/android");
    for name in compile_only_classes(src) {
        let file = classes.join(format!("{name}.class"));
        if io(file.try_exists(), "check Kotlin stub")? {
            io(fs::remove_file(file), "remove Kotlin stub")?;
        }
    }
    run(
        sdk.command(&sdk.javac.with_file_name("jar.exe"))
            .current_dir(dir)
            .args(["cf", "app-classes.jar", "-C", "classes", "."]),
        "archive Android host classes",
    )?;
    Ok(["app-classes.jar".into(), runtime])
}

fn compile_only_classes(src: &Path) -> impl Iterator<Item = &'static str> {
    let placement = src.join("PlacementStub.kt").is_file();
    let commands =
        src.join("FieldCommandsStub.kt").is_file() && src.join("ListRevealsStub.kt").is_file();
    "ImageEventsStubKt images/ImageResultsStubKt SettingsStubKt ScrollSnapStubKt
        orientation/ScreenActivityStubKt power/WakeActivityStubKt OpenUrlStubKt ExactGradientsStubKt
        ExactPickerHostStubKt FieldCommandsStubKt SceneOverflowStubKt ListRevealsStubKt PlacementStubKt
        ExactLocalCallsStubKt ExactWallClockStubKt ExactPageStubKt ExactNativeViewHostStubKt GrowingFieldStubKt"
        .split_whitespace()
        .chain(placement.then_some("PlacementStub"))
        .chain(placement.then_some("PlacementNative"))
        .chain(commands.then_some("SceneCommandsKt"))
}

fn copy_dex(source: &Path, payload: &Path) -> std::io::Result<()> {
    use std::io::Error;
    let mut dex = Vec::new();
    for file in fs::read_dir(source)? {
        let name = file?.file_name();
        if let Some(name) = name.to_str().filter(|n| n.ends_with(".dex")) {
            let index =
                dex_entry_index(name).ok_or_else(|| Error::other("invalid DEX filename"))?;
            dex.push((index, name.to_owned()));
        }
    }
    order_dex(&mut dex).map_err(Error::other)?;
    for (_, name) in dex {
        fs::copy(source.join(&name), payload.join(name))?;
    }
    Ok(())
}

fn link(sdk: &Sdk, stage: &Path, app: &Path, dir: &Path, plan: &Plan) -> Result<()> {
    check_resource_plan(stage, plan)?;
    let opts = HybridVerifyOptions {
        app_dir: Some(app.into()),
        ..Default::default()
    };
    let package = resolve_expectations(&opts)?.package;
    let label = contract::Manifest::read(app)?
        .name
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('"', "&quot;");
    let xml = include_str!("../../../hybrid/app/src/main/AndroidManifest.xml")
        .replace("EXACT_PACKAGE", &package)
        .replace("EXACT_APP_NAME", &label);
    write_manifest(dir, &xml)?;
    run(&mut manifest_link(sdk, dir), "link Android resources").map(drop)
}

pub fn check_resource_plan(stage: &Path, plan: &Plan) -> Result<()> {
    let archive = stage.join("unsigned.apk");
    let bytes = io(fs::read(archive), "read Android host pack")?;
    check_plan(&bytes, plan)
}

fn check_plan(bytes: &[u8], plan: &Plan) -> Result<()> {
    let dir = verify::zip_directory(Cursor::new(bytes)).ok_or(INVALID_ZIP)?;
    let mut stored = None;
    for item in dir.entries(bytes, None, INVALID_ZIP) {
        let item = item?;
        match item.name {
            HYBRID_PLAN if stored.is_none() && item.method == 0 => stored = Some(item.data),
            "AndroidManifest.xml" | "resources.arsc" | HYBRID_ADMISSION => {}
            name if is_bundled_asset(name, &BUNDLED_IMAGE_EXTS) => {}
            name => return Err(format!("Cannot relink Android host entry {name}")),
        }
    }
    let bytes = stored.ok_or("Missing stored app.plan in Android host pack.")?;
    let old = Plan::decode(bytes).map_err(|e| e.to_string())?;
    if old.code != plan.code || text_interface(&old)? != text_interface(plan)? {
        return Err("Restage the Android host after a plan change.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests;
