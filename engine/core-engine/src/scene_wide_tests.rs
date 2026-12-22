//! Snap, reorder and paint-order rows read more than their own node. A revision published
//! from the pending delta rebuilds them whole; it must publish the scene a whole projection
//! does.
use super::*;

use crate::failure_tests::test_host;
use exact_engine_api::{Answered, Engine, Question, Viewport};

// A day pager as a diary has one: mandatory snap pages, inside a
// wrapper that moves without moving its pages, and a list whose rows reorder. Pages and
// rows stack (opacity, z-index), so created, removed and updated rows change paint order.
// In `pair`, "wrap" holds a positioned box with no z-index: a sibling after it is isolated
// though neither has a paint-order row of its own.
const PAGER: &str = r#"component App
  state pages = 5
  state wide = false
  state pad = 0
  state shown = 0
  state items = ["a", "b", "c", "d"]
  state label = "day"
  state pair = ["plain", "wrap"]
  action more
    pages = pages + 1
  action fewer
    pages = pages - 1
  action widen
    wide = !wide
  action shift
    pad = pad + 12
  action next
    shown = shown + 1
  action rotate
    items = items.slice(1).concat(items.slice(0, 1))
  action grow
    items = items.concat([`n${items.length}`])
  action swap
    pair = pair.slice(1).concat(pair.slice(0, 1))
  action add
    pair = pair.concat([`p${pair.length}`])
  action relabel
    label = `${label}!`
  action moved(x: number, y: number)
    shown = shown
  action settled
    shown = shown
  view
    column
      button press=more testId="more"
        text "more"
      button press=fewer testId="fewer"
        text "fewer"
      button press=widen testId="widen"
        text "widen"
      button press=shift testId="shift"
        text "shift"
      button press=next testId="next"
        text "next"
      button press=rotate testId="rotate"
        text "rotate"
      button press=grow testId="grow"
        text "grow"
      button press=relabel testId="relabel"
        text "relabel"
      button press=swap testId="swap"
        text "swap"
      button press=add testId="add"
        text "add"
      column
        for part in pair key=part
          column width=10 height=10
            if part == "wrap"
              box position="relative" width=10 height=10
      scroll id="pager" testId="pager" overflow-x="auto" overflow-y="hidden" scroll-snap-type="x mandatory" width=(wide ? 300 : 200) height=120 scroll=moved scrollend=settled
        row width=(pages * (wide ? 300 : 200) + pad) height=120
          column margin-left=pad height=120
            row height=120
              for i in range(pages) key=i
                column width=(wide ? 300 : 200) height=120 scroll-snap-align="start" opacity=(i == shown ? 1 : 0.6) testId=`page-${i}`
                  text (i == shown ? `${label} ${i} shown` : `${label} ${i}`)
      list id="todo" testId="todo" virtualized=true estimated-item-height=40 height=200
        for row in items key=row
          column height=40
            box reorderFor="todo" width=24 height=24 position="relative" z-index=(row == "a" ? 2 : 1)
            text `${label} ${row}`
"#;

fn present(engine: &mut CoreEngine, scene: &mut exact_scene::Snapshot) -> bool {
    let Some(rev) = engine.take_revision().unwrap() else {
        return false;
    };
    scene.apply(&rev).unwrap();
    assert_eq!(
        engine.acknowledge(Acknowledgement::new(
            1,
            rev.header.revision,
            rev.header.generation
        )),
        Verdict::Accepted
    );
    true
}

fn press(engine: &mut CoreEngine, test_id: &str) {
    let Answered::Node(Some(node)) = engine
        .sync(Question::Find {
            test_id: test_id.into(),
        })
        .unwrap()
    else {
        panic!("missing {test_id}")
    };
    assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted, "{test_id}");
}

fn boot(plan: &Plan, seed: Seed) -> (CoreEngine, exact_scene::Snapshot) {
    let mut engine = CoreEngine::new(
        plan,
        1,
        test_host(Viewport {
            width: 390.,
            height: 844.,
            font: 16.,
        }),
    )
    .unwrap();
    engine.open("/").unwrap();
    engine.tests.seed = seed;
    let mut scene = exact_scene::Snapshot::default();
    while present(&mut engine, &mut scene) {}
    (engine, scene)
}

#[test]
fn a_delta_publishes_the_snap_reorder_and_paint_order_rows_of_a_whole_projection() {
    let plan = contract::compile(PAGER).unwrap();
    let (mut delta, mut delta_scene) = boot(&plan, Seed::None);
    let (mut whole, mut whole_scene) = boot(&plan, Seed::FullProjection);
    assert!(delta.view.sites.snap && delta.view.sites.reorder);
    assert_eq!(delta_scene.tables(), whole_scene.tables());
    let steps = [
        "relabel", "swap", "next", "shift", "widen", "more", "rotate", "add", "next", "fewer",
        "swap", "grow", "shift", "widen", "relabel", "rotate", "fewer", "more",
    ];
    for step in steps {
        let projected = |engine: &CoreEngine| engine.table_work().unwrap().sites_projected;
        let (delta_before, whole_before) = (projected(&delta), projected(&whole));
        press(&mut delta, step);
        press(&mut whole, step);
        assert!(present(&mut delta, &mut delta_scene), "{step}");
        assert!(present(&mut whole, &mut whole_scene), "{step}");
        let (by_delta, by_whole) = (
            projected(&delta) - delta_before,
            projected(&whole) - whole_before,
        );
        assert!(
            by_delta < by_whole,
            "{step}: the delta projected {by_delta} nodes, a whole projection {by_whole}"
        );
        assert_eq!(delta_scene.tables(), whole_scene.tables(), "{step}");
        in_place_equals_rebuild(&mut delta);
        let sides = &delta_scene.tables().sides;
        assert!(
            !sides.snapports.is_empty() && !sides.snapareas.is_empty(),
            "{step}"
        );
        assert!(!sides.reorders.is_empty(), "{step}");
        assert!(!sides.stacking.is_empty(), "{step}");
    }
}

/// A revision built in place equals a cold projection of the same state.
fn in_place_equals_rebuild(engine: &mut CoreEngine) {
    let session = engine.session.as_ref().unwrap();
    let mut numbers = engine.view.numbers.clone();
    let cold = engine
        .view
        .sites
        .project::<true>(&session.style_reader(), &engine.view.entries, &mut numbers)
        .unwrap();
    assert_eq!(engine.view.last.as_ref().unwrap().tables, cold.tables);
}
