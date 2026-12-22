//! Regression tests verifying unloaded transparent `KIND_IMAGE` nodes leave underlying
//! content unobstructed rather than painting a hardcoded opaque placeholder fill.

mod wire;

#[test]
fn transparent_unloaded_image_does_not_paint_opaque_placeholder_in_canvas() {
    let canvas_kt = std::fs::read_to_string(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("app/src/main/java/exact/android/ExactCanvasView.kt"),
    )
    .unwrap();
    let img_start = canvas_kt
        .find("if (node.kind == KIND_IMAGE && node.imageUrl.isNotEmpty()")
        .expect("KIND_IMAGE draw branch in ExactCanvasView.kt");
    let img_end = img_start
        + canvas_kt[img_start..]
            .find("if (node.kind == KIND_TEXT")
            .expect("KIND_TEXT branch after KIND_IMAGE");
    let img_block = &canvas_kt[img_start..img_end];
    assert!(
        img_block.contains("drawFittedBitmap(canvas, bmp, node, wPx, hPx, hasRadius)"),
        "KIND_IMAGE must draw decoded bitmaps via drawFittedBitmap"
    );
    assert!(
        !img_block.contains("0xFFE2E8F0") && !img_block.contains("node.bgColor == 0"),
        "unloaded transparent KIND_IMAGE must not paint an opaque placeholder over underlying content:\n{img_block}"
    );
}

#[cfg(all(exact_canvas_images, exact_typography))]
#[test]
fn transparent_vs_authored_image_background_wire_projection() {
    use exact_android::{FixedMeasure, Session};
    use exact_engine_api::{SafeAreaInsets, Viewport};
    use wire::Mirror;

    const APP: &str = r##"
component App
  view
    column width="100%" height="100%"
      image "https://example.com/a.png" width=40 height=40 testId="img-transparent"
      image "https://example.com/b.png" width=40 height=40 background-color="#112233" testId="img-opaque"
"##;
    let plan = contract::compile(APP).expect("compile image app").encode();
    let mut session = Session::boot(
        &plan,
        1,
        Viewport {
            width: 390.0,
            height: 844.0,
            font: 16.0,
        },
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .unwrap();
    let delta = session.take_and_acknowledge_delta().expect("initial delta");
    let mut mirror = Mirror::default();
    mirror.apply(&delta);

    let t_id = mirror
        .by_test_id("img-transparent")
        .expect("transparent img");
    let o_id = mirror.by_test_id("img-opaque").expect("opaque img");
    assert_eq!(
        mirror.nodes[&t_id].background, 0,
        "transparent img without authored background must have background == 0"
    );
    assert_eq!(
        mirror.nodes[&o_id].background, 0xFF11_2233,
        "img with authored background must preserve its painted background"
    );
}

#[cfg(all(exact_canvas_images, exact_typography))]
#[test]
fn natural_size_fills_the_missing_axis_of_the_displayed_image() {
    use exact_android::{FixedMeasure, Session};
    use exact_engine_api::{SafeAreaInsets, Verdict, Viewport};
    use exact_scene::Target;

    let plan = contract::compile(
        r#"component App:
  view:
    column:
      image "assets/logo.webp" height=36 align-self="flex-start" testId="logo"
      image "assets/logo.webp" width=125 align-self="flex-start" testId="wide"
      image "assets/logo.webp" width=80 height=40 testId="fixed"
"#,
    )
    .unwrap();
    let mut session = Session::boot(
        &plan.encode(),
        1,
        Viewport {
            width: 390.,
            height: 844.,
            font: 16.,
        },
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .unwrap();
    let mut scene = wire::Mirror::default();
    scene.apply(&session.take_and_acknowledge_delta().unwrap());
    let [logo, wide, fixed] = ["logo", "wide", "fixed"].map(|id| scene.by_test_id(id).unwrap());
    let target = |node| Target::new(scene.revision, node, scene.nodes[&node].generation);
    let mut stale = target(logo);
    stale.generation += 1;
    let source = "assets/logo.webp";
    assert_eq!(
        session.image_size(stale, source, 600, 144),
        Verdict::Dropped
    );
    assert_eq!(
        session.image_size(target(logo), "assets/other.webp", 600, 144),
        Verdict::Dropped
    );
    assert!(session.take_delta().is_none());
    for node in [logo, wide, fixed] {
        assert_eq!(
            session.image_size(target(node), source, 600, 144),
            Verdict::Accepted
        );
        assert_eq!(
            session.image_size(target(node), source, 600, 144),
            Verdict::Idle
        );
    }
    scene.apply(&session.take_and_acknowledge_delta().unwrap());
    assert_eq!(scene.nodes[&logo].frame[2..], [150., 36.]);
    assert_eq!(scene.nodes[&wide].frame[2..], [125., 30.]);
    assert_eq!(scene.nodes[&fixed].frame[2..], [80., 40.]);
}
