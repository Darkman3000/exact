//! Exhaust the ordering of two edits during one gesture (LLP 1172.002.001 D3).
use super::*;
use std::fmt::Write;

#[derive(Debug, Clone, Copy)]
enum Edit {
    Prepend,
    Estimated,
    Measure(f64),
    Grow,
    Shrink,
    Mixed,
    Reorder,
    Remove,
}

use Edit::*;

#[derive(Clone, Copy, Default)]
struct Change {
    total: f64,
    prefix: Option<f64>,
    revoked: bool,
}

impl Change {
    fn apply(&mut self, edit: Edit) {
        match edit {
            Prepend | Estimated | Mixed => {
                self.total += if matches!(edit, Mixed) { 100. } else { 80. };
                if !self.revoked {
                    *self.prefix.get_or_insert(0.) += 80.;
                }
            }
            Measure(height) => {
                self.total += height - self.prefix.replace(height).unwrap();
            }
            Grow => self.total += 20.,
            Shrink => self.total -= 80.,
            Reorder | Remove => {
                self.total += if matches!(edit, Remove) { -40. } else { 20. };
                self.revoked = true;
                self.prefix = None;
            }
        }
    }
}

// One scene in flight. A delivery releases the next publication. Scroll and
// placement travel separately. Each stream preserves its own message order.
fn orders(events: &str, before: &[(&str, char)], path: &mut String, visit: &mut impl FnMut(&str)) {
    if path.len() == events.len() {
        visit(path);
        return;
    }
    for e in events.chars() {
        if path.contains(e)
            || before.iter().any(|(deps, event)| {
                *event == e
                    && deps
                        .chars()
                        .any(|d| events.contains(d) && !path.contains(d))
            })
        {
            continue;
        }
        path.push(e);
        orders(events, before, path, visit);
        path.pop();
    }
}

fn schedules(two: bool) -> Vec<String> {
    // P,D and Q,E publish and deliver. M moves the finger, G reports
    // geometry, R rests, N ends the epoch, S reports position. A,B
    // deliver placement answers in order (no message for a deferred row).
    // Both edits are in this run. They can be published after R while
    // both messages that could tell Core of rest are still in flight.
    let mut all = Vec::new();
    for geometry in [false, true] {
        let mut events = String::from(if two { "PDQEMRNSAB" } else { "PDMRNSA" });
        if geometry {
            events.push('G');
        }
        orders(
            &events,
            &[
                ("P", 'D'),
                ("D", 'Q'),
                ("Q", 'E'),
                ("D", 'G'),
                ("MG", 'R'),
                ("RPQ", 'N'),
                ("RPQ", 'S'),
                ("ND", 'A'),
                ("AE", 'B'),
            ],
            &mut String::new(),
            &mut |path| {
                // If two revisions were displayed at rest, only the latter answers.
                if path.find('E') < path.find('R') && two && !path.contains("AB") {
                    return;
                }
                all.push(path.to_owned());
            },
        );
    }
    all
}

#[derive(Debug)]
struct Case<'a> {
    edits: &'a [Edit],
    start: f64,
    rest: f64,
    order: &'a str,
    live_report: bool,
    corrected_report: bool,
}

