use super::exercise_list_fixture;

list_window_tests! {
    "Placement",
    include_str!("placement.contract"),
    include_str!("PlacementWindow.swift");
    worker list_placement_on_appkit =>
        "opens and follows list ends from scene placement requests on the AppKit worker",
    main list_placement_on_main => "checks list placement with the worker disabled",
}

#[test]
#[ignore = "compares gradient and child paint ranks in an offscreen AppKit window"]
fn gradient_behind_negative_children_on_appkit() {
    exercise_list_fixture(
        false,
        "Gradient",
        r#"
component App:
  view:
    column:
      for radius in [0, 10, 20] key=radius:
        view position="relative" z-index=0 width=64 height=80 border-radius=radius border-top-left-radius=(radius == 20 ? 4 : radius) testId=`shade-${radius}` background-image="linear-gradient(blue, cyan)":
          view position="relative" z-index=-1 width=32 height=40 testId=`child-${radius}` background-color="red"
"#,
        include_str!("GradientWindow.swift"),
    );
}
