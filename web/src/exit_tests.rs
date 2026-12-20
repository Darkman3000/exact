//! Exit admission and publication costs (LLP 1172.011 E1, LLP 1172.012 E4).
use crate::{prepare, regressions_tests::fixture, Prepared};
use sha2::{Digest, Sha256};
use std::fs;

const LEAVE: &str = "keyframes leave:\n  to opacity=0\n";
const EXIT: &str = r#"-exact-exit-animation="leave 1s""#;

fn same_files(plain: &Prepared, actual: &Prepared) {
    compare_work(plain, actual);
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
    if source("").contains("text clock.locale") {
        assert!(html(&plain).contains("languagechange"));
    }
    if source("").contains("10 / count") {
        assert!(html(&plain).contains("finite((10/"));
    }
    if source("").contains("button:\n      text") {
        assert!(html(&plain).contains("appearance:auto"));
    }
    if source("").contains("text vp.width") {
        assert!(html(&plain).contains("resize"));
    }
    fs::write(request.app.join("app.contract"), source(declaration)).unwrap();
    if source("").contains("keyframes enter") {
        assert!(html(&plain).contains("@keyframes enter"));
        assert_eq!(
            html(&plain).contains("@keyframes leave"),
            source("").contains("animation=entrance")
        );
    }
    let actual = prepare(&request).unwrap();
    assert_eq!(actual.warnings.len(), 1);
    let range = actual.warnings[0].range.as_ref().unwrap();
    let start = source(declaration).find("-exact-exit-animation").unwrap();
    assert_eq!(
        (range.start as usize, range.end as usize),
        (start, start + 21)
    );
    same_files(&plain, &actual);
}

fn page(attr: &str) -> String {
    format!("{LEAVE}component App:\n  view:\n    text \"Bye\" {attr}\n")
}

#[test]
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
    let actual = prepare(&request).unwrap();
    assert_eq!(actual.warnings.len(), 1);
    let range = actual.warnings[0].range.as_ref().unwrap();
    let start = row(EXIT).find(EXIT).unwrap();
    assert_eq!(
        (range.start as usize, range.end as usize),
        (start, start + 21)
    );
    same_files(&plain, &actual);
}

#[test]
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

fn html(site: &Prepared) -> &str {
    std::str::from_utf8(&site.files["index.html"]).unwrap()
}

#[test]
fn media_guards_do_not_add_a_viewport_or_a_width_read() {
    for guard in ["when env.reducedMotion", "@media (min-width: 600px)"] {
        release(
            |extra| {
                format!("{LEAVE}style Fade:\n  opacity=0.8\n{extra}\ncomponent App:\n  view:\n    text \"Bye\" class=Fade\n")
            },
            &format!("  {guard}:\n    {EXIT}"),
        );
    }
}

#[test]
fn media_reuses_the_width_reader_even_when_an_exit_needs_another_field() {
    release(
        |guard| {
            format!(
                r#"{LEAVE}type VP = {{ width: number }}
style Fade:
  opacity=0.8
  @media (min-width: 600px):
    opacity=1
{guard}
component App:
  resource vp = exactViewport() as shape VP
  view:
    text vp.width class=Fade
"#
            )
        },
        &format!("  when env.reducedMotion:\n    {EXIT}"),
    );
}

#[test]
fn earlier_unused_resource_does_not_shift_a_live_clock_read() {
    release(
        |exit| {
            format!(
                r#"{LEAVE}type VP = {{ prefersReducedMotion: bool }}
component App:
  resource vp = exactViewport() as shape VP
  resource clock = exactTime()
  derive locale = clock.locale
  view:
    text locale {exit}
"#
            )
        },
        r#"-exact-exit-animation=(vp.prefersReducedMotion ? "none" : "leave 1s")"#,
    );
}

#[test]
fn guarded_exit_uses_the_shared_includes_proof() {
    release(
        |exit| {
            format!(
                r#"{LEAVE}component App:
  state returning = ["park"]
  view:
    text "Card" {exit}
"#
            )
        },
        r#"-exact-exit-animation=(returning.includes("park") ? "leave 1s" : "none")"#,
    );
}

