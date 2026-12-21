//! Link app-owned Android providers from the resolved plan (LLP 1172.008.003 D2–D3).
//! Kotlin checks the generated references against isolated provider sources.
mod account;
use crate::Result;
use exact_module_schema::{local, BundleContribution, ModuleSchema, Target, TypeRef};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::Path;

const API: &str = "package exact.android.app\n\nimport exact.android.*\n\n";

fn kotlin_type(t: &TypeRef) -> Result<String> {
    use TypeRef::*;
    Ok(match t {
        Unit => "Unit".into(),
        Bool => "Boolean".into(),
        Int { .. } => "Long".into(),
        Float { .. } => "Double".into(),
        String { .. } => "String".into(),
        Bytes { .. } => "ByteArray".into(),
        Option { inner } => {
            if matches!(**inner, Option { .. }) {
                return Err("Android providers cannot distinguish nested options".into());
            }
            format!("{}?", kotlin_type(inner)?)
        }
        List { item, .. } => format!("List<{}>", kotlin_type(item)?),
        Named { name } => format!("`{name}`"),
        Handle { .. } => return Err("Android local calls cannot encode handles".into()),
    })
}

fn bound(max: Option<u32>) -> i32 {
    max.and_then(|v| i32::try_from(v).ok()).unwrap_or(i32::MAX)
}

/// Emit typed Kotlin expressions instead of converting through a dynamically typed map.
fn codec(t: &TypeRef, value: Option<&str>, depth: usize) -> String {
    use TypeRef::*;
    let scalar = |method: &str| match value {
        Some(v) => format!("out.{method}({v})"),
        None => format!("args.{method}()"),
    };
    let var = format!("item{depth}");
    let nested = |ty| codec(ty, value.map(|_| var.as_str()), depth + 1);
    match t {
        Unit => scalar("unit"),
        Bool => scalar("boolean"),
        Int { .. } => scalar("integer"),
        Float { .. } => scalar("number"),
        String { .. } => scalar("text"),
        Bytes { .. } => scalar("bytes"),
        Option { inner } => match value {
            Some(v) => format!("out.option({v}) {{ {var} -> {} }}", nested(inner)),
            None => format!("args.option {{ {} }}", nested(inner)),
        },
        List { item, max_len } => {
            let n = bound(*max_len);
            match value {
                Some(v) => format!("out.list({v}, {n}) {{ {var} -> {} }}", nested(item)),
                None => format!("args.list({n}) {{ {} }}", nested(item)),
            }
        }
        Named { name } => match value {
            Some(v) => format!("put_{name}(out, {v})"),
            None => format!("get_{name}(args)"),
        },
        Handle { .. } => unreachable!("non-scalar type"),
    }
}

