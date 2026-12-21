use super::*;

#[test]
fn both_axes_share_clip_and_targets() {
    let plan = contract::compile(include_str!("../side.contract")).unwrap();
    let mut display = Display::boot(plan, (640, 480), 192).unwrap();
    let show = |d: &mut Display, event| d.dispatch(event, |f, _| Ok(f)).unwrap();
    show(&mut display, Expose);
    let reading = display.host.snapshot().all_reading_order();
    let shown = display.host.presented().unwrap();
    let first = shown.controls[0].rect;
    let second = shown.controls[1].node;
    let (x, y) = (2 * (first.x + 10), 2 * (first.y + 10));
    assert!(shown.controls[1]
        .rect
        .intersect(shown.controls[1].clip)
        .is_empty());
    show(&mut display, Wheel(x, y, 6.));
    let targets = display.targets();
    let queued = [targets.capture(Down(x, y)), targets.capture(Up(x, y))];
    show(&mut display, Horizontal(x, y, 200.));
    assert_eq!(display.host.snapshot().all_reading_order(), reading);
    let shifted = display.host.presented().unwrap();
    assert_eq!(shifted.controls[1].node, second);
    assert_eq!(shifted.scrollers[0].left, 0.);
    assert_eq!(shifted.scrollers[1].left, 160.);
    assert_eq!(shifted.scrollers[1].offset, 6.);
    assert_eq!(shifted.controls[1].rect.x, first.x);
    assert_eq!(shifted.controls[1].rect.y, first.y - 6);
    for e in queued {
        display.deliver(e, |f, _| Ok(f)).unwrap();
    }
    assert_eq!(display.host.text("picked").as_deref(), Some("Picked: 0"));
    for e in [Down(x, y), Up(x, y)] {
        show(&mut display, e);
    }
    assert_eq!(display.host.text("picked").as_deref(), Some("Picked: 2"));
    show(&mut display, Horizontal(x, y, 12.));
    assert_eq!(display.host.presented().unwrap().scrollers[0].left, 12.);
    show(&mut display, Horizontal(x, y, -200.));
    assert_eq!(display.host.presented().unwrap().scrollers[1].left, 0.);
    show(&mut display, Stroke("Tab", Held::default(), false));
    show(&mut display, Stroke("Tab", Held::default(), false));
    let focus = display.host.focus().unwrap();
    let control = display
        .host
        .presented()
        .unwrap()
        .controls
        .iter()
        .find(|c| c.node == focus)
        .unwrap();
    assert!(!control.rect.intersect(control.clip).is_empty());
}