#[test]
fn layout_motion_is_still_refused() {
    let (_temp, request) = fixture(&page(&format!(
        r#"{EXIT} -exact-layout-transition="320ms ease""#
    )));
    let Err(errors) = prepare(&request) else {
        panic!("accepted layout motion")
    };
    assert!(
        errors
            .iter()
            .any(|d| d.message.contains("layout_transition")),
        "{errors:?}"
    );
}

#[test]
fn overlays_preserve_file_identity_for_overrides_and_equal_offsets() {
    let (_temp, request) = fixture("");
    let entry = request.app.join("app.contract");
    let mut session = contract::CompileSession::new();
    let mut expected = Vec::new();
    for name in ["First", "Other"] {
        let file = format!("{name}.contract");
        let source = format!(
            r#"// {EXIT}
component {name}:
  view:
    text "-exact-exit-animation" -exact-exit-animation="none"
"#
        );
        let start = source.rfind("-exact-exit-animation=").unwrap();
        expected.push((file.clone(), start, start + 21));
        session.set_contract_overlay(&request.app.join(file), source);
    }
    let source = format!(
        r#"use First from "./First.contract"
use Other from "./Other.contract"
{LEAVE}style Fade:
  {EXIT}
component App:
  view:
    column:
      First()
      Other()
      text "Overrides" class=Fade -exact-exit-animation="none"
"#
    );
    for (start, _) in source.match_indices("-exact-exit-animation") {
        expected.push(("app.contract".into(), start, start + 21));
    }
    session.set_contract_overlay(&entry, source);
    let findings = crate::check_session(&entry, &mut session);
    let mut actual = Vec::new();
    for note in findings {
        assert_eq!(note.id, "web.exit-skipped", "{note:?}");
        let r = note.range.unwrap();
        actual.push((r.file, r.start as usize, r.end as usize));
    }
    actual.sort();
    assert_eq!(actual, expected);
}

#[test]
fn routed_kept_data_uses_one_real_plan_digest_even_at_lazy_wake() {
    let source = |exit: &str| {
        format!(
            r#"{LEAVE}routes nav:
  home "/" render=request
  catalog "/catalog" render=request
source fetchCart() as shape string:
  url "https://shop.example/cart"
component App:
  state note = "Ready"
  resource cart = fetchCart() as shape string else empty() keep
  action clear:
    note = ""
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=`${{top(nav).id}}` navigate=follow:
      if note != "":
        text note {exit}
      text cart
      link href="/catalog":
        text "Catalog"
      button "Clear" press=clear
{labels}"#,
            labels = "      text cart\n".repeat(610),
        )
    };
    let (_temp, mut request) = fixture("");
    request.development = false;
    fs::write(
        request.app.join("app.json"),
        r#"{"app":{"id":"test.shop","name":"Shop"},"grants":["net.fetch https://shop.example"]}"#,
    )
    .unwrap();
    let publish = |exit| {
        fs::write(request.app.join("app.contract"), source(exit)).unwrap();
        let site = prepare(&request).unwrap();
        assert_eq!(
            site.warnings
                .iter()
                .filter(|d| d.id == "web.exit-skipped")
                .count(),
            usize::from(!exit.is_empty())
        );
        let raw_bytes = site.files.values().map(Vec::len).sum::<usize>();
        let (key, script) = site
            .files
            .iter()
            .find(|(name, _)| name.ends_with(".js"))
            .unwrap();
        let script = std::str::from_utf8(script).unwrap();
        assert!(script.contains("function _boot("));
        let prefix = "KEPT_PRE='exact:kept:v1:";
        let digest = script.split_once(prefix).unwrap().1[..12].to_string();
        assert!(digest.bytes().all(|b| b.is_ascii_hexdigit()));
        assert!(script.contains(&format!("startsWith('exact:kept:v1:{digest}:')")));
        assert_eq!(
            key,
            &format!("regions/{}.js", crate::chunk_api::digest(script.as_bytes()))
        );
        let sri = crate::regions::sri_of(key);
        assert!(html(&site).contains(&sri));
        let name = key.clone();
        (site, digest, raw_bytes, sri, name)
    };
    let (plain, a, before, plain_sri, plain_name) = publish("");
    let (actual, b, after, exit_sri, exit_name) = publish(EXIT);
    eprintln!("routed bytes plain={before} exit={after}");
    assert_eq!(before, after);
    assert_ne!(a, b);
    let normalize_key = |mut site: Prepared, digest: &str| {
        for bytes in site.files.values_mut() {
            *bytes = std::str::from_utf8(bytes)
                .unwrap()
                .replace(digest, "DIGEST")
                .into_bytes();
        }
        site
    };
    assert_eq!((plain_name, plain_sri), (exit_name, exit_sri));
    same_files(&normalize_key(plain, &a), &normalize_key(actual, &b));
}

