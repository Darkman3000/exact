use super::{
    gradle,
    resources::{Archive, Resources},
};
use crate::Result;
use exact_module_schema::{local, ModuleSchema};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Deserialize)]
struct Pin {
    module: String,
    version: String,
    digest: String,
    via: String,
}

#[derive(Deserialize)]
struct Contribution {
    requests: BTreeSet<(String, String)>,
    refusals: Vec<String>,
    pins: Vec<Pin>,
    archives: Vec<Archive>,
}

#[derive(Default)]
pub(super) struct Libraries {
    pins: BTreeMap<String, Pin>,
    pub(super) resources: Resources,
    pub(super) refusals: Vec<String>,
}

impl Libraries {
    fn merge(&mut self, package: &str, mut pin: Pin) -> Result<()> {
        pin.via = format!(
            "{package} -> {} ({} sha256 {})",
            pin.via, pin.version, pin.digest
        );
        if let Some(first) = self.pins.get(&pin.module) {
            if first.version != pin.version || first.digest != pin.digest {
                return Err(format!(
                    "conflicting Android SDK pins for {}: {} and {}",
                    pin.module, first.via, pin.via
                ));
            }
        } else {
            self.pins.insert(pin.module.clone(), pin);
        }
        Ok(())
    }

    pub(super) fn check(&self) -> Result<()> {
        if self.refusals.is_empty() {
            Ok(())
        } else {
            Err(self.refusals.join("\n"))
        }
    }

    /// With no output directory, read only manifests already supplied by the app.
    pub(super) fn inspect(
        &mut self,
        app: &Path,
        module: &Path,
        out: Option<&Path>,
        schema: &mut ModuleSchema,
        min_sdk: u32,
    ) -> Result<Vec<String>> {
        let id = &schema.package_id;
        let android = module.join("android");
        let sdk = android.join("SDK");
        let inputs = local::inputs(app, id)?;
        let artifacts: Vec<_> = inputs
            .iter()
            .filter(|p| {
                p.parent() == Some(android.as_path())
                    && p.extension()
                        .is_some_and(|s| s != "kt" && (out.is_some() || s != "jar"))
            })
            .collect();
        let has_sdk = out.is_some() && inputs.iter().any(|p| p.starts_with(&sdk));
        if artifacts.is_empty() && !has_sdk {
            return Ok(Vec::new());
        }
        let mut command = std::process::Command::new("python3");
        command.args(["-I", "-c", STAGE]);
        let scratch;
        if let Some(dir) = out {
            scratch = tempfile::tempdir_in(dir).map_err(|e| e.to_string())?;
            if has_sdk {
                gradle::resolve(&sdk, &inputs, scratch.path()).map_err(|e| format!("{id}: {e}"))?;
            }
            command.arg(scratch.path());
        } else {
            command.arg("--check");
        }
        let output = crate::sdk::run(command.arg(min_sdk.to_string()).args(artifacts), id)?;
        let result: Contribution = serde_json::from_str(&output).map_err(|e| e.to_string())?;
        self.refusals
            .extend(result.refusals.into_iter().map(|r| format!("{id} -> {r}")));
        for pin in result.pins {
            let conflict = self.merge(id, pin).err();
            self.refusals.extend(conflict);
        }
        for archive in result.archives {
            self.refusals.extend(self.resources.add(id, archive).err());
        }
        local::android_permissions(app, schema, &result.requests)
    }
}

// Inspect ZIP and XML with the same Python runtime as the Android builder.
const STAGE: &str = r#"
from pathlib import Path
import hashlib, io, json, os, re, sys, zipfile
import xml.etree.ElementTree as ET

scratch = None if sys.argv[1] == '--check' else Path(sys.argv[1])
out = scratch.parent if scratch else None
app_minimum = int(sys.argv[2])
requests = []
refusals = []
pins = []
archives = []
android = '{http://schemas.android.com/apk/res/android}'

