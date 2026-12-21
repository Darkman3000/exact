//! Compile an app's Apple cue bindings and stage just the referenced bundle resources.

mod ahap;
use crate::{
    classify::NativeReason, fs_confined, gesture::has_cue_source, host_manifest::HostTemplate,
    plist::PlistOptions, StampError,
};
use exact_plan::Plan;
use serde_json::Value;
use std::{collections::BTreeMap, fs, path::Path};

#[derive(Debug, Default)]
pub struct Patterns {
    pub cues: BTreeMap<String, String>,
    files: BTreeMap<String, Vec<u8>>,
    pub audio: bool,
}

impl Patterns {
    pub(crate) fn only_haptics(apple: &Value) -> bool {
        apple
            .as_object()
            .is_some_and(|fields| fields.len() == 1 && fields.contains_key("haptics"))
    }

    pub(crate) fn classify(
        app: &Path,
        manifest: &Value,
        plan: &Plan,
        template: &HostTemplate,
        reasons: &mut Vec<NativeReason>,
    ) -> Self {
        let Some(bindings) = manifest.pointer("/apple/haptics") else {
            return Self::default();
        };
        let result = if template.haptic_patterns {
            Self::stock(app, manifest, plan)
        } else {
            Err(format!("host `{}` lacks a reader for apple.haptics {bindings}; use a newer development host", template.id))
        };
        result.unwrap_or_else(|detail| {
            reasons.push(NativeReason {
                kind: "haptic_patterns_unsupported".into(),
                detail,
                path: Some("app.json".into()),
                key: Some("/apple/haptics".into()),
            });
            Self::default()
        })
    }

    pub fn stamp(self, bundle: &Path, opts: &mut PlistOptions) -> Result<(), StampError> {
        if !self.cues.is_empty() {
            self.stage(bundle)
                .map_err(|e| StampError::new("stamp.haptics", e))?;
            opts.haptic_patterns = self.cues;
            opts.haptic_audio = self.audio;
        }
        Ok(())
    }

    fn stock(app: &Path, manifest: &Value, plan: &Plan) -> Result<Self, String> {
        use exact_toolchain_api::macho::{executable_bit, ios_resource};
        let patterns = Self::read(app, manifest)?;
        reject_if!(!patterns.cues.is_empty() && !has_cue_source(plan) =>
            "apple.haptics needs a haptic action, press cue or gesture");
        for (name, bytes) in &patterns.files {
            let file = fs_confined::manifest_entry(app, name).map_err(|e| e.to_string())?;
            let meta = fs::symlink_metadata(file).map_err(|e| e.to_string())?;
            reject_if!(Path::new(name).iter().any(fs_confined::reserved_ios_entry)
                || !ios_resource(bytes, executable_bit(&meta)) =>
                "apple.haptics: use a non-executable bundle resource for {name:?}");
        }
        Ok(patterns)
    }

    pub fn read(app: &Path, manifest: &Value) -> Result<Self, String> {
        let mut patterns = Self::default();
        let Some(bindings) = manifest.pointer("/apple/haptics") else {
            return Ok(patterns);
        };
        for (kind, path) in bindings
            .as_object()
            .ok_or("apple.haptics must map cues to AHAP paths")?
        {
            reject_if!(!exact_plan::HAPTIC_KINDS.contains(&kind.as_str()) =>
                "apple.haptics.{kind}: choose a cue from {}",
                exact_plan::HAPTIC_KINDS.join(", "));
            let file = path
                .as_str()
                .filter(|p| p.ends_with(".ahap"))
                .ok_or_else(|| format!("apple.haptics.{kind}: use a .ahap file under haptics/"))?;
            let cue = if kind == "impact" {
                "impact-medium"
            } else {
                kind
            };
            reject_if!(patterns.cues.insert(cue.into(), file.into()).is_some() =>
                "apple.haptics: impact and impact-medium name the same cue; bind it once");
            let bytes = resource(app, file).map_err(|e| format!("apple.haptics.{kind}: {e}"))?;
            let validated = ahap::validate(&bytes)
                .map_err(|e| format!("apple.haptics.{kind} ({file}): {e}"))?;
            patterns.audio |= validated.audio;
            for audio in validated.waveforms {
                let data = resource(app, &audio)
                    .map_err(|e| format!("apple.haptics.{kind} ({file}) EventWaveformPath: {e}"))?;
                patterns.files.insert(audio, data);
            }
            patterns.files.insert(file.into(), bytes);
        }
        Ok(patterns)
    }

    pub fn stage(&self, bundle: &Path) -> Result<(), String> {
        let dir = bundle.join("haptics");
        if dir.exists() {
            fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
        }
        for (name, bytes) in &self.files {
            fs_confined::write_file_mode(&bundle.join(name), bytes, false)
                .map_err(|e| format!("cannot stage {name}: {e}"))?;
        }
        Ok(())
    }
}

// Both paths are bundle-relative. A symlink at any depth could import undeclared files.
fn resource(app: &Path, name: &str) -> Result<Vec<u8>, String> {
    reject_if!(!name.starts_with("haptics/")
        || name.ends_with('/')
        || name.ends_with("/.")
        || name.contains(['\\', ':'])
        || name.chars().any(char::is_control) =>
        format!("use a relative path under haptics/ for {name:?}"));
    fs_confined::join_confined(app, Path::new(name))
        .and_then(|file| fs_confined::read_no_follow(&file))
        .map_err(|e| format!("check {name:?} under haptics/: {e}"))
}
