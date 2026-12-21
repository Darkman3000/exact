//! Native staging and Contract admission resolve the same app-relative paths.
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

pub fn is_reserved_top_level(rel: &Path) -> bool {
    let Some(first) = rel.components().next() else {
        return true;
    };
    let display = first.as_os_str().to_string_lossy();
    matches!(
        &*display,
        "app.contract.d.ts" | "tsconfig.json" | "meta.json" | ".git"
    ) || display.starts_with("__exact_")
        || display.starts_with("app.bundle.")
}

/// Keep the same mapping for staging and diagnostics even if app.json changes mid-build.
#[derive(Debug, Default)]
pub struct SourceMounts(BTreeMap<String, PathBuf>);

impl SourceMounts {
    pub fn new<'a>(
        app: &Path,
        entries: impl Iterator<Item = (&'a str, Option<&'a str>)>,
        workspace: Option<&Path>,
        probes: Option<&mut BTreeSet<PathBuf>>,
    ) -> Result<Self, String> {
        let mut mounts = BTreeMap::new();
        for (alias, target) in entries {
            let name = Path::new(alias);
            if name.file_name() != Some(name.as_os_str())
                || is_reserved_top_level(name)
                || alias == "node_modules"
            {
                return Err(format!(
                    "replace {alias:?} in app.json typescript.sources with a single unreserved directory name"
                ));
            }
            let invalid = || format!("app.json typescript.sources.{alias} must name a directory");
            let rel = target.filter(|s| !s.is_empty()).ok_or_else(invalid)?;
            let joined = app.join(rel);
            let check = |path: &Path| {
                if workspace.is_some_and(|root| !path.starts_with(root)) {
                    return Err(format!(
                        "keep typescript.sources.{alias} inside the workspace"
                    ));
                }
                Ok(())
            };
            if workspace.is_some() {
                check(&normalize_lexically(&joined))?;
            }
            let root = match joined.canonicalize() {
                Ok(path) if path.is_dir() => path,
                // Watch the declared target even before the directory exists.
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => normalize_lexically(&joined),
                _ => {
                    if let Some(paths) = probes {
                        paths.insert(normalize_lexically(&joined));
                    }
                    return Err(invalid());
                }
            };
            check(&root)?;
            mounts.insert(alias.to_owned(), root);
        }
        Ok(Self(mounts))
    }

    pub fn resolve(&self, rel: &Path) -> Option<(PathBuf, &Path)> {
        let mut path = PathBuf::new();
        let root = self.resolve_into(rel, &mut path)?;
        Some((path, root))
    }

    pub fn resolve_into(&self, rel: &Path, out: &mut PathBuf) -> Option<&Path> {
        if self.0.is_empty() {
            return None;
        }
        let mut parts = rel.components();
        let root = self.0.get(parts.next()?.as_os_str().to_str()?)?;
        out.push(root);
        out.push(parts.as_path());
        Some(root)
    }
}

fn normalize_lexically(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}
