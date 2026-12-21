//! A child's timers run once per use on the root's clock.

use super::super::*;

fn texts(r: &Runner<StubData>) -> [String; 2] {
    ["a", "b"].map(|id| {
        let view = find_by_test_id(r, id).unwrap();
        let node = r.kernel().node(view).unwrap();
        node.props.str(PropId::Text).unwrap().to_owned()
    })
}

/// Opposite gates switch the two clocks without sharing a deadline.
#[test]
fn shared_def_timers_fire_per_instance_as_inline_does() {
    let src = r#"component App:
  state on = true
  action flip:
    on = !on
  task switchLate mount:
    after(1000, flip, wait=idle)
  view:
    column:
      button "flip" press=flip testId="flip"
      Blink(label="a", on=on)
      Blink(label="b", on=!on)
component Blink(label: string, on: bool):
  state n = 0
  state done = false
  action tick:
    n = n + 1
  action land:
    done = true
  task beat when on:
    every(100, tick)
  task once when on:
    after(250, land)
  view:
    text `${label} ${n} ${done}` testId=label
"#;
    let seen = schedule(
        src,
        [
            (150., None),
            (260., Some("flip")),
            (420., None),
            (700., Some("flip")),
            (1000., None),
        ],
    );
    assert_eq!(seen[0], ["a 1 false", "b 0 false"]);
    assert_eq!(seen[1][0], "a 2 true");
    // At 1000 ms the fifth tick must beat the idle switch that disables it.
    assert_eq!(seen[4][0], "a 5 true");
}

/// Two instances of one shared def keep their own clocks: one started by a press fires
/// on its own beat while the other's `after` has already landed, as inline.
#[test]
fn shared_def_timers_keep_each_instance_on_its_own_clock() {
    let src = r#"component App:
  view:
    column:
      Blink(label="a")
      Blink(label="b")
component Blink(label: string):
  state n = 0
  state running = false
  state done = false
  action start:
    running = true
  action tick:
    n = n + 1
  action land:
    done = true
  task beat when running:
    every(100, tick)
  task once when running:
    after(250, land)
  view:
    button appearance="none" press=start testId=`${label}-go`:
      text `${label} ${n} ${done}` testId=label
"#;
    let steps = [(30., Some("a-go")), (160., Some("b-go")), (450., None)];
    let seen = schedule(src, steps);
    assert_eq!(seen[2], ["a 4 true", "b 2 true"]);
}

fn schedule<const N: usize>(src: &str, steps: [(f64, Option<&str>); N]) -> [[String; 2]; N] {
    let mut runs = shared_and_inline(src);
    steps.map(|(at, press)| {
        let [shared, inline] = runs.each_mut().map(|r| {
            r.advance(at).unwrap();
            if let Some(id) = press {
                let button = find_by_test_id(r, id).unwrap();
                r.dispatch(button, Event::Press).unwrap();
            }
            texts(r)
        });
        assert_eq!(shared, inline, "shared and inline differ at {at} ms");
        shared
    })
}

/// Shared and inline runs of `src`, booted at 0 ms.
fn shared_and_inline(src: &str) -> [Runner<StubData>; 2] {
    let shared = contract::compile_at_tier(src, contract::ComponentTier::Frames).unwrap();
    assert_eq!(shared.component_defs.len(), 1);
    assert_eq!(shared.component_def_timers.len(), 1);
    let inline = contract::compile_inline(src).unwrap();
    [shared.redecode().unwrap(), inline].map(|plan| boot(plan).unwrap())
}

/// A late live wake runs each instance's `every` once and skips the beats it missed, as
/// the root's timers do. A separate per-instance schedule ran every missed beat.
#[test]
fn a_late_live_wake_fires_each_shared_instance_once_as_inline_does() {
    use exact_engine_api::{Deadlines, Engine};
    let src = r#"component App:
  view:
    column:
      Beat(label="a")
      Beat(label="b")
component Beat(label: string):
  state n = 0
  action tick:
    n = n + 1
  task beat mount:
    every(100, tick)
  view:
    text `${label} ${n}` testId=label
"#;
    let mut seen = Vec::new();
    for mut r in shared_and_inline(src) {
        let now = std::rc::Rc::new(std::cell::Cell::new(0.));
        let clock = now.clone();
        r.engine.live_clock(Box::new(move || clock.get()));
        now.set(450.);
        let arm = r.engine.armed_deadline().expect("an armed wake");
        r.engine.post_deadline(arm, 450.);
        r.engine.run();
        r.advance(450.).unwrap();
        seen.push((texts(&r), r.timer_due_ms()));
    }
    assert_eq!(
        seen[0], seen[1],
        "shared and inline differ after the wake at 450 ms"
    );
    assert_eq!(seen[1].0, ["a 1", "b 1"]);
    assert_eq!(seen[1].1, Some(500.));
}