#[test]
fn repeated_motion_arguments_preserve_live_content_and_sites() {
    let attr = "-exact-exit-animation=exit";
    let source = |exit: &str| {
        format!(
            r#"{LEAVE}component App:
  resource clock = exactTime()
  state n = 1
  action add:
    n = n + 1
  view:
    column:
      button "Add" press=add
      Banner(label="first", exit="leave 1s")
      Banner(label="other", exit="leave 2s")
      text n testId="tail"
      text clock.locale
      Label(label="Extra")
      Label(label="Again")
component Label:
  props:
    label: string
  view:
    text label
component Banner:
  props:
    label: string
    exit: string
  view:
    text label {exit:width$} opacity=0.5 testId=label
"#,
            width = attr.len()
        )
    };
    let (_temp, mut request) = fixture("");
    for development in [false, true] {
        request.development = development;
        let publish = |exit| {
            fs::write(request.app.join("app.contract"), source(exit)).unwrap();
            let (plan, _) = contract::compile_path_mapped_with_omissions(
                &request.app.join("app.contract"),
                development,
            )
            .unwrap();
            let site = prepare(&request).unwrap();
            let body = html(&site);
            for name in ["first", "other", "tail"] {
                assert!(body.contains(&format!("data-testid=\"{name}\"")));
            }
            assert!(body.contains("opacity:"));
            (site, plan.component_uses.len())
        };
        let (plain, shared) = publish("");
        let (actual, retained) = publish(attr);
        assert_eq!(shared, 4);
        assert_eq!(retained, 2);
        if development {
            let elements = |site: &Prepared| {
                let table: serde_json::Value =
                    serde_json::from_slice(&site.files["provenance.json"]).unwrap();
                table["elements"].clone()
            };
            let sites = elements(&plain);
            assert_eq!(sites["/#0/3"]["line"], 13);
            assert_eq!(sites["/#0/1"]["line"], 27);
            assert_eq!(sites["/#0/5"]["line"], 21);
            assert_eq!(sites, elements(&actual));
        }
        let expanded = shared - retained;
        eprintln!("repeated dev={development} expanded={expanded}");
        assert_eq!(actual.warnings.len(), 1);
        let note = &actual.warnings[0];
        assert!(note.message.contains("expanded at 2 uses"));
        assert!(note.message.contains("Banner"), "{note:?}");
        for line in [11, 12] {
            assert!(
                note.related.iter().any(|site| site.range.line == line)
                    || note.message.contains(&line.to_string()),
                "missing Banner call on line {line} in {note:?}"
            );
        }
        compare_work(&plain, &actual);
    }
}

