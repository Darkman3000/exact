//! Exit admission and publication costs (LLP 1172.011 E1, LLP 1172.012 E4).
use crate::{prepare, regressions_tests::fixture, Prepared};
use sha2::{Digest, Sha256};
use std::fs;

const LEAVE: &str = "keyframes leave:\n  to opacity=0\n";
const EXIT: &str = r#"-exact-exit-animation="leave 1s""#;

fn same_files(plain: &Prepared, actual: &Prepared) {
    assert!(
        plain.files.keys().eq(actual.files.keys()),
        "file set differs"
    );
    for (name, bytes) in &plain.files {
        assert!(bytes == &actual.files[name], "{name} changed");
    }
}

fn release(source: impl Fn(&str) -> String, declaration: &str) {
    let (_temp, mut request) = fixture(&source(""));
    request.development = false;
    let plain = prepare(&request).unwrap();
    fs::write(request.app.join("app.contract"), source(declaration)).unwrap();
    same_files(&plain, &prepare(&request).unwrap());
}

fn page(attr: &str) -> String {
    format!("{LEAVE}component App:\n  view:\n    text \"Bye\" {attr}\n")
}

#[test]
#[should_panic(expected = "The web publisher cannot emit the exit_animation style")]
fn static_page_publishes_without_exit_css_or_script() {
    let (_temp, mut request) = fixture(&page(EXIT));
    request.development = false;
    let site = prepare(&request).unwrap();
    let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
    assert!(html.contains("<div>Bye</div>"));
    assert!(!html.contains("@keyframes") && !html.contains("<script"));
}

#[test]
fn seeded_no_exit_matches_the_published_page() {
    // Both complete files from the release publisher, including the unused keyframes input.
    let (_temp, mut request) = fixture(&page(""));
    request.development = false;
    let files = prepare(&request).unwrap().files;
    assert_eq!(files.len(), 2);
    for (name, expected) in [
        (
            "404.html",
            "eb5f2aad1c9cf15a6be105d41742d75c2365453f7ddd24875623e5d5119b8265",
        ),
        (
            "index.html",
            "2fcd1340cb17a4f06033cfce6e26fbe9ff3333177ee7fc865146d97b9bdab197",
        ),
    ] {
        let digest = |bytes: &[u8]| format!("{:x}", Sha256::digest(bytes));
        let mut bytes = files[name].clone();
        assert_eq!(digest(&bytes), expected, "{name}");
        bytes.push(b' ');
        assert_ne!(digest(&bytes), expected);
    }
}

#[test]
#[should_panic(expected = "one note per unused declaration")]
fn check_counts_both_unused_declarations_in_the_editor_buffer() {
    let (_temp, request) = fixture(&page(""));
    let source = format!(
        r#"{LEAVE}style Spare:
  {EXIT}
  when env.reducedMotion:
    {EXIT}
component App:
  view:
    text "Bye"
"#
    );
    let findings = crate::check_source(&request.app.join("app.contract"), &source);
    let lines = findings
        .iter()
        .map(|d| {
            assert_eq!(d.id, "web.exit-skipped");
            d.range.as_ref().unwrap().line
        })
        .collect::<Vec<_>>();
    assert_eq!(lines, [4, 6], "one note per unused declaration");
}

#[test]
#[should_panic(expected = "Row Markdown row has a second node")]
fn live_markdown_accepts_a_plain_sibling_with_an_exit() {
    let row = |exit: &str| {
        format!(
            r#"{LEAVE}type Message = {{ id: string, text: string }}
type Edit = {{ entries: Message[] }}
source changes() -> Edit:
  origin serving
  url "/changes"
component App:
  state count = 0
  resource event = changes() as shape Edit else empty()
  action opened:
    count = 1
  action closed:
    count = 2
  action record:
    count = count + 1
  view:
    column:
      text count
      for e in event.entries key=e.id:
        text e.id {exit}
        text e.text markup="markdown"
"#
        )
    };
    let (_temp, mut request) = fixture(&row(""));
    request.development = false;
    fs::write(
        request.app.join("app.json"),
        include_str!("../tests/fixtures/live-replies/app.json"),
    )
    .unwrap();
    let plain = prepare(&request).unwrap();
    fs::write(request.app.join("app.contract"), row(EXIT)).unwrap();
    same_files(&plain, &prepare(&request).unwrap());
}

#[test]
#[should_panic(expected = "The web publisher cannot emit the exit_animation style")]
fn exit_does_not_position_a_container_or_retain_a_keyed_row() {
    release(
        |exit| {
            format!(
                r#"{LEAVE}component App:
  state shown = true
  action toggle:
    shown = !shown
  view:
    column:
      button "Toggle" press=toggle
      column overflow="hidden":
        if shown:
          for title in ["Banner"] key=title:
            column {exit} z-index=1:
              text title
      text "Sibling"
"#
            )
        },
        EXIT,
    );
}

#[test]
#[should_panic(expected = "The web publisher cannot emit the exit_animation style")]
fn an_entry_animation_keeps_its_own_rule() {
    release(
        |exit| {
            format!(
                r#"{LEAVE}keyframes enter:
  from opacity=0
component App:
  view:
    text "Bye" animation="enter 1s" {exit}
"#
            )
        },
        EXIT,
    );
}

