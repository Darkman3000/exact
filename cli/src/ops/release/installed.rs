#[cfg(windows)]
use super::android;
use super::{Path, PathBuf, Request};

#[cfg(windows)]
pub(super) fn windows_recipe(root: &Path, app: Option<&Path>) -> Result<(), String> {
    let missing =
        "Select a Windows toolchain with an android-builder part or use --host-pack STAGE.";
    let core = exact_toolchain::manifest(root).map_err(|e| format!("{e}. {missing}"))?;
    if !core.parts.contains_key("android-builder")
        || !core.files.contains_key("android/unsigned.apk")
    {
        return Err(missing.into());
    }
    let example = root.join("examples/hello");
    let app = app.unwrap_or(&example);
    exact_android_tool::check_plain_app(app)?;
    let sdk =
        |dir: &Path| exact_android_tool::minimum_sdk(&contract::Manifest::read(dir)?.json, false);
    let api = sdk(&example)?;
    if sdk(app)? != api {
        return Err(format!(
            "Select a host with the app's minimum SDK. This Android host requires API {api}."
        ));
    }
    android::compile(app, Some(&root.join("android")), true).map(drop)
        .map_err(|e| format!("{e} The installed host fits Hello with edited text. For a different plan, use --host-pack STAGE."))
}

// A plan only inspects the pin. The actual build resolves it against the
// origin and cache chosen by the bootstrap, before starting any host tools.
pub(super) fn installed_builder(
    request: &Request,
    usage: exact_toolchain::Use,
) -> Result<Option<PathBuf>, String> {
    let Some(root) = std::env::var_os("EXACT_TOOLCHAIN_ROOT").map(PathBuf::from) else {
        return Ok((usage == exact_toolchain::Use::AndroidBuild)
            .then(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("..")));
    };
    let core = exact_toolchain::manifest(&root).map_err(|e| e.to_string())?;
    let &[name] = exact_toolchain::parts_for(usage) else {
        return Err("Expected a single native builder part.".into());
    };
    if !core.parts.contains_key(name) {
        if !cfg!(windows)
            && usage == exact_toolchain::Use::AndroidBuild
            && root.join("android/hybrid/build.sh").is_file()
        {
            return Ok(Some(root));
        }
        return Err(format!(
            "This toolchain omits {name}. Select a toolchain release that includes {name}."
        ));
    }
    if request.flag("plan") {
        return Ok(None);
    }
    let mut installed = exact_toolchain::install_core_parts(&root, &core, usage, &request.cwd)
        .map_err(|e| e.to_string())?;
    installed
        .remove(name)
        .map(|part| Some(part.directory))
        .ok_or_else(|| format!("No installed {name} for this toolchain."))
}
