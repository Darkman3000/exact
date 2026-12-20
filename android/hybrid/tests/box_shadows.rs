use exact_android::{FixedMeasure, Session};
use exact_engine_api::{SafeAreaInsets, Viewport};

fn boot() -> Result<Session, String> {
    let plan = contract::compile(r##"
component App:
  state raised = true
  action toggle:
    raised = !raised
  view:
    column:
      column testId="card" height=92 border-radius=18 box-shadow=(raised ? "0 12px 22px light-dark(#06445AC0,#EEEEEE)" : "none")
      button "Toggle" press=toggle testId="toggle"
"##).unwrap();
    Session::boot(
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
}

#[cfg(not(all(exact_native, feature = "box-shadows")))]
#[test]
fn a_host_without_the_shadow_reader_refuses_the_plan() {
    let error = boot().err().expect("accepted a shadow without its reader");
    assert!(error.contains("box-shadows"), "{error}");
}

#[cfg(all(exact_native, feature = "box-shadows"))]
mod wire;

#[cfg(all(exact_native, feature = "box-shadows"))]
#[test]
fn shadows_follow_the_scheme_and_clear_and_return_without_a_fill_change() {
    let mut session = boot().unwrap();
    let mut scene = wire::Mirror::default();
    scene.apply(&session.take_and_acknowledge_delta().unwrap());
    let card = scene.by_test_id("card").unwrap();
    let toggle = scene.by_test_id("toggle").unwrap();
    let (dark, wire) = scene.nodes[&card]
        .shadow
        .clone()
        .expect("missing outer shadow");
    assert!(!dark);
    let layers = exact_scene::shadow::decode_base64_wire(&wire).unwrap();
    let [layer] = layers.as_slice() else {
        panic!("expected one layer")
    };
    assert!(!layer.inset);
    assert_eq!(
        (layer.offset_y, layer.blur, layer.light_rgba),
        (12., 22., 0x06445ac0)
    );
    assert!(session.set_dark(true));
    scene.apply(&session.take_and_acknowledge_delta().unwrap());
    let raised = Some((true, wire));
    assert_eq!(scene.nodes[&card].shadow, raised);
    for (now, expected) in [(16, None), (32, raised)] {
        assert!(session.press(scene.revision, toggle, scene.nodes[&toggle].generation, now));
        let update = scene.apply(&session.take_and_acknowledge_delta().unwrap());
        assert!(!update.whole);
        assert_eq!(scene.nodes[&card].shadow, expected);
    }
}

#[test]
fn the_android_reader_matches_the_scene_schema() {
    assert_eq!(
        include_str!("../app/src/main/java/exact/android/shadows/ShadowWire.kt"),
        exact_scene::SHADOW_KOTLIN
    );
}