#[test]
#[should_panic(expected = "The web publisher cannot emit the exit_animation style")]
fn a_bound_entry_animation_preserves_the_control_keyframes() {
    release(
        |exit| {
            format!(
                r#"{LEAVE}keyframes enter:
  from opacity=0
component App:
  state entrance = "enter 1s"
  view:
    text "Bye" animation=entrance {exit}
"#
            )
        },
        EXIT,
    );
}

#[test]
#[should_panic(expected = "The web publisher cannot emit the exit_animation style")]
fn exit_alone_does_not_subscribe_to_the_viewport() {
    release(
        |exit| {
            format!(
                r#"{LEAVE}type VP = {{ prefersReducedMotion: bool }}
component App:
  resource vp = exactViewport() as shape VP
  view:
    text "Bye" {exit}
"#
            )
        },
        r#"-exact-exit-animation=(vp.prefersReducedMotion ? "none" : "leave 1s")"#,
    );
}

#[test]
#[should_panic(expected = "The web publisher cannot emit the exit_animation style")]
fn the_same_viewport_read_stays_live_in_text() {
    release(
        |exit| {
            format!(
                r#"{LEAVE}type VP = {{ prefersReducedMotion: bool }}
component App:
  resource vp = exactViewport() as shape VP
  view:
    text (vp.prefersReducedMotion ? "Still" : "Moving") {exit}
"#
            )
        },
        r#"-exact-exit-animation=(vp.prefersReducedMotion ? "none" : "leave 1s")"#,
    );
}

#[test]
#[should_panic(expected = "The web publisher cannot emit the exit_animation style")]
fn an_exit_can_be_the_only_use_of_a_motion_parameter() {
    let source = format!(
        r#"{LEAVE}component App:
  params:
    fade: duration = "100ms"
  view:
    text "Bye" -exact-exit-animation="leave param.fade"
"#
    );
    let (_temp, request) = fixture(&source);
    let published = prepare(&request).unwrap();
    assert_eq!(published.warnings.len(), 1);
    assert_eq!(published.warnings[0].id, "web.exit-skipped");
}

#[test]
#[should_panic(expected = "The web publisher cannot emit the exit_animation style")]
fn an_exit_only_component_argument_does_not_keep_its_derive_live() {
    release(
        |exit| {
            format!(
                r#"{LEAVE}type VP = {{ prefersReducedMotion: bool }}
component App:
  resource vp = exactViewport() as shape VP
  view:
    Banner(exit=(vp.prefersReducedMotion ? "none" : "leave 1s"))
component Banner:
  props:
    exit: string
  view:
    text "Bye" {exit}
"#
            )
        },
        "-exact-exit-animation=exit",
    );
}

#[test]
#[should_panic(expected = "The web publisher cannot emit the exit_animation style")]
fn locale_does_not_gain_a_minute_timer() {
    release(
        |exit| {
            format!(
                r#"{LEAVE}component App:
  resource clock = exactTime()
  view:
    text clock.locale {exit}
"#
            )
        },
        r#"-exact-exit-animation=(clock.utcOffset > 0 ? "none" : "leave 1s")"#,
    );
}

#[test]
#[should_panic(expected = "The web publisher cannot emit the exit_animation style")]
fn the_clock_reader_can_resolve_every_resource_index() {
    release(
        |exit| {
            format!(
                r#"{LEAVE}type VP = {{ prefersReducedMotion: bool }}
component App:
  resource clock = exactTime()
  resource vp = exactViewport() as shape VP
  view:
    text clock.locale {exit}
"#
            )
        },
        r#"-exact-exit-animation=(vp.prefersReducedMotion ? "none" : "leave 1s")"#,
    );
}

#[test]
#[should_panic(expected = "The web publisher cannot emit the exit_animation style")]
fn an_exit_guard_keeps_width_without_a_motion_field() {
    release(
        |guard| {
            format!(
                r#"{LEAVE}style Fade:
  opacity=0.8
  @media (min-width: 600px):
    opacity=1
{guard}
component App:
  view:
    text "Bye" class=Fade
"#
            )
        },
        &format!("  when env.reducedMotion:\n    {EXIT}"),
    );
}

#[test]
fn seeded_invalid_exits_keep_the_compiler_refusal() {
    for (value, reason, column) in [
        ("leave 1s infinite", "must end", 38),
        ("leave 1s paused", "must end", 38),
        ("missing 1s", "no `keyframes missing` is declared", 38),
        ("leave 1xs", "is not a time", 16),
    ] {
        let source = page(&format!(r#"-exact-exit-animation="{value}""#));
        let (_temp, request) = fixture(&source);
        let Err(errors) = prepare(&request) else {
            panic!("accepted invalid exit {value}");
        };
        assert_eq!(errors.len(), 1);
        let error = &errors[0];
        assert_eq!(error.id, "web.input-invalid");
        assert!(error.message.contains(reason), "{error:?}");
        let at = error.range.as_ref().unwrap();
        assert_eq!((at.line, at.column), (5, column));
    }
}
