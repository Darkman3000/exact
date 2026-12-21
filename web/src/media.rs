//! Pay-for-use HTML `<video>` / `<audio>` playback and gallery/route transition support.
//! Emits zero bytes on plans with no `NodeType::Video` nodes (`P9`, `P12`).
use crate::events::Template;
use crate::{
    expr::{lower, Scope},
    plan::Plan,
    projection::props,
};
use exact_kernel_style::{NodeType, PropId};
use exact_plan::{BindingKind, NodesRow};

#[derive(Clone, Default)]
pub(crate) struct Media {
    pub(crate) enabled: bool,
}

impl Media {
    pub(crate) fn init(plan: &mut Plan, census: &mut crate::census::Census) {
        if plan
            .nodes
            .iter()
            .any(|node| node.node_type == NodeType::Video as u8)
        {
            plan.facts.media.enabled = true;
            census.media.enabled = true;
        }
    }

    pub(crate) fn enabled(&self) -> bool {
        self.enabled
    }
}

/// Emit the `,media:{...}` live row field for a `NodeType::Video` (`<video>` / `<audio>`) node
/// so `mediaSync(node, row.media)` synchronizes controlled playback props and route/gallery
/// visibility state on every mount and commit.
pub(crate) fn row_field(plan: &Plan, node: &NodesRow, scope: &Scope) -> Result<String, String> {
    if !plan.facts.media.enabled() || node.node_type != NodeType::Video as u8 {
        return Ok(String::new());
    }
    let mut entries = Vec::new();
    for b in crate::plan::bindings(plan, node) {
        if b.kind != BindingKind::Prop {
            continue;
        }
        let Some(prop) = PropId::from_wire(b.id) else {
            continue;
        };
        let key = match prop {
            PropId::Src => "src",
            PropId::Muted => "muted",
            PropId::Paused => "paused",
            PropId::Volume => "volume",
            PropId::PlaybackRate => "playbackRate",
            PropId::CurrentTime => "currentTime",
            PropId::PreservesPitch => "preservesPitch",
            PropId::PlaybackVisibilityThreshold => "playbackVisibilityThreshold",
            PropId::Disablepictureinpicture => "disablepictureinpicture",
            PropId::AllowsPictureInPicturePlayback => "allowsPictureInPicturePlayback",
            _ => continue,
        };
        let value = lower(plan, b.expr, scope)?;
        let expr = if prop == PropId::Src {
            props::Printer::Media.live_text(plan, &value, crate::projection::nodes::HTML)?
        } else {
            value
        };
        entries.push(format!("{key}:{expr}"));
    }
    Ok(format!(",media:{{{}}}", entries.join(",")))
}

/// Inline media controller runtime emitted only when `plan.facts.media.enabled()`.
pub(crate) fn runtime(plan: &Plan) -> String {
    if !plan.facts.media.enabled() {
        return String::new();
    }
    crate::events::compact_script(include_str!("media.js"))
}

/// Wire `pagehide` teardown into the transactional runtime when media is active.
pub(crate) fn wire(plan: &Plan, mut runtime: String) -> Result<String, String> {
    if !plan.facts.media.enabled() {
        return Ok(runtime);
    }
    runtime.after(
        "addEventListener('pagehide',event=>{if(event.persisted)return;hidden=true;",
        "mediaDestroyAll();",
    )?;
    Ok(runtime)
}

/// Combine optional `mediaSyncAll()` with `routeSplitCommit()` and `documentHead()` after-patch hooks.
pub(crate) fn after_patch(head_nonempty: bool, split: bool, media: bool) -> &'static str {
    match (split, head_nonempty, media) {
        (true, false, false) => "if(parent===r)routeSplitCommit();",
        (true, true, false) => "if(parent===r){routeSplitCommit();documentHead();}",
        (true, false, true) => "if(parent===r){routeSplitCommit();mediaSyncAll();}",
        (true, true, true) => "if(parent===r){routeSplitCommit();mediaSyncAll();documentHead();}",
        (false, false, true) => "if(parent===r)mediaSyncAll();",
        (false, true, true) => "if(parent===r){mediaSyncAll();documentHead();}",
        (false, _, false) => "",
    }
}

fn push_surface_hooks(plan: &Plan, site: &mut String) {
    site.push_if(
        plan.facts.worlds.navigation(),
        "if(row.allocation!=null)routeAllocation(node,row.allocation);",
    );
    site.push_if(
        plan.facts.worlds.has_live_scale(),
        "if(row.worldScale!==undefined)gameScale(node,row.worldScale);",
    );
    site.push_if(
        plan.facts.worlds.has_canvas(),
        "if(row.world)worldMount(node,row.world);",
    );
    site.push_if(
        plan.facts.media.enabled(),
        "if(row.media)mediaSync(node,row.media);",
    );
}

/// Append adoption hooks for worlds, media, and app-owned native views.
pub(crate) fn push_adopt_hooks(plan: &Plan, adopt_site: &mut String) {
    push_surface_hooks(plan, adopt_site);
    adopt_site.push_if(
        plan.facts.modules.has_views(),
        "if(row.nativeView)$modMountView(node,row.nativeView);",
    );
}

/// Append per-row mount/update hooks for worlds, media, and app-owned native views.
pub(crate) fn push_row_hooks(plan: &Plan, row_hooks: &mut crate::control_emission::RowHooks) {
    push_surface_hooks(plan, &mut row_hooks.record);
    row_hooks.native_views = plan.facts.modules.has_views();
}

/// Collect surface retirement calls (`worldUnmount`, `mediaUnmount`, `$modUnmountView`) for removed rows.
pub(crate) fn retire_surface_hooks(plan: &Plan) -> String {
    let mut out = String::new();
    out.push_if(
        plan.facts.worlds.navigation(),
        "routeAllocationRemove(node);",
    );
    out.push_if(plan.facts.worlds.has_canvas(), "worldUnmount(node);");
    out.push_if(plan.facts.media.enabled(), "mediaUnmount(node);");
    out.push_if(plan.facts.modules.has_views(), "$modUnmountView(node);");
    out
}

#[cfg(test)]
#[path = "media_tests.rs"]
mod tests;