fn compare_work(plain: &Prepared, actual: &Prepared) {
    let bytes = |site: &Prepared| site.files.values().map(Vec::len).sum::<usize>();
    eprintln!(
        "{} plain={} exit={}",
        std::thread::current().name().unwrap_or("page"),
        bytes(plain),
        bytes(actual)
    );
    let work = |site: &Prepared| {
        let mut features = std::collections::BTreeSet::new();
        let mut counts = std::collections::BTreeMap::new();
        for (name, data) in &site.files {
            if !name.ends_with(".js") && !name.ends_with(".html") {
                continue;
            }
            let body = std::str::from_utf8(data).unwrap();
            for style in body.split("<style").skip(1) {
                let css = style
                    .split_once('>')
                    .unwrap()
                    .1
                    .split_once("</style>")
                    .unwrap()
                    .0;
                features.extend(
                    css.split_terminator('}')
                        .map(|rule| ("css", rule.to_owned())),
                );
            }
            for prefix in [
                "function ",
                "addEventListener(",
                "setTimeout(",
                "setInterval(",
                "@keyframes ",
                "@property ",
                "matchMedia(",
            ] {
                for suffix in body.split(prefix).skip(1) {
                    let key = suffix.split(['(', ')', ',', '{', ' ']).next().unwrap();
                    if prefix == "function "
                        && ["j", "_c"].iter().any(|name| {
                            key.strip_prefix(name)
                                .is_some_and(|id| id.parse::<usize>().is_ok())
                        })
                    {
                        continue;
                    }
                    features.insert((prefix, key.to_string()));
                }
            }
            for table in body.split("resources=[").skip(1) {
                if let Some((rows, _)) = table.split_once(",];") {
                    for row in rows.split("},{") {
                        features.insert(("resource", row.to_owned()));
                    }
                }
            }
            for reader in body.split("platform:{read:").skip(1) {
                let expression = reader.split(",key:").next().unwrap();
                features.insert(("platform read", expression.to_owned()));
            }
            for marker in [
                "platform:{read:",
                ",gate:()=>",
                "facts[",
                "resources[",
                ".value[",
                "addEventListener(",
                "setTimeout(",
                "setInterval(",
            ] {
                *counts.entry(marker).or_insert(0) += body.matches(marker).count();
            }
        }
        (features, counts)
    };
    assert_eq!(work(plain), work(actual));
}

#[test]
fn conditional_styles_keep_their_sites_on_a_generated_list() {
    let source = |attr: &str| {
        format!(
            r#"{LEAVE}style Dim:
  opacity=0.4
  {attr:width$}
style Bright:
  opacity=1
component App:
  state dim = false
  action toggle:
    dim = !dim
  view:
    column:
      button "Toggle" press=toggle
      list listStyle="none" testId="wrap" class=(dim ? Dim : Bright):
        for title in ["Banner"] key=title:
          text title testId="row"
"#,
            width = EXIT.len()
        )
    };
    let (_temp, request) = fixture("");
    let publish = |attr| {
        fs::write(request.app.join("app.contract"), source(attr)).unwrap();
        let mut site = prepare(&request).unwrap();
        let data = site.files.get_mut("provenance.json").unwrap();
        let mut table: serde_json::Value = serde_json::from_slice(data).unwrap();
        assert!(table["inputs_sha256"].is_string());
        table["inputs_sha256"] = serde_json::Value::Null;
        *data = serde_json::to_vec(&table).unwrap();
        site
    };
    let plain = publish("");
    assert!(html(&plain).contains("opacity"));
    same_files(&plain, &publish(EXIT));
}

#[test]
fn an_exit_guard_does_not_move_a_width_query_to_a_second_declared_viewport() {
    for visible in ["vp.width", "wide.width", "vp.width\n      text wide.width"] {
        release(
            |guard| {
                format!(
                    r#"{LEAVE}type Narrow = {{ width: number }}
type Wide = {{ width: number, prefersReducedMotion: bool }}
style Fade:
  opacity=0.8
  @media (min-width: 600px):
    opacity=1
{guard}
component App:
  resource vp = exactViewport() as shape Narrow
  resource wide = exactViewport() as shape Wide
  view:
    column:
      text {visible} class=Fade
"#
                )
            },
            &format!("  when env.reducedMotion:\n    {EXIT}"),
        );
    }
}

