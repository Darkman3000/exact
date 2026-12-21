use super::*;

#[test]
fn seeded_field_hit_uses_bytes_and_the_whole_cluster() {
    let value = "àe\u{301}界";
    assert_eq!(cursor_byte(value, 0, 1), Some(2));
    assert_eq!(cursor_byte(value, 2, 0), Some(2));
    assert_eq!(cursor_byte(value, 2, 2), Some(5));
    assert_eq!(cursor_byte(value, 5, 1), Some(8));
    assert_eq!(cursor_byte(value, 8, 0), Some(8));
    assert_eq!(cursor_byte(value, 1, 0), None);
    assert_eq!(cursor_byte(value, 8, 1), None);
    assert_eq!(cursor_byte(value, -1, 0), None);
}

#[test]
fn seeded_list_cover_requires_every_pixel() {
    let port = Rect::new(0, 0, 300, 120);
    let cover = |scale, clip, top, rows| covers(port, scale, clip, top, 48, rows);
    assert!(cover(ONE, port, 24, 3));
    assert!(cover(2 * ONE, port, 0, 3));
    assert!(!cover(ONE, port, 25, 3));
    assert!(!cover(ONE, port, 0, 2));
    assert!(!cover(ONE, Rect::new(1, 0, 299, 120), 0, 3));
    assert!(!cover(ONE * 5 / 4, port, 0, 3));
}

#[test]
fn seeded_click_maps_the_visible_composition_to_the_stored_selection() {
    let hit = |shown: &str, i| committed_hit("aé😀c", shown, Some(("仮名", 1, 7)), i);
    assert_eq!(hit("a仮名c", 0), Some(0));
    assert_eq!(hit("a仮名c", 4), Some(1));
    assert_eq!(hit("a仮名c", 7), Some(7));
    assert_eq!(hit("a仮名c", 8), Some(8));
    assert_eq!(hit("a仮名c", 2), None);
    assert_eq!(hit("a仮称c", 7), None);
    assert_eq!(hit("b仮名c", 0), None);
    assert_eq!(hit("a仮名d", 8), None);
    assert_eq!(
        committed_hit("ac", "a仮名c", Some(("仮名", 1, 1)), 8),
        Some(2)
    );
    assert_eq!(committed_hit("ac", "a仮名c", None, 8), None);
    assert_eq!(committed_hit("ac", "ac", None, 1), Some(1));
}

#[test]
fn seeded_accessible_characters_reject_old_text_and_visual_reordering() {
    let canvas = cairo::ImageSurface::create(cairo::Format::Rgb24, 240, 40).unwrap();
    let ctx = Canvas::new(&canvas).unwrap();
    let layout = layout(&ctx);
    for (value, rtl) in [("abcé", false), ("שלום", true)] {
        layout.set_text(value);
        let mut run = accesskit::Node::new(accesskit::Role::TextRun);
        locate(&mut run, value, &layout, -8, 3);
        assert_eq!(run.bounds().unwrap().x0, -8.);
        assert_eq!(run.character_widths().unwrap().len(), value.chars().count());
        assert_eq!(
            run.text_direction(),
            Some(if rtl {
                accesskit::TextDirection::RightToLeft
            } else {
                accesskit::TextDirection::LeftToRight
            })
        );
    }
    layout.set_text("abcאב");
    for value in ["old", "abcאב"] {
        let mut run = accesskit::Node::new(accesskit::Role::TextRun);
        locate(&mut run, value, &layout, 0, 0);
        assert!(run.bounds().is_none());
    }
}

#[test]
fn seeded_single_run_preserves_caption_pixels_and_declines_clipping() {
    let run = text::Run::opening(16, 0xacead1ff);
    for scale in [1., 1.25, 2.] {
        let image = || cairo::ImageSurface::create(cairo::Format::Rgb24, 800, 96).unwrap();
        let (mut expected, mut drawn) = (image(), image());
        {
            let a = Canvas::new(&expected).unwrap();
            let b = Canvas::new(&drawn).unwrap();
            for c in [&a, &b] {
                c.scale(scale, scale);
            }
            let label = layout(&a);
            label.set_attributes(Some(&run.attributes()));
            let probe = layout(&b);
            probe.set_attributes(Some(&run.attributes()));
            let mut latin = Latin::new(&probe, run).unwrap();
            let narrow = Rect::new(0, 0, 3, 48);
            let wide = Rect::new(0, 0, 399, 48);
            assert!(Latin::new(&probe, text::Run::opening(16, 0xfacede80)).is_none());
            for title in ["A valid title 9", "Checking ffi 44", "AV T 145"] {
                assert!(!latin.draw(&b, narrow, true, title));
                let integral = latin.glyphs.width() % pango::SCALE == 0;
                let reused = latin.draw(&b, wide, false, title);
                assert_eq!(reused, integral);
                if !reused {
                    probe.set_width(wide.w * pango::SCALE);
                    probe.set_text(title);
                    caption(&b, &probe, wide);
                }
                label.set_width(wide.w * pango::SCALE);
                label.set_text(title);
                caption(&a, &label, wide);
            }
        }
        assert!(drawn.data().unwrap()[..] == expected.data().unwrap()[..]);
    }
}