fn bindings(schema: &ModuleSchema, pkg: &str) -> Result<Option<String>> {
    fn arguments(fields: &[exact_module_schema::FieldDecl]) -> Vec<(&str, &TypeRef)> {
        fields.iter().map(|f| (f.name.as_str(), &f.ty)).collect()
    }

    // A selected slice grants updates the whole public surface recorded in the APK.
    let mut operations = BTreeMap::new();
    for op in &schema.operations {
        operations.insert(op.name.clone(), (arguments(&op.args), &op.result, None));
    }
    for value in &schema.published_values {
        operations.insert(value.name.clone(), (Vec::new(), &value.ty, None));
    }
    for stream in &schema.streams {
        let name = &stream.name;
        let encode = codec(&stream.item, Some("sample"), 0);
        let latest = matches!(
            stream.contract,
            exact_module_schema::StreamContract::LatestValue { .. }
        );
        let invoke = format!("{pkg}.`{name}`(context) {{ sample: {} ->\n            val out = Answer()\n            {encode}\n            emit(out.finish(), {latest})\n        }}", kotlin_type(&stream.item)?);
        operations.insert(name.clone(), (Vec::new(), &stream.item, Some(invoke)));
    }
    for view in &schema.views {
        let tag = local::view_tag(&schema.package_id, &view.name);
        for cmd in &view.commands {
            let mut fields = arguments(&cmd.args);
            let pairs = fields
                .iter()
                .enumerate()
                .map(|(i, (name, _))| format!("\"{name}\" to a{i}"))
                .collect::<Vec<_>>()
                .join(", ");
            let invoke = format!(
                "command(\"{tag}\", a{}, \"{}\", mapOf({pairs}))",
                fields.len(),
                cmd.name
            );
            fields.push(("target", &TypeRef::String { max_bytes: None }));
            let name = format!("{}.{}", view.name, cmd.name);
            operations.insert(name, (fields, &TypeRef::Unit, Some(invoke)));
        }
    }
    if operations.is_empty() {
        return Ok(None);
    }
    let mut src = format!("package {pkg}\n\nimport exact.android.ExactModuleContext\nimport exact.android.ExactCommand\nimport exact.android.app.Arguments\nimport exact.android.app.Answer\n\n");
    for shape in &schema.shapes {
        let name = &shape.name;
        let count = shape.fields.len();
        let mut fields = Vec::new();
        let mut read = Vec::new();
        let mut write = Vec::new();
        let mut wire_fields = shape.fields.iter().collect::<Vec<_>>();
        wire_fields.sort_by_key(|f| &f.name);
        for f in wire_fields {
            fields.push(format!("val `{}`: {}", f.name, kotlin_type(&f.ty)?));
            read.push(codec(&f.ty, None, 0));
            write.push(codec(&f.ty, Some(&format!("v.`{}`", f.name)), 0));
        }
        let class = if fields.is_empty() {
            "class"
        } else {
            "data class"
        };
        src.push_str(&format!(
            "{class} `{name}`({})\nprivate fun get_{name}(args: Arguments) = args.record({count}) {{ `{name}`({}) }}\nprivate fun put_{name}(out: Answer, v: `{name}`) = out.record({count}) {{\n    {}\n}}\n",
            fields.join(", "), read.join(", "), write.join("\n    ")
        ));
    }
    src.push_str("internal suspend fun invokeExact(context: ExactModuleContext, operation: String, bytes: ByteArray, command: ExactCommand, emit: suspend (ByteArray, Boolean) -> Unit): ByteArray {\n    val args = Arguments(bytes)\n    val out = Answer()\n    when (operation) {\n");
    for (name, (args, result, command)) in operations {
        src.push_str(&format!(
            "        \"{name}\" -> {{\n            args.start({})\n",
            args.len()
        ));
        let mut params = vec!["context".to_string()];
        // Contract lowers keyword arguments to one record, ordered by public field name.
        let mut wire = args.iter().enumerate().collect::<Vec<_>>();
        wire.sort_by_key(|(_, (name, _))| *name);
        for (i, (_, ty)) in wire {
            src.push_str(&format!(
                "            val a{i}: {} = {}\n",
                kotlin_type(ty)?,
                codec(ty, None, 0)
            ));
        }
        params.extend((0..args.len()).map(|i| format!("a{i}")));
        let invoke = command.unwrap_or_else(|| format!("{pkg}.`{name}`({})", params.join(", ")));
        src.push_str(&format!(
            "            args.end()\n            val value: {} = {invoke}\n            {}\n        }}\n",
            kotlin_type(result)?, codec(result, Some("value"), 0)
        ));
    }
    src.push_str(
        "        else -> error(\"Unknown local operation\")\n    }\n    return out.finish()\n}\n",
    );
    Ok(Some(src))
}

fn write(dir: &Path, name: &str, src: &str) -> Result<()> {
    fs::write(dir.join(name), src).map_err(|e| format!("staging {name}: {e}"))
}

fn needs_window_extensions(plan: &exact_plan::Plan) -> bool {
    use exact_plan::{bytecode::instructions, BindingKind, Opcode, StrId};

    if !plan.route_splits.is_empty() {
        return true;
    }
    let reads_fold = |id| {
        matches!(
            plan.str(plan.field(id).name),
            "devicePosture"
                | "horizontalViewportSegments"
                | "verticalViewportSegments"
                | "segments"
        )
    };
    if plan.resources.iter().any(|res| {
        plan.str(res.source) == "exactViewport" && plan.type_(res.ty).fields.iter().any(reads_fold)
    }) {
        return true;
    }

    // A style can interpolate a live value into a segment length. Follow its
    // inputs so a literal in a label alone never opts the app in.
    let mut pending: Vec<_> = plan
        .bindings
        .iter()
        .filter(|b| b.kind == BindingKind::Style)
        .map(|b| b.expr)
        .collect();
    let mut seen = HashSet::new();
    while let Some(code) = pending.pop() {
        if !seen.insert(code) {
            continue;
        }
        for ins in instructions(plan.code(code)).flatten() {
            let id = ins.args[0] as u32;
            match ins.op {
                Opcode::Str if plan.str(StrId(id)).contains("viewport-segment-") => return true,
                Opcode::LoadDerive => pending.push(plan.derives[id as usize].body),
                Opcode::LoadSlot => pending.push(plan.slots[id as usize].init),
                _ => {}
            }
        }
    }
    false
}