def refuse(source, problem, remedy):
    line = f'{source}: {problem}. {remedy}.'
    refusals.append(line if line.isprintable() else repr(line))

def manifest(data, source):
    try:
        root = ET.fromstring(data)
        if root.tag != 'manifest':
            raise ValueError('expected a manifest root element')
    except (ET.ParseError, ValueError, LookupError) as error:
        refuse(source, str(error), 'Supply a valid Android manifest')
        return ''
    for attr in sorted(set(root.attrib) - {'package', android+'versionCode', android+'versionName'}):
        refuse(source, 'unsupported Android manifest attribute ' + attr, 'Remove the attribute')
    for node in root:
        name = node.get(android+'name', '')
        if not len(node) and node.tag == 'uses-permission' and set(node.attrib) == {android+'name'}:
            if re.fullmatch('[a-zA-Z_][a-zA-Z_0-9.]+', name):
                requests.append((name, source if source.isprintable() else repr(source)))
            else:
                refuse(source, 'invalid uses-permission name', 'Use a literal permission name')
        elif node.tag == 'uses-sdk':
            if len(node) or set(node.attrib) - {android+'minSdkVersion'}:
                refuse(source, 'unsupported uses-sdk declaration', 'Keep only android:minSdkVersion')
            minimum = node.get(android+'minSdkVersion', '1')
            try:
                minimum = int(minimum)
            except ValueError:
                refuse(source, 'invalid minSdkVersion ' + minimum, 'Use a literal API level')
                continue
            if minimum > app_minimum:
                refuse(source, f'requires API {minimum} but the app selects API {app_minimum}',
                       'Choose a compatible library or raise host.android.minSdkVersion if supported')
        else:
            if node.tag == 'application':
                for child in node:
                    label = ('application/' + child.tag + ' ' + child.get(android+'name', '')).strip()
                    refuse(source, 'unsupported Android contribution ' + label,
                           'Module manifests cannot add children to <application> (LLP 1172.008.003 D2–D3). '
                           'Remove this element or use a library without it')
                if not node.attrib:
                    continue
            label = (node.tag + ' ' + name).strip()
            refuse(source, 'unsupported Android contribution ' + label, 'Use a library without this manifest declaration')
    return root.get('package','')

def resources(z, source, data, namespace):
    entries = [e for e in z.infolist() if e.filename.startswith('res/') and not e.is_dir()]
    if not entries:
        return
    if not re.fullmatch(r'[a-zA-Z_][a-zA-Z0-9_]*(?:[.][a-zA-Z_][a-zA-Z0-9_]*)+',namespace):
        refuse(source + '!/AndroidManifest.xml', 'expected an Android library package', 'Set a qualified package name')
    digest = hashlib.sha256(data).hexdigest()
    archives.append(dict(namespace=namespace,digest=digest,archive=source))
    base = out / '.resources' / digest
    extract = not base.exists() and not refusals
    for e in entries:
        name = e.filename
        if not re.fullmatch(r'res/(?:values|anim|animator|color|drawable|font|interpolator|layout|menu|mipmap|navigation|raw|transition|xml)(?:-[a-zA-Z0-9_+-]+)?/[a-zA-Z0-9_+-]+(?:[.]9)?[.](?:xml|png|jpg|jpeg|webp|gif|ttf|otf|json|txt|ogg|wav|mp3)', name):
            refuse(source + '!/' + name, 'unsupported Android resource path', 'Use a library with supported resource paths')
            continue
        if not extract:
            continue
        target = base / name
        target.parent.mkdir(parents=True, exist_ok=True)
        with target.open('xb') as f:
            f.write(z.read(e))

