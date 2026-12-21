use super::*;
use exact_engine_api::Event;

const APP: &str = r#"
routes nav:
  home "/" split Shortcuts width=320 empty=Inbox:
    folder "/folder" split Folder width=240 minWidth=960 empty=Empty:
      item "/folder/item" Item

component App:
  action selectFolder:
    nav = push(nav, path("folder"))
  provide:
    selectFolder = selectFolder
  view:
    main navigationKey=`${top(nav).id}` width="100%" height="100%":
      outlet

component Shortcuts:
  inject:
    selectFolder: action
  view:
    column:
      button "Select" testId="select" press=selectFolder
      text (hasDetailPane("home") ? "separate" : "collapsed") testId="outer"

component Inbox:
  view:
    text (hasDetailPane("home") ? "Inbox" : "hidden") testId="inbox"

component Folder:
  view:
    text (hasDetailPane("folder") ? "separate" : "collapsed") testId="inner"

component Empty:
  view:
    text "Empty"

component Item:
  view:
    text "Item"
"#;

fn plain(source: &str) -> String {
    source
        .replace(r#"hasDetailPane("home")"#, "true")
        .replace(r#"hasDetailPane("folder")"#, "true")
}

struct Pair {
    read: CoreEngine,
    plain: CoreEngine,
    scene: Snapshot,
    control: Snapshot,
}

impl Pair {
    fn open(source: &str, url: &str, width: f32) -> Self {
        let plan = compile(source);
        let control = compile(&plain(source));
        contract::check(&plan).unwrap();
        assert!(control.resources.is_empty());
        assert_eq!(plan.resources.len(), plan.route_splits.len());
        let viewport = sample_at(width, 375.).viewport();
        let mut read = CoreEngine::new(&plan, 1, host(viewport)).unwrap();
        let mut plain = CoreEngine::new(&control, 2, host(viewport)).unwrap();
        read.open(url).unwrap();
        plain.open(url).unwrap();
        Self {
            read,
            plain,
            scene: Snapshot::default(),
            control: Snapshot::default(),
        }
    }

    fn step(&mut self, mut update: impl FnMut(&mut CoreEngine) -> Verdict) -> Verdict {
        let result = update(&mut self.plain);
        assert_eq!(update(&mut self.read), result);
        result
    }

    fn check(&mut self, outer: bool, widths: &[f32]) {
        sync_snapshot(&mut self.plain, &mut self.control);
        sync_snapshot(&mut self.read, &mut self.scene);
        let mut panes = self.scene.entries();
        assert_eq!(panes, self.control.entries());
        assert_eq!(self.read.column_rects(), self.plain.column_rects());
        panes.sort_by_key(|(row, _)| row.column);
        assert_eq!(panes.len(), widths.len());
        for ((row, _), &width) in panes.into_iter().zip(widths) {
            let pane = self.scene.item(row.node).unwrap();
            assert_eq!(Some(pane), self.control.item(row.node));
            assert_eq!(pane.node.width, width);
        }
        self.text("outer", if outer { "separate" } else { "collapsed" });
    }

    fn text(&mut self, id: &str, expected: &str) {
        assert_eq!(node_text(&mut self.read, &self.scene, id), expected);
    }
}

#[test]
fn traits_and_thresholds_settle_with_the_panes() {
    let regular = sample_at(667., 375.);
    let mut compact = regular;
    compact.preferences |= 1 << 30;
    for (source, explicit) in [
        (APP.to_owned(), false),
        (APP.replace("width=320", "width=320 minWidth=650"), true),
    ] {
        let mut pair = Pair::open(&source, "/folder", 667.);
        for (sample, open) in [
            (regular, true),
            (compact, explicit),
            (regular, true),
            (sample_at(599., 375.), false),
        ] {
            assert!(matches!(
                pair.step(|e| e.resize_with_sample(sample)),
                Verdict::Accepted | Verdict::Idle
            ));
            let widths = if open {
                [320., 347.]
            } else {
                [sample.width; 2]
            };
            pair.check(open, &widths);
            pair.text("inner", "collapsed");
            assert_eq!(pair.step(|e| e.resize_with_sample(sample)), Verdict::Idle);
        }
    }
}

#[test]
fn paired_and_nested_splits_are_local_to_the_window() {
    let mut primary = Pair::open(APP, "/folder/item", 959.);
    let mut other = Pair::open(APP, "/folder", 480.);
    primary.check(true, &[320., 639., 639.]);
    primary.text("inner", "collapsed");
    other.check(false, &[480., 480.]);
    assert_eq!(
        primary.step(|e| e.resize(sample_at(960., 375.).viewport())),
        Verdict::Accepted
    );
    primary.check(true, &[320., 240., 400.]);
    primary.text("inner", "separate");
    for e in [&mut other.read, &mut other.plain] {
        e.set_fold_geometry(true, 230, 20);
    }
    other.check(true, &[480., 230., 230.]);
    other.text("inner", "separate");
    assert!(!other.read.column_rects()[0].visible);
    for e in [&mut other.read, &mut other.plain] {
        e.set_dual_screen(false);
    }
    other.check(false, &[480., 480.]);
    assert!(primary.read.take_revision().unwrap().is_none());
    let mut compact = sample_at(960., 375.);
    compact.preferences |= 1 << 30;
    assert_eq!(
        primary.step(|e| e.resize_with_sample(compact)),
        Verdict::Accepted
    );
    primary.check(false, &[240., 240., 720.]);
    primary.text("inner", "separate");
}

fn sidebar(source: &str) {
    let mut pair = Pair::open(source, "/", 667.);
    pair.check(true, &[320., 347.]);
    let inbox = mounted(&mut pair.read, &pair.scene, "inbox");
    let detail = pair
        .scene
        .entry(exact_route::PLACEHOLDER_VISIT_BIT | 1)
        .unwrap();
    let node = detail.node;
    let owner = ContentOwnerId {
        node,
        generation: pair.scene.item(node).unwrap().node.generation,
    };
    // A placeholder has no navigation key, even when the sidebar is hidden.
    for width in [Some(667.), Some(347.), None] {
        let report = width.map(|width| OwnerSample {
            width,
            height: 375.,
            cover: 1,
            safe_area: Default::default(),
        });
        assert_eq!(
            pair.step(|e| e.update_owner(owner, report)),
            Verdict::AppRefused
        );
        pair.check(true, &[320., 347.]);
        assert_eq!(mounted(&mut pair.read, &pair.scene, "inbox"), inbox);
        pair.text("inbox", "Inbox");
    }
    let node = node_id(&mut pair.read, "select");
    for (event, id, text) in [
        (Event::Press { node }, "inner", "collapsed"),
        (Event::Back, "inbox", "Inbox"),
    ] {
        assert_eq!(pair.step(|e| e.post(event.clone())), Verdict::Queued);
        assert_eq!(pair.step(|e| e.run()), Verdict::Accepted);
        pair.check(true, &[320., 347.]);
        pair.text(id, text);
    }
}

#[test]
fn single_split_preserves_placeholder_allocations() {
    sidebar(
        &APP.replace(
            " split Folder width=240 minWidth=960 empty=Empty",
            " Folder",
        )
        .replace(r#"hasDetailPane("folder")"#, "false"),
    );
}

#[test]
fn unused_nested_split_preserves_placeholder_allocations() {
    sidebar(APP);
}

#[test]
fn only_a_literal_declared_split_can_be_read() {
    let local = format!("fn hasDetailPane(name: string) -> bool = name == \"home\"\n{APP}");
    assert!(compile(&local).resources.is_empty());
    for argument in ["\"item\"", "\"missing\"", "top(nav).name", ""] {
        let source = APP.replace(
            r#"hasDetailPane("home")"#,
            &format!("hasDetailPane({argument})"),
        );
        let err = contract::compile(&source).unwrap_err();
        assert_eq!(err.id, "route-split-field");
        assert!(err.message.contains("declared split"), "{err}");
    }
}

#[test]
fn split_reads_are_admitted_only_on_apple_app_hosts() {
    let entry = std::path::Path::new("app.contract");
    let (plan, map) = contract::compile_path_source_mapped(entry, APP).unwrap();
    for sites in [Some(&map), None] {
        for host in ["ios", "macos"] {
            contract::check_plan_target(&plan, host, sites, entry).unwrap();
        }
        for host in ["android", "linux", "windows", "web", "tvos"] {
            let errors = contract::check_plan_target(&plan, host, sites, entry).unwrap_err();
            assert_eq!(errors[0].id, "route-split-field");
            assert!(errors[0].message.contains(host));
        }
    }
}

#[test]
fn only_a_reached_read_links_the_split_projector() {
    let plain = plain(APP);
    let plan = compile(&plain);
    let unused = format!("{plain}\ncomponent Unused:\n  view:\n    text (hasDetailPane(\"home\") ? \"list\" : \"detail\")");
    assert_eq!(plan.encode(), compile(&unused).encode());
    let links = |plan: &Plan| exact_core_link::emit(plan).unwrap();
    assert!(!links(&plan).contains("with_split_viewport"));
    let reader = compile(APP);
    assert!(links(&reader).contains("with_split_viewport"));
    let ty = reader.resources[0].ty;
    assert!(exact_core_plan::viewport_data::project(&reader, ty, &Default::default()).is_none());
    let ordinary = plain
        .replace(
            "component App:",
            r#"type Size = { width: number }
component App:
  resource vp = exactViewport() as shape Size"#,
        )
        .replace("      outlet", "      text `${vp.width}`\n      outlet");
    let links = links(&compile(&ordinary));
    assert!(links.contains("with_viewport()"));
    assert!(!links.contains("with_split_viewport"));
}