impl Case<'_> {
    fn run(&self, replay: &mut String) -> (f64, f64) {
        let pinned = self.start == 7800.;
        let mut t = Trace::new(policy(Start::Start, pinned), Mutant::None);
        t.geometry.viewport = 200.;
        t.host = Uikit::new(200., [0.; 2], Mutant::None);
        t.host.y = self.start;
        t.host.content = 8000.;
        t.edit(200, 8000., true, 0.);
        t.user(t.host.report(Origin::User));
        t.host.begin_drag();
        t.notice();
        let mut change = Change::default();
        let mut shown = Change::default();
        let mut flight = None;
        let mut row = None;
        let mut answers = [None; 2];
        let mut latest = 0;
        let mut position = None;
        let mut consumed = 0.;
        let mut held_end = None;
        for event in self.order.chars() {
            match event {
                'P' | 'Q' => {
                    let prior = change.total;
                    change.apply(self.edits[usize::from(event == 'Q')]);
                    t.geometry.extent = 8000. + change.total;
                    t.core.turn(Turn {
                        geometry: t.geometry,
                        displacement: change.total - prior,
                        uniform: change.prefix,
                        reveal: false,
                    });
                    flight = t.core.pending();
                }
                'M' => {
                    t.host.y = self.rest;
                    let report = t.host.report(Origin::User);
                    if self.live_report {
                        t.user(report);
                    }
                    replay.push_str(" M");
                }
                'G' => {
                    let mut g = t.host.report(Origin::Layout);
                    g.live = false;
                    if let Some(end) = t.user(g) {
                        held_end = Some(t.host.y);
                        row = Some(end);
                        deliver(&mut t, row, replay);
                    }
                }
                'D' | 'E' => {
                    latest = usize::from(event == 'E');
                    shown = change;
                    t.host.content = t.geometry.extent;
                    held_end = None;
                    row = flight.take();
                    answers[latest] = deliver(&mut t, row, replay);
                }
                'R' => {
                    assert_eq!(t.host.writes, 0);
                    assert_eq!(t.host.y, self.rest);
                    replay.push_str(" R");
                    let raw = t.host.rest();
                    answers[latest] = if held_end.is_some_and(|offset| offset != t.host.y) {
                        Some(Ack {
                            sequence: row.unwrap().sequence,
                            epoch: 1,
                            run: 0,
                            applied: 0.,
                            offset: t.host.y,
                            cancelled: true,
                        })
                    } else {
                        t.host.layout(LIST, row)
                    };
                    position = Some(if self.corrected_report {
                        t.host.report(Origin::User)
                    } else {
                        raw
                    });
                }
                'S' => {
                    t.user(position.unwrap());
                }
                'N' => {
                    t.core.acknowledge(Ack {
                        sequence: 0,
                        epoch: 1,
                        run: 0,
                        applied: 0.,
                        offset: self.rest,
                        cancelled: false,
                    });
                }
                'A' | 'B' => {
                    if let Some(ack) = answers[usize::from(event == 'B')].take() {
                        t.core.acknowledge(ack);
                    }
                }
                _ => unreachable!(),
            }
            if !t.host.live {
                // Revocation can cancel only work still outstanding.
                if let Some(prefix) = shown.prefix {
                    consumed = prefix;
                }
            }
        }
        // Deliver any replacement (trimmed Delta or absolute End) from Core.
        if let Some(last) = t.core.pending() {
            if let Some(ack) = deliver(&mut t, Some(last), replay) {
                t.core.acknowledge(ack);
            }
        }
        assert!(t.core.pending().is_none(), "{self:?}");
        let own = self.rest - self.start;
        let shift = if own.abs() <= 200. {
            change.total
        } else {
            consumed
        };
        (t.host.y, self.start + own + shift)
    }
}

fn deliver(t: &mut Trace, row: Option<Request>, replay: &mut String) -> Option<Ack> {
    if let Some(r) = row {
        let (kind, run, total, prefix) = match r.payload {
            Payload::End => (0, 0, 0., 0.),
            Payload::Delta {
                run,
                total,
                uniform,
            } => (
                1 + u32::from(uniform.is_some()) + u32::from(r.gesture) * 2,
                run,
                total,
                uniform.unwrap_or(0.),
            ),
        };
        write!(
            replay,
            " {},{},{kind},{run},{total},{prefix},{}",
            r.sequence, r.input_epoch, t.host.content
        )
        .unwrap();
    } else {
        replay.push_str(" -");
    }
    t.host.layout(LIST, row)
}

#[test]
fn gesture_publication_orders() {
    let mut examples = std::collections::BTreeMap::new();
    let (mut count, mut failed) = (0, 0);
    let one = schedules(false);
    let two = schedules(true);
    let edits = [Prepend, Grow, Shrink, Mixed, Reorder, Remove];
    let mut scripts = std::collections::BTreeSet::new();
    let mut replay = String::new();
    let output = std::env::var_os("EXACT_PLACEMENT_REPLAYS");
    for first in edits.into_iter().chain([Estimated]) {
        let cases = if matches!(first, Estimated) {
            vec![
                vec![first, Measure(0.)],
                vec![first, Measure(40.)],
                vec![first, Measure(120.)],
            ]
        } else {
            std::iter::once(vec![first])
                .chain(edits.map(|e| vec![first, e]))
                .collect()
        };
        for edits in cases {
            for (start, stops) in [
                (
                    900.,
                    &[0., 40., 400., 650., 700., 750., 900., 1050., 1100., 1150.][..],
                ),
                (7800., &[0., 40., 7300., 7550., 7600., 7650., 7800.][..]),
            ] {
                for &rest in stops {
                    for order in if edits.len() == 1 { &one } else { &two } {
                        for live_report in [false, true] {
                            for corrected_report in [false, true] {
                                let case = Case {
                                    edits: &edits,
                                    start,
                                    rest,
                                    order,
                                    live_report,
                                    corrected_report,
                                };
                                replay.clear();
                                let (actual, expected) = case.run(&mut replay);
                                count += 1;
                                if output.is_some() {
                                    scripts.insert(format!("{start} {rest} {expected}{replay}\n"));
                                }
                                if actual != expected {
                                    failed += 1;
                                    let outcome = format!(
                                        "{edits:?} {start}->{rest} {actual} expected {expected}"
                                    );
                                    examples
                                        .entry(outcome)
                                        .or_insert_with(|| format!("{case:?}{replay}"));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    if let Some(file) = output {
        eprintln!("{} distinct host replays", scripts.len());
        std::fs::write(file, scripts.into_iter().collect::<String>()).unwrap();
    }
    for (outcome, case) in examples {
        eprintln!("{outcome} {case}");
    }
    eprintln!("{count} schedules, {failed} wrong offsets");
    assert!(count >= 1_156_068);
    assert_eq!(failed, 0);
}