/// Stage a fresh directory outside the app. Publish it only after every provider passed.
pub fn stage_android_native_views(
    plan: &exact_plan::Plan,
    app: &Path,
    out: &Path,
) -> Result<usize> {
    let packages = plan.package_extensions();
    let mut providers = String::new();
    let mut views = String::new();
    let mut calls = String::new();
    let mut presentations = String::new();
    let mut destroy = String::new();
    let mut sources = 0;
    let has_views = exact_core_link::plan_uses_native_views(plan);
    let routes = local::protocol_routes(app)?;
    let open_url = exact_core_link::android_open_url(plan, app, false)
        .map_err(|(key, message)| format!("{key}: {message}"))?;
    let orientation = crate::activity::orientation(app)?;
    protocol::validate(plan, &routes)?;
    let has_local = packages.values().any(|id| id.starts_with("local/"));
    let has_account = plan.account_call().is_some();
    let folds = needs_window_extensions(plan);
    let needs_activity = orientation.is_some() || open_url.is_some() || folds;
    if !has_account && !has_views && !has_local && routes.is_empty() && !needs_activity {
        return Ok(0);
    }
    let root = app.canonicalize().map_err(|e| e.to_string())?;
    let parent = out
        .parent()
        .ok_or("missing staging parent")?
        .canonicalize()
        .map_err(|e| e.to_string())?;
    if parent.starts_with(&root) || out.symlink_metadata().is_ok() {
        return Err("Android staging requires a fresh directory outside the app".into());
    }
    let tmp = tempfile::tempdir_in(&parent).map_err(|e| e.to_string())?;
    let dir = tmp.path();
    let account = if has_account {
        sources += 1;
        account::stage(&root, plan, dir, &mut calls, &mut presentations)?
    } else {
        String::new()
    };
    let mut permissions = BTreeSet::new();
    let mut libraries = libraries::Libraries::default();
    for (idx, (&ext, &id)) in packages.iter().enumerate() {
        if !id.starts_with("local/") {
            continue;
        }
        if ext != id {
            bail!("invalid local Android binding for {id}");
        }
        let mut schema = local::load(&root, id, Target::Android)?;
        let slug = local::slug(id)?;
        let module = root.join("modules").join(slug);
        let pkg = local::kotlin_package(slug);
        let paths = schema.slices[0]
            .adapter_sources(Target::Android)
            .ok_or_else(|| format!("missing Android source for {id}"))?;
        for path in paths {
            let src =
                fs::read_to_string(module.join(path)).map_err(|e| format!("{id}/{path}: {e}"))?;
            write(dir, &format!("provider_{idx}_{sources}.kt"), &src)?;
            sources += 1;
        }
        let approved = match libraries.stage(&root, &module, dir, &mut schema) {
            Ok(names) => names,
            Err(error) => {
                libraries.refusals.push(error);
                continue;
            }
        };
        for op in schema
            .operations
            .iter()
            .filter(|op| op.requires_user_activation)
        {
            let names = approved
                .iter()
                .map(|p| format!("\"{p}\""))
                .collect::<Vec<_>>()
                .join(", ");
            presentations.push_str(&format!(
                "        \"{id}/{}\" -> setOf<String>({names})\n",
                op.name
            ));
        }
        permissions.extend(approved);
        for view in &schema.views {
            let tag = local::view_tag(id, &view.name);
            views.push_str(&format!(
                "            \"{tag}\" to ExactNativeFactory.bind(m{idx}, \"{}\"),\n",
                view.name
            ));
        }
        if !schema.views.is_empty() {
            providers.push_str(&format!(
                "        private val m{idx} = lazy<ExactModule> {{ {pkg}.exactModule(context) }}\n"
            ));
            destroy.push_str(&format!("            if (m{idx}.isInitialized()) runCatching {{ m{idx}.value.destroy() }}\n"));
        }
        if let Some(src) = bindings(&schema, &pkg)? {
            write(dir, &format!("bindings_{idx}.kt"), &src)?;
            calls.push_str(&format!(
                "        \"{id}\" -> {pkg}.invokeExact(context, operation, arguments, command) {{ bytes, latest -> emitSample(context, bytes, latest) }}\n"
            ));
        }
    }
    if !libraries.refusals.is_empty() {
        return Err(libraries.refusals.join("\n"));
    }
    if has_views && views.is_empty() {
        return Err("A native view tag alone has no Android implementation. Import the view from local/<slug> and add its provider under modules/<slug>/android/".into());
    }
    if !views.is_empty() {
        write(dir, "nv_entry.kt", &format!(
            "{API}class GeneratedExactModuleEntry : ExactModuleEntry {{\n    override fun create(context: ExactModuleContext) = object : ExactModule(context) {{\n{providers}        override val views = mapOf(\n{views}        )\n        override fun destroy() {{\n{destroy}        }}\n    }}\n}}\n"
        ))?;
    }
    if !calls.is_empty() {
        write(dir, "LocalValues.kt", include_str!("LocalValues.kt"))?;
        write(dir, "calls.kt", &format!("{API}class GeneratedLocalCalls : ExactOperationEntry {{\n{account}    override fun presentation(packageId: String, operation: String): Set<String>? = when (\"$packageId/$operation\") {{\n{presentations}        else -> null\n    }}\n    override suspend fun invoke(context: ExactModuleContext, packageId: String, operation: String, arguments: ByteArray, command: ExactCommand): ByteArray = when (packageId) {{\n{calls}        else -> error(\"Unknown local package\")\n    }}\n}}\n"))?;
    }
    if has_local && views.is_empty() && calls.is_empty() {
        return Err("no supported Android call or view for the selected local package".into());
    }
    let mut contributions = permissions
        .into_iter()
        .map(|name| BundleContribution::AndroidPermission { name })
        .collect::<Vec<_>>();
    if folds {
        contributions.push(BundleContribution::AndroidManifestFragment {
            path: "src/native_views/window-extensions.xml".into(),
            xml: include_str!("native_views/window-extensions.xml").into(),
        });
    }
    let base = include_str!("../../hybrid/app/src/main/AndroidManifest.xml");
    let mut manifest =
        exact_module_schema::android::assemble_android_manifest(base, &contributions)?;
    if let Some((name, _)) = orientation {
        let launch = r#"android:name="exact.android.ExactActivity""#;
        let (before, after) = manifest
            .split_once(launch)
            .ok_or("missing Android launch activity")?;
        manifest = format!(r#"{before}{launch} android:screenOrientation="{name}"{after}"#);
        if name == "nosensor" {
            write(dir, "natural-orientation", "")?;
        }
    }
    if let Some(grants) = open_url {
        // Direct startActivity needs no package queries, even on Android 11+.
        // Only registered inbound protocols also get a VIEW filter.
        let schemes = grants.iter().chain(routes.keys()).collect::<BTreeSet<_>>();
        let names = schemes
            .into_iter()
            .map(|s| protocol::literal(s))
            .collect::<Result<Vec<_>>>()?;
        fs::create_dir(dir.join("url")).map_err(|e| e.to_string())?;
        write(
            dir,
            "url/OpenUrlGrants.kt",
            &format!(
                "package exact.android\n\ninternal val openUrlGrants: Set<String> = setOf({})\n",
                names.join(", ")
            ),
        )?;
    }
    let manifest = protocol::stage(dir, manifest, &routes)?;
    write(dir, "AndroidManifest.xml", &manifest)?;
    if has_local {
        let release = local::release(&root, plan, Target::Android)?
            .ok_or("missing release record for local Android providers")?;
        let inventory = libraries.resources.link(dir, &release)?;
        let marker = release_class(&release, inventory.as_deref());
        write(
            dir,
            "release.kt",
            &format!("package exact.android.app\n\ninternal class {marker}\n"),
        )?;
        fs::write(dir.join("ExactModules.json"), release).map_err(|e| e.to_string())?;
    }
    fs::rename(dir, out).map_err(|e| format!("cannot publish Android sources: {e}"))?;
    Ok(sources)
}

// The APK must contain the carrier compiled for these native inputs, even when a
// previous build used the same provider package and the same Kotlin entry names.
const RELEASE_CLASS: &str = "ExactModuleRelease_";

fn release_class(release: &[u8], resources: Option<&[u8]>) -> String {
    let mut hash = Sha256::new();
    hash.update(release);
    hash.update([0]);
    hash.update(resources.unwrap_or_default());
    format!("{RELEASE_CLASS}{:x}", hash.finalize())
}

pub(crate) fn check_release_class(
    classes: &HashSet<String>,
    release: Option<&[u8]>,
    resources: Option<&[u8]>,
) -> Result<()> {
    let expected = release.map(|bytes| release_class(bytes, resources));
    let mut markers = classes
        .iter()
        .filter_map(|name| name.strip_prefix("exact.android.app."))
        .filter(|name| name.starts_with(RELEASE_CLASS));
    if markers.next() != expected.as_deref() || markers.next().is_some() {
        return Err(
            "Android provider DEX disagrees with the module release. Rebuild the app.".into(),
        );
    }
    Ok(())
}

mod gradle;
mod libraries;
pub(crate) mod protocol;
pub(crate) mod resources;

#[cfg(test)]
mod sdk_tests;
