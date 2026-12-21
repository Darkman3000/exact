//! private source positions shared by the native and web build tools.

use crate::{bundle_error, BuildError};
use std::fs;
use std::path::Path;

const B64: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub(crate) fn push_delta(output: &mut String, delta: i64) {
    let mut value = (delta.unsigned_abs() << 1) | u64::from(delta < 0);
    while value >= 32 {
        output.push(B64[(value as usize & 31) | 32] as char);
        value >>= 5;
    }
    output.push(B64[value as usize] as char);
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct SourceMap {
    pub version: u8,
    pub sources: Vec<String>,
    #[serde(default)]
    pub names: Vec<String>,
    pub mappings: String,
}

#[derive(Default)]
pub struct MapWriter {
    mappings: String,
    // generated column, source index (always zero), original line and original column.
    position: [i64; 4],
    previous: [i64; 4],
}

impl MapWriter {
    fn segment(&mut self, mapped: bool) {
        if !self.mappings.is_empty() && !self.mappings.ends_with(';') {
            self.mappings.push(',');
        }
        for i in 0..if mapped { 4 } else { 1 } {
            push_delta(&mut self.mappings, self.position[i] - self.previous[i]);
            self.previous[i] = self.position[i];
        }
    }

    fn advance(&mut self, text: &str, original: bool, generated: bool) {
        let mut chars = text.chars().peekable();
        while let Some(ch) = chars.next() {
            if matches!(ch, '\n' | '\r' | '\u{2028}' | '\u{2029}') {
                if ch == '\r' {
                    chars.next_if_eq(&'\n');
                }
                if original {
                    self.position[2] += 1;
                    self.position[3] = 0;
                }
                if generated {
                    self.mappings.push(';');
                    self.position[0] = 0;
                    self.previous[0] = 0;
                }
            } else {
                if original && generated {
                    self.segment(true);
                }
                let width = ch.len_utf16() as i64;
                if original {
                    self.position[3] += width;
                }
                if generated {
                    self.position[0] += width;
                }
            }
        }
    }

    pub fn copy(&mut self, text: &str) {
        self.advance(text, true, true);
    }

    pub fn remove(&mut self, text: &str) {
        self.advance(text, true, false);
    }

    pub fn insert(&mut self, text: &str) {
        if !text.is_empty() {
            self.segment(false);
            self.advance(text, false, true);
        }
    }

    pub fn finish(self, name: &str) -> SourceMap {
        SourceMap {
            version: 3,
            sources: vec![name.into()],
            names: vec![],
            mappings: self.mappings,
        }
    }
}

// esbuild composes only our own maps. an authored directive might point
// outside the staged graph, or claim a different original file.
pub(crate) fn stage(path: &Path, js: &str, map: &SourceMap) -> Result<(), BuildError> {
    let js = crate::snapshot::strip_map_directives(js)?;
    let target = path.with_extension("mjs.map");
    let name = target
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| bundle_error("missing module name"))?;
    // esbuild treats sources as urls. carry only the staged module name
    // through composition, then restore the exact path from the input graph.
    let staged = serde_json::json!({
        "version": 3, "sources": [name], "names": map.names, "mappings": map.mappings
    });
    fs::write(&target, staged.to_string())?;
    fs::write(path, format!("{js}\n//# sourceMappingURL={name}\n"))?;
    Ok(())
}

pub(crate) fn compose(
    path: &Path,
    maps: &mut Vec<SourceMap>,
    account: bool,
) -> Result<(), BuildError> {
    let mut map: SourceMap =
        serde_json::from_slice(&fs::read(path)?).map_err(|e| bundle_error(e.to_string()))?;
    for source in &mut map.sources {
        let input = if account {
            let file = source
                .strip_prefix("../")
                .ok_or_else(|| bundle_error("invalid login module path"))?;
            if file == "__exact_login.mjs" {
                *source = file.to_owned();
                continue;
            }
            file
        } else if let Some(binding) = source.strip_prefix("../node_modules/local/") {
            *source = format!("node_modules/local/{binding}");
            continue;
        } else {
            source.as_str()
        };
        *source = input
            .strip_prefix('m')
            .and_then(|name| name.strip_suffix(".mjs.map"))
            .and_then(|index| index.parse::<usize>().ok())
            .and_then(|i| maps.get(i))
            .and_then(|map| map.sources.first())
            .ok_or_else(|| bundle_error("unknown browser source map input"))?
            .clone();
    }
    if !account {
        // the local-module factory adds one line before the bundle.
        map.mappings.insert(0, ';');
    }
    *maps = vec![map];
    Ok(())
}