def stage(source, data, product=False, nested=False):
    if source == 'AndroidManifest.xml':
        return manifest(data, source)
    if not nested and Path(source).suffix not in ('.jar', '.aar'):
        return refuse(source, 'unsupported Android runtime artifact', 'Supply a JAR or AAR')
    try:
        archive = zipfile.ZipFile(io.BytesIO(data))
    except (zipfile.BadZipFile, ValueError) as error:
        return refuse(source, str(error), 'Supply a valid JAR or AAR')
    with archive as z:
        names = z.namelist()
        if source.endswith('.jar'):
            if not any(n.endswith('.class') for n in names):
                if product and all(n.startswith('META-INF/') for n in names):
                    return
                return refuse(source, 'expected a compiled Android library', 'Supply a JAR with compiled classes')
            target = out / (hashlib.sha256(data).hexdigest()+'.jar')
            if not target.exists():
                target.write_bytes(data)
            return
        if len(names) != len(set(names)) or 'AndroidManifest.xml' not in names:
            refuse(source, 'expected unique Android library entries and manifest', 'Supply a valid AAR with AndroidManifest.xml')
        else:
            namespace = manifest(z.read('AndroidManifest.xml'), source + '!/AndroidManifest.xml')
            if out:
                resources(z, source, data, namespace)
        if not out:
            return
        for entry in z.infolist():
            n = entry.filename
            if entry.is_dir() or n.startswith(('META-INF/', 'res/')) or not entry.file_size:
                continue
            if n in ('AndroidManifest.xml', 'R.txt', 'public.txt', 'lint.jar', 'annotations.zip'):
                continue
            member = source + '!/' + n
            if n == 'classes.jar' or n.startswith('libs/') and n.endswith('.jar'):
                stage(member, z.read(entry), nested=True)
            else:
                kind = 'consumer shrinker rules' if n == 'proguard.txt' else {
                    'jni': 'native shared objects', 'prefab': 'Prefab files', 'assets': 'embedded assets'
                }.get(n.split('/')[0], 'this entry')
                refuse(member, 'unsupported Android library contribution', 'Use a library without ' + kind)

def locked(graph):
    root = ET.parse(scratch/'SDK/gradle/verification-metadata.xml')
    if root.findtext('{*}configuration/{*}verify-metadata') != 'true' or root.find('{*}configuration/{*}trusted-artifacts/{*}trust') is not None:
        raise ValueError('enable verification of all Android SDK dependency metadata')
    hashes = {}
    manifests = set()
    for c in root.findall('{*}components/{*}component'):
        key = (c.get('group') + ':' + c.get('name'), c.get('version'))
        for artifact in c.findall('{*}artifact'):
            name = artifact.get('name')
            digest = artifact.find('{*}sha256')
            if digest is None:
                continue
            hashes[key, name] = digest.get('value')
            if name.endswith(('.module','.pom')):
                manifests.add(key)
    for dep in graph['dependencies']:
        path = Path(dep['file'])
        data = path.read_bytes()
        digest = hashlib.sha256(data).hexdigest()
        key = (dep['module'], dep['version'])
        if key not in manifests or hashes.get((key, path.name)) != digest:
            raise ValueError('expected locked SHA-256 for metadata and binary of ' + dep['via'])
        pins.append(dict(dep, digest=digest))
        if dep['module'] == 'org.jetbrains.kotlin:kotlin-stdlib':
            runtime = os.environ.get('KOTLIN_STDLIB')
            if not runtime or Path(runtime).read_bytes() != data:
                raise ValueError(dep['via'] + ' conflicts with the app Kotlin runtime. Use compileOnly.')
        else:
            stage(path.name, data)
    product = Path(graph['product'])
    stage(product.name, product.read_bytes(), True)

for path in map(Path, sys.argv[3:]):
    stage(path.name, path.read_bytes())
if scratch and (scratch/'graph.json').is_file():
    locked(json.loads((scratch/'graph.json').read_text()))
print(json.dumps(dict(requests=requests, refusals=refusals, pins=pins, archives=archives)))
"#;

#[cfg(test)]
mod tests;
