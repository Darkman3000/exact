use super::*;
use crate::build::{align, development_key, io, sign_aligned};

#[cfg(windows)]
pub fn package_hybrid(stage: &Path, app: &Path) -> Result<HybridSizes> {
    package_hybrid_to(stage, app, &stage.join("signed.apk"), None)
}

#[cfg(windows)]
/// Publish to a separate destination, optionally requiring the current Contract plan.
pub fn package_hybrid_to(
    stage: &Path,
    app: &Path,
    output: &Path,
    plan: Option<&exact_plan::Plan>,
) -> Result<HybridSizes> {
    package(&Sdk::for_verification(None)?, stage, app, output, plan)
}

fn package(
    sdk: &Sdk,
    stage: &Path,
    app: &Path,
    output: &Path,
    plan: Option<&exact_plan::Plan>,
) -> Result<HybridSizes> {
    let scratch = io(
        tempfile::tempdir_in(output.parent().ok_or("Missing APK output directory")?),
        "create APK staging directory",
    )?;
    let dir = scratch.path();
    assemble(sdk, stage, dir)?;
    let key = dir.join("development.p12");
    development_key(sdk, &key, "365")?;
    let apk = sign_aligned(sdk, dir, &key)?;
    let opts = HybridVerifyOptions {
        apk,
        app_dir: Some(app.into()),
        unstripped_android: Some(dir.join("host.so")),
        ..HybridVerifyOptions::for_host_pack(plan)
    };
    let sizes = verify_hybrid_apk(&opts)?;
    io(fs::rename(opts.apk, output), "publish verified APK")?;
    Ok(sizes)
}

fn assemble(sdk: &Sdk, stage: &Path, dir: &Path) -> Result<()> {
    io(stage_payload(stage, dir), "stage hybrid APK inputs")?;
    // aapt -u keeps extra entries and can skip replacements based on timestamps.
    let aapt = || sdk.command(&sdk.zip);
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
    let library = dir.join("payload").join(HYBRID_LIB);
    crate::build::strip_library(sdk, &dir.join("host.so"), &library)?;
    // Only package mode honors -0 for memory-mapped libraries.
    run(
        aapt()
            .current_dir(dir)
            .args(["package", "-u", "-0", "dex", "-0", "so"])
            .args(["-F", "unsigned.apk", "payload"]),
        "store DEX and libraries",
    )?;
    check_hybrid_entries(&dir.join("unsigned.apk"))?;
    align(sdk, dir)
}

fn stage_payload(stage: &Path, dir: &Path) -> std::io::Result<()> {
    use std::io::Error;
    let payload = dir.join("payload");
    fs::create_dir(&payload)?;
    fs::copy(stage.join("unsigned.apk"), dir.join("unsigned.apk"))?;
    fs::copy(stage.join(crate::STAGED_HOST), dir.join("host.so"))?;
    let mut dex = Vec::new();
    let source = stage.join("dex");
    for file in fs::read_dir(&source)? {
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

#[cfg(test)]
mod tests;