#[test]
fn guarded_component_arguments_do_not_add_a_viewport_read() {
    let source = |exit: &str| {
        format!(
            r#"{LEAVE}type VP = {{ prefersReducedMotion: bool }}
component App:
  resource vp = exactViewport() as shape VP
  view:
    column:
      Banner(quiet=vp.prefersReducedMotion)
      Banner(quiet=vp.prefersReducedMotion)
component Banner:
  props:
    quiet: bool
  view:
    text "Hi" {exit}
"#
        )
    };
    let (_temp, mut request) = fixture(&source(""));
    request.development = false;
    let plain = prepare(&request).unwrap();
    fs::write(
        request.app.join("app.contract"),
        source(r#"-exact-exit-animation=(quiet ? "none" : "leave 1s")"#),
    )
    .unwrap();
    let actual = prepare(&request).unwrap();
    compare_work(&plain, &actual);
}

#[test]
fn development_hooks_read_only_the_fields_used_by_the_page() {
    let source = |guard: &str| {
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
    };
    let guard = format!("  when env.reducedMotion:\n    {EXIT}");
    let (_temp, request) = fixture("");
    let publish = |g| {
        fs::write(request.app.join("app.contract"), source(g)).unwrap();
        let mut census = crate::census::Census::default();
        census.test_hooks = true;
        crate::prepare_checked(&request, &mut census, None).unwrap()
    };
    let plain = publish("");
    let actual = publish(&guard);
    assert!(html(&plain).contains("width"));
    assert_eq!(
        html(&plain).matches("prefersReducedMotion").count(),
        html(&actual).matches("prefersReducedMotion").count()
    );
    compare_work(&plain, &actual);
}

fn retained_ratio(resources: &str) {
    release(
        |exit| {
            format!(
                r#"{LEAVE}type VP = {{ prefersReducedMotion: bool, width: number }}
component App:
  {resources}
  derive ratio = vp.width
  derive ratio2 = 10 / ratio
  view:
    column:
      text clock.locale
      text "Test" {exit}
"#
            )
        },
        r#"-exact-exit-animation=(ratio > 0 ? "none" : "leave 1s")"#,
    );
}

#[test]
fn retained_derive_reads_the_second_resource() {
    retained_ratio("resource clock = exactTime()\n  resource vp = exactViewport() as shape VP");
}

#[test]
fn retained_derive_reads_the_first_resource() {
    retained_ratio("resource vp = exactViewport() as shape VP\n  resource clock = exactTime()");
}

#[test]
fn a_refusing_root_still_checks_the_write() {
    release(
        |exit| {
            format!(
                r#"{LEAVE}component App:
  resource clock = exactTime()
  state count = 1
  derive ratio = 10 / count
  action set:
    count = 0
  view:
    column:
      button "Set" press=set
      text clock.locale
      text count {exit}
"#
            )
        },
        r#"-exact-exit-animation=(ratio > 0 ? "none" : "leave 1s")"#,
    );
}

fn repeated_viewport_read(declaration: &str) {
    let source = |exit: &str| {
        format!(
            r#"{LEAVE}type VP = {{ width: number }}
component App:
  resource vp = exactViewport() as shape VP
  view:
    column:
      Banner(label="item0", val=vp.width, exit="leave 1s")
      Banner(label="item1", val=vp.width, exit="leave 1s")
component Banner(label: string, val: number, exit: string):
  view:
    text `${{label}} ${{val}}` {exit}
"#
        )
    };
    let (_temp, mut request) = fixture("");
    for development in [false, true] {
        request.development = development;
        let build = |exit| {
            fs::write(request.app.join("app.contract"), source(exit)).unwrap();
            prepare(&request).unwrap()
        };
        let plain = build("");
        let actual = build(declaration);
        assert_eq!(actual.warnings.len(), 1);
        assert_eq!(html(&plain).matches("resources[0].value").count(), 3);
        assert!(!html(&plain).contains("setTimeout("));
        compare_work(&plain, &actual);
    }
}

#[test]
fn a_motion_prop_preserves_viewport_work() {
    repeated_viewport_read("-exact-exit-animation=exit");
}

#[test]
fn a_guarded_motion_prop_preserves_viewport_work() {
    repeated_viewport_read(r#"-exact-exit-animation=(val > 0 ? exit : "none")"#);
}

#[test]
fn label_motion_preserves_native_button_appearance() {
    release(
        |exit| format!("{LEAVE}component App:\n  view:\n    button:\n      text \"Hi\" {exit}\n"),
        EXIT,
    );
}

#[test]
fn a_width_projection_keeps_its_viewport() {
    release(
        |exit| {
            format!(
                r#"{LEAVE}type VP = {{ width: number }}
component App:
  resource vp = exactViewport() as shape VP
  view:
    column {exit} width=(vp.width > 420 ? 100 : 25):
      text "x"
"#
            )
        },
        EXIT,
    );
}

#[test]
fn a_style_used_by_different_components_has_no_expansion_cost() {
    let source = format!(
        r#"{LEAVE}style Fade:
  opacity=0.5
  {EXIT}
component App:
  view:
    column:
      Banner(show=true)
      Toast(show=true)
component Banner(show: bool):
  view:
    text "Banner" class=Fade
component Toast(show: bool):
  view:
    text "Toast" class=Fade
"#
    );
    let (_temp, request) = fixture(&source);
    let site = prepare(&request).unwrap();
    assert_eq!(site.warnings.len(), 1);
    assert!(
        !site.warnings[0].message.contains("expanded"),
        "{:?}",
        site.warnings
    );
}

#[test]
fn unused_exit_comparison_includes_development_input_identity() {
    let (_temp, request) = fixture("");
    let entry = request.app.canonicalize().unwrap().join("app.contract");
    let publish = |attr| {
        let source = format!(
            "{LEAVE}component App:\n  view:\n    text \"Hi\"\nstyle Spare:\n  opacity=1\n  {attr}\n"
        );
        fs::write(&entry, source).unwrap();
        let (plan, map) = contract::compile_path_mapped_with_omissions(&entry, true).unwrap();
        let digest = contract::plan_digest(&plan.encode());
        let site =
            crate::prepare_checked(&request, &mut Default::default(), Some(&(plan, map))).unwrap();
        let table: serde_json::Value =
            serde_json::from_slice(&site.files["provenance.json"]).unwrap();
        assert_eq!(table["inputs_sha256"], site.inputs_sha256);
        (site, digest, table["elements"].clone())
    };
    let (plain, plan, sites) = publish("");
    let (actual, exit_plan, exit_sites) = publish(EXIT);
    assert_eq!(sites, exit_sites);
    assert_eq!(plan, exit_plan);
    assert!(html(&plain) == html(&actual));
    assert_eq!(
        plain.inputs_sha256, actual.inputs_sha256,
        "same encoded plan {plan}"
    );
    same_files(&plain, &actual);
}

fn invalid_style(node: &str) {
    let source = format!("{LEAVE}style Spare:\n  -exact-exit-animation=\"leave 1s infinite\"\ncomponent App:\n  view:\n    {node}\n");
    let (_temp, request) = fixture(&source);
    let Err(errors) = prepare(&request) else {
        panic!("accepted infinite exit on {node}")
    };
    assert!(
        errors.iter().any(|d| d.message.contains("must end")),
        "{errors:?}"
    );
}

#[test]
fn unused_exit_must_end() {
    invalid_style("text \"Hi\"");
}

#[test]
fn overridden_exit_must_end() {
    invalid_style("text \"Hi\" class=Spare -exact-exit-animation=\"none\"");
}

#[test]
fn closed_style_validation_applies_to_overridden_exits() {
    for suffix in ["", r#" -exact-exit-animation="none""#] {
        let source = format!(
            r#"{LEAVE}style Spare:
  -exact-exit-animation="leave 1s steps(2)"
component App:
  view:
    text "Hi" class=Spare{suffix}
"#
        );
        let (_temp, request) = fixture(&source);
        let Err(errors) = prepare(&request) else {
            panic!("accepted unsupported easing with suffix {suffix:?}")
        };
        assert_eq!(
            errors[0].actual.as_deref(),
            Some("value.style.exit_animation")
        );
    }
}

#[test]
fn motion_passed_through_a_shared_wrapper_has_a_finite_value() {
    release(
        |exit| {
            format!(
                r#"{LEAVE}component App:
  view:
    column:
      Outer(label="first", motion="leave 1s")
      Outer(label="second", motion="leave 2s")
component Outer(label: string, motion: string):
  view:
    column:
      Banner(label=label, motion=motion)
component Banner(label: string, motion: string):
  view:
    text label {exit}
"#
            )
        },
        "-exact-exit-animation=motion",
    );
}
