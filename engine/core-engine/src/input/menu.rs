//! A native menu can outlive its owner while AppKit tracks a submenu. Validate
//! the displayed route against the input scene at dispatch, after queued edits.
use exact_scene::{flag, ContextMenu, Dialog, Invocation, Role, Snapshot, Target};

fn mount(scene: &Snapshot, wire: &str) -> Option<u32> {
    let (id, generation) = wire.split_once('.')?;
    let id = id.parse().ok()?;
    let node = &scene.item(id)?.node;
    (node.generation == generation.parse::<u32>().ok()?
        && node.flags & flag::DISABLED == 0
        && !scene.inert(id))
    .then_some(id)
}

fn panel(scene: &Snapshot, wire: &str) -> Option<u32> {
    let id = mount(scene, wire)?;
    (scene.role(id) == Some(Role::Menu) && scene.row::<Dialog>(id)?.0.kind == 3).then_some(id)
}

fn parent_panel(scene: &Snapshot, row: u32) -> Option<u32> {
    let rect = &scene.item(row)?.node;
    if rect.width <= 0. || rect.height <= 0. {
        return None;
    }
    core::iter::successors(scene.parent(row), |&p| scene.parent(p))
        .find(|&p| scene.row::<Dialog>(p).is_some())
}

fn opens(scene: &Snapshot, owner: u32, menu: u32) -> Option<()> {
    let (inv, _) = scene.row::<Invocation>(owner)?;
    (inv.target == menu && matches!(inv.command, 4 | 6)).then_some(())
}

// <source>/<owner>/<panel>[/<branch>/<panel>...]/<leaf> <displayed label>
// Each hop carries both scene number and generation, including sibling panels.
pub(super) fn validate(scene: &Snapshot, leaf: Target, route: &str) -> Option<()> {
    let (hops, title) = route.split_once(' ')?;
    let (hops, offered) = hops.rsplit_once('/')?;
    if mount(scene, offered)? != leaf.node {
        return None;
    }
    let mut hops = hops.split('/');
    let source = hops.next()?;
    let owner = hops.next()?;
    let mut menu = panel(scene, hops.next()?)?;
    if (source, owner) != ("command", "-") {
        let id = mount(scene, owner)?;
        match source {
            "command" => {}
            "context" if scene.row::<ContextMenu>(id)?.0.target == menu => {}
            "invocation" => opens(scene, id, menu)?,
            _ => return None,
        }
    }
    while let Some(wire) = hops.next() {
        let branch = mount(scene, wire)?;
        if parent_panel(scene, branch) != Some(menu) {
            return None;
        }
        menu = panel(scene, hops.next()?)?;
        opens(scene, branch, menu)?;
    }
    if parent_panel(scene, leaf.node) != Some(menu)
        || !scene.accepts_target(&Target {
            revision: scene.header.revision,
            ..leaf
        })
    {
        return None;
    }
    match scene.role(leaf.node)? {
        Role::Menuitem | Role::Menuitemcheckbox | Role::Menuitemradio => {}
        Role::Button if scene.row::<exact_scene::DialogPart>(leaf.node)?.0.part == 4 => {}
        _ => return None,
    }
    if scene.row::<Invocation>(leaf.node).is_some_and(|(inv, _)| {
        inv.target != menu
            && matches!(inv.command, 4 | 6)
            && scene.role(inv.target) == Some(Role::Menu)
    }) {
        return None;
    }
    let name = scene.name(leaf.node);
    let label = name
        .as_deref()
        .filter(|s| !s.is_empty())
        .or_else(|| {
            scene
                .row::<exact_scene::Text>(leaf.node)
                .map(|r| r.1.as_str())
        })
        .filter(|s| !s.is_empty())
        .unwrap_or("Action");
    (label == title).then_some(())
}

/// A prior queued edit can disable the invoker without replacing the menu row.
#[test]
fn an_offered_command_requires_a_live_owner_at_dispatch() {
    use crate::failure_tests::{Host, Op};
    use exact_engine_api::{Engine, Event, Verdict};
    let plan = contract::compile(
        r#"
component App:
  state locked = false
  state count = 0
  action lock:
    locked = !locked
  action increment:
    count = count + 1
  view:
    column:
      button press=lock testId="lock":
        text "Lock"
      button popovertarget="commands" disabled=locked testId="owner":
        text "Commands"
      column popover="auto" id="commands" role="menu" testId="panel":
        button press=increment testId="row":
          text "Increment"
      text count
"#,
    )
    .unwrap();
    let mut h = Host::new(&plan);
    h.apply(&Op::Open("/"));
    h.apply(&Op::Present);
    let [owner, panel, row] = ["owner", "panel", "row"].map(|id| h.node(id));
    let mount = |id| format!("{id}.{}", h.scene.item(id).unwrap().node.generation);
    let value = format!(
        "menu:invocation/{}/{}/{} Increment",
        mount(owner),
        mount(panel),
        mount(row)
    );
    let target = Target::new(
        h.scene.header.revision,
        row,
        h.scene.item(row).unwrap().node.generation,
    );
    let choose = |h: &mut Host| {
        assert_eq!(
            h.engine.post(Event::Native {
                target,
                kind: exact_scene::NativeEvent::Activate,
                request: 0,
                value: value.clone()
            }),
            Verdict::Queued
        );
        h.engine.run()
    };
    assert_eq!(choose(&mut h), Verdict::Accepted);
    h.apply(&Op::Press("lock"));
    assert_eq!(choose(&mut h), Verdict::Dropped);
}
