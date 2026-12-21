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

fn widths(scene: &Snapshot) -> Vec<f32> {
    let mut panes: Vec<_> = scene
        .entries()
        .into_iter()
        .map(|(row, _)| (row.column, scene.item(row.node).unwrap().node.width))
        .collect();
    panes.sort_by_key(|p| p.0);
    panes.into_iter().map(|(_, w)| w).collect()
}

#[test]
fn traits_and_thresholds_settle_with_the_panes() {
    let regular = sample_at(667., 375.);
    let mut compact = regular;
    compact.preferences |= 1 << 30;
    for (source, compact_width) in [
        (APP.to_owned(), 667.),
        (APP.replace("width=320", "width=320 minWidth=650"), 347.),
    ] {
        let plan = compile(&source);
        contract::check(&plan).unwrap();
        let mut engine = CoreEngine::new(&plan, 1, host(regular.viewport())).unwrap();
        engine.open("/folder").unwrap();
        let mut scene = Snapshot::default();
        for (sample, detail) in [
            (regular, 347.),
            (compact, compact_width),
            (regular, 347.),
            (sample_at(599., 375.), 599.),
        ] {
            assert!(matches!(
                engine.resize_with_sample(sample),
                Verdict::Accepted | Verdict::Idle
            ));
            sync_snapshot(&mut engine, &mut scene);
            let open = detail == 347.;
            assert_eq!(
                node_text(&mut engine, &scene, "outer"),
                if open { "separate" } else { "collapsed" }
            );
            assert_eq!(
                widths(&scene),
                vec![if open { 320. } else { detail }, detail]
            );
            assert_eq!(node_text(&mut engine, &scene, "inner"), "collapsed");
            assert_eq!(engine.resize_with_sample(sample), Verdict::Idle);
        }
    }
}

#[test]
fn paired_and_nested_splits_are_local_to_the_window() {
    let plan = compile(APP);
    assert_eq!(plan.resources.len(), 2);
    let mut primary = CoreEngine::new(&plan, 1, host(sample_at(959., 700.).viewport())).unwrap();
    let mut other = CoreEngine::new(&plan, 2, host(sample_at(480., 700.).viewport())).unwrap();
    let mut scene = Snapshot::default();
    let mut second = Snapshot::default();
    primary.open("/folder/item").unwrap();
    other.open("/folder").unwrap();
    sync_snapshot(&mut primary, &mut scene);
    sync_snapshot(&mut other, &mut second);
    assert_eq!(node_text(&mut primary, &scene, "outer"), "separate");
    assert_eq!(node_text(&mut primary, &scene, "inner"), "collapsed");
    assert_eq!(widths(&scene), [320., 639., 639.]);
    assert_eq!(node_text(&mut other, &second, "outer"), "collapsed");
    assert_eq!(
        primary.resize(sample_at(960., 700.).viewport()),
        Verdict::Accepted
    );
    sync_snapshot(&mut primary, &mut scene);
    assert_eq!(node_text(&mut primary, &scene, "inner"), "separate");
    assert_eq!(widths(&scene), [320., 240., 400.]);
    other.set_fold_geometry(true, 230, 20);
    sync_snapshot(&mut other, &mut second);
    assert_eq!(node_text(&mut other, &second, "outer"), "separate");
    assert_eq!(node_text(&mut other, &second, "inner"), "separate");
    let columns = other.column_rects();
    assert_eq!(columns.len(), 3);
    assert!(!columns[0].visible);
    assert_eq!((columns[1].width_px, columns[2].width_px), (230, 230));
    other.set_dual_screen(false);
    sync_snapshot(&mut other, &mut second);
    assert_eq!(node_text(&mut other, &second, "outer"), "collapsed");
    assert!(primary.take_revision().unwrap().is_none());
}

#[test]
fn sidebar_and_back_preserve_the_initial_detail() {
    let plan = compile(APP);
    let regular = sample_at(667., 375.);
    let mut engine = CoreEngine::new(&plan, 1, host(regular.viewport())).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    sync_snapshot(&mut engine, &mut scene);
    let inbox = mounted(&mut engine, &scene, "inbox");
    let detail = scene
        .entries()
        .into_iter()
        .find(|(row, _)| row.column == 1)
        .unwrap()
        .0
        .node;
    let owner = ContentOwnerId {
        node: detail,
        generation: scene.item(detail).unwrap().node.generation,
    };
    // Hiding the sidebar gives the same secondary controller the full window.
    for width in [667., 347.] {
        let report = OwnerSample {
            width,
            height: 375.,
            cover: 1,
            safe_area: Default::default(),
        };
        assert_eq!(engine.update_owner(owner, Some(report)), Verdict::Accepted);
        sync_snapshot(&mut engine, &mut scene);
        assert_eq!(mounted(&mut engine, &scene, "inbox"), inbox);
        assert_eq!(node_text(&mut engine, &scene, "inbox"), "Inbox");
        assert_eq!(widths(&scene), [320., width]);
    }
    let node = node_id(&mut engine, "select");
    for (event, id, text) in [
        (Event::Press { node }, "inner", "collapsed"),
        (Event::Back, "inbox", "Inbox"),
    ] {
        assert_eq!(engine.post(event), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        sync_snapshot(&mut engine, &mut scene);
        assert_eq!(node_text(&mut engine, &scene, id), text);
        assert_eq!(widths(&scene), [320., 347.]);
    }
}

#[test]
fn only_a_literal_declared_split_can_be_read() {
    let local = format!("fn hasDetailPane(name: string) -> bool = name == \"home\"\n{APP}");
    assert!(compile(&local).resources.is_empty());
    for argument in ["\"item\"", "\"missing\"", "top(nav).name", ""] {
        let err = contract::compile(&APP.replace(
            "hasDetailPane(\"home\")",
            &format!("hasDetailPane({argument})"),
        ))
        .err()
        .unwrap();
        assert!(err.message.contains("declared split"), "{err}");
    }
}