/// Changing an instance's key re-arms its `after` with the delay the turn reads, and a
/// delay the timer refuses refuses the turn and keeps the deadline, as inline.
#[test]
fn a_shared_instance_rekey_reads_its_delay_inside_the_turn_as_inline_does() {
    let src = r#"component App:
  view:
    column:
      Bell(label="a")
      Bell(label="b")
component Bell(label: string):
  state key = 0
  state ms = 100
  state rings = 0
  action ring:
    rings = rings + 1
  action later:
    key = 1
    ms = 250
  action never:
    key = 2
    ms = 0
  task t key=key:
    after(ms, ring)
  view:
    column:
      button "later" press=later testId=`${label}-later`
      button "never" press=never testId=`${label}-never`
      text `${label} ${key} ${rings}` testId=label
"#;
    let mut seen = Vec::new();
    for mut r in shared_and_inline(src) {
        let mut trace = Vec::new();
        for (at, press) in [(30., "a-later"), (60., "a-never")] {
            r.advance(at).unwrap();
            let button = find_by_test_id(&r, press).unwrap();
            let verdict = r.dispatch(button, Event::Press).is_ok();
            trace.push((verdict, r.timer_due_ms(), texts(&r)));
        }
        r.advance(300.).unwrap();
        trace.push((true, r.timer_due_ms(), texts(&r)));
        seen.push(trace);
    }
    assert_eq!(seen[0], seen[1], "shared and inline differ");
    assert_eq!(seen[1][0].1, Some(100.), "b's first deadline comes first");
    assert!(!seen[1][1].0, "a zero delay refuses the turn");
    assert_eq!(seen[1][2].2[0], "a 1 1", "a rang at 280 ms");
}

#[test]
fn a_definition_cannot_split_its_timers_between_two_ranges() {
    let mut plan = contract::compile(
        r#"component App:
  view:
    column:
      Child()
      Child()
component Child:
  state n = 0
  action tick:
    n = n + 1
  task first mount:
    after(100, tick)
  task second mount:
    after(200, tick)
  view:
    text n.toString()
"#,
    )
    .unwrap();
    let rows = &mut plan.component_def_timers;
    assert_eq!(rows[0].timers.len, 2);
    rows[0].timers.len = 1;
    let mut second = rows[0].clone();
    second.timers.start += 1;
    rows.push(second);
    assert!(plan.validate().is_err());
}

#[test]
fn simultaneous_tasks_reach_the_caller_in_use_order() {
    let src = r#"component App:
  state log = ""
  action add(id: string):
    log = log + id
  view:
    column:
      Tick(id="a", active=log == "")
      Tick(id="b", active=log == "")
      Alarm(id="a", callback=add)
      Alarm(id="b", callback=add)
component Tick(id: string, active: bool):
  state n = 0
  action tick:
    n = n + 1
  task beat when active:
    every(100, tick)
  view:
    text n.toString() testId=id
component Alarm(id: string, callback: action(string)):
  action ring:
    callback(id)
  task first mount:
    after(100, ring)
  task second mount:
    after(100, ring)
  view:
    text id
"#;
    let direct = src.replace("100, ring", "100, callback");
    let error = contract::compile(&direct).unwrap_err();
    assert_eq!(error.id, "analyze-unknown-action");
    assert!(error.message.contains("call `callback` from"), "{error}");

    let typo = src.replace("100, ring", "100, rin");
    let error =
        contract::compile(&typo.replace("action ring:", "action ring(n: number):")).unwrap_err();
    assert_eq!(error.id, "analyze-unknown-action");
    assert!(!error.message.contains("did you mean"), "{error}");

    let local = src.replace(
        "  action ring:",
        "  state n = 0\n  action ring:\n    n = n + 1",
    );
    for input in [src, &local] {
        let mut runner = boot(contract::compile(input).unwrap()).unwrap();
        runner.advance(100.).unwrap();
        assert_eq!(runner.slot("log"), Some(&Value::str("aabb")));
        // Both ticks precede the alarm that closes their gate.
        assert_eq!(texts(&runner), ["1", "1"]);
    }
}
