use super::{workspace_root, TestApp};

#[test]
#[ignore = "builds Pickup and exercises its native pop-up button offscreen"]
fn choosing_a_pickup_location() {
    let ws = workspace_root();
    ws.join("host/macos/tests/select")
        .offscreen_window("macos-pickup-window", include_str!("PickupWindow.swift"));
}

#[test]
#[ignore = "builds a range control and exercises native actions offscreen"]
fn range_actions_follow_the_authored_step() {
    let app = tempfile::tempdir().unwrap();
    app.write_manifest(r#"{"app":{"name":"Level","id":"org.example.level"},"host":{"macos":{"workerEngine":false}}}"#);
    app.write_contract(r#"component Level:
  state level = 100
  state stride = "5"
  state locked = false
  state inputs = 0
  state changes = 0
  state saved = 100
  action preview(next: number):
    level = next
    inputs = inputs + 1
  action commit(next: number):
    saved = next
    changes = changes + 1
  action setStep(next: string):
    stride = next
  action lock:
    locked = !locked
  view:
    column:
      input type="range" min=50 max=200 step=stride value=level input=preview change=commit disabled=locked aria-label="Level" width=240 height=28
      button "Refine" press=setStep("0.25") aria-label="Refine"
      button "Any step" press=setStep("any") aria-label="Any step"
      button "Lock" press=lock aria-label="Lock"
      text `${level}/${saved} ${inputs}/${changes}`
"#);
    app.offscreen_window("macos-range-window", include_str!("RangeWindow.swift"));
}

#[test]
#[ignore = "checks native pop-up sizing in an offscreen settings window"]
fn popup_titles_fit_the_available_row() {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"Frequency","id":"org.example.frequency"},"host":{"macos":{"workerEngine":false}}}"#,
    )
    .unwrap();
    std::fs::write(
        app.path().join("app.contract"),
        r#"component Frequency:
  state period = "Daily"
  view:
    column width="100%" height="100%":
      list listStyle="inset-grouped" height=240:
        section:
          row:
            text "Frequency"
            select bind=period aria-label="Frequency" testId="grouped":
              option "Daily"
              option "Weekly"
              option "Monthly"
          row:
            text "Schedule"
            select value="long" aria-label="Schedule" testId="long":
              option "Every second Thursday of the month after the morning meeting" value="long"
      row:
        select bind=period aria-label="Repeat interval" testId="plain":
          option "Daily"
          option "Weekly"
          option "Monthly"
      row width=194:
        select value="Monthly" font-size=24 flex-grow=1 min-width=0 aria-label="largeFont" testId="largeFont":
          option "Monthly"
          option "Weekly"
          option "Daily"
        select value="Monthly" flex-grow=1 min-width=0 aria-label="besideLargeFont" testId="besideLargeFont":
          option "Monthly"
          option "Weekly"
          option "Daily"
      row width=194:
        select value="Not available in this account" flex-grow=1 min-width=0 aria-label="unmatched" testId="unmatched":
          option "Monthly"
          option "Weekly"
          option "Daily"
        select value="Monthly" flex-grow=1 min-width=0 aria-label="besideUnmatched" testId="besideUnmatched":
          option "Monthly"
          option "Weekly"
          option "Daily"
"#,
    )
    .unwrap();
    app.offscreen_window(
        "macos-frequency-window",
        include_str!("FrequencyWindow.swift"),
    );
}
