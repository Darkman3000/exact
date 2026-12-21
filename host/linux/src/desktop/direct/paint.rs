use super::*;
use cairo::Context as Canvas;
use exact_core_plan::lists::program::Snapshot;
use pangocairo::functions::{create_layout, show_layout};

fn color(ctx: &Canvas, rgba: u32) {
    let [r, g, b, a] = rgba.to_be_bytes().map(|s| f64::from(s) / 255.);
    ctx.set_source_rgba(r, g, b, a);
}
fn path(ctx: &Canvas, r: Rect) {
    ctx.rectangle(r.x as f64, r.y as f64, r.w as f64, r.h as f64);
}
fn fill(ctx: &Canvas, r: Rect, rgba: u32) -> Result<(), String> {
    color(ctx, rgba);
    path(ctx, r);
    ctx.fill().map_err(|e| e.to_string())
}
fn ring(ctx: &Canvas, r: Rect) -> Result<(), String> {
    color(ctx, 0x3182eaff);
    ctx.set_line_width(2.);
    path(ctx, Rect::new(r.x + 1, r.y + 1, r.w - 2, r.h - 2));
    ctx.stroke().map_err(|e| e.to_string())
}
fn layout(ctx: &Canvas) -> pango::Layout {
    let layout = create_layout(ctx);
    layout.set_font_description(Some(&pango::FontDescription::from_string("Sans 10")));
    layout.set_ellipsize(pango::EllipsizeMode::End);
    layout
}
fn caption(ctx: &Canvas, layout: &pango::Layout, r: Rect) {
    let (_, logical) = layout.pixel_extents();
    let x = r.x + (r.w - logical.width()).div_euclid(2) - logical.x();
    let y = r.y + (r.h - logical.height()).div_euclid(2) - logical.y();
    color(ctx, 0x202020ff);
    ctx.move_to(x as f64, y as f64);
    show_layout(ctx, layout);
}

pub(super) struct Field {
    layout: pango::Layout,
    x: i32,
    y: i32,
}

// Pango identifies a cluster by its byte index and a trailing character count.
fn cursor_byte(value: &str, index: i32, trailing: i32) -> Option<usize> {
    let mut tail = value.get(usize::try_from(index).ok()?..)?.chars();
    for _ in 0..usize::try_from(trailing).ok()? {
        tail.next()?;
    }
    Some(value.len() - tail.as_str().len())
}

// A provisional span replaces the original selection only on screen.
// Hits inside it collapse to the start. Its trailing edge maps to the end.
fn committed_hit(
    value: &str,
    displayed: &str,
    mark: Option<(&str, usize, usize)>,
    i: usize,
) -> Option<usize> {
    if !displayed.is_char_boundary(i) {
        return None;
    }
    if displayed == value {
        return Some(i);
    }
    let (text, left, right) = mark?;
    if displayed.strip_prefix(&value[..left])?.strip_prefix(text)? != &value[right..] {
        return None;
    }
    let end = left + text.len();
    Some(if i < end {
        i.min(left)
    } else {
        right + (i - end)
    })
}

// Walk the shaped line once in visual order. A single accessible run
// can describe either direction, but cannot describe a direction change.
fn locate(run: &mut accesskit::Node, value: &str, layout: &pango::Layout, x: i32, y: i32) {
    use accesskit::TextDirection;
    if value.is_empty() || layout.text().as_str() != value {
        return;
    }
    let rtl = layout.direction(0) == pango::Direction::Rtl;
    let (_, r) = layout.extents();
    let px = |i: i32| f64::from(i) / f64::from(pango::SCALE);
    let x0 = f64::from(x) + px(r.x());
    let y0 = f64::from(y) + px(r.y());
    let mut positions = Vec::with_capacity(run.character_lengths().len());
    let mut widths = Vec::with_capacity(run.character_lengths().len());
    let mut bytes = value.char_indices();
    let mut iter = layout.iter();
    loop {
        let next = if rtl { bytes.next_back() } else { bytes.next() };
        if next.map(|(i, _)| i) != Some(iter.index() as usize) {
            return;
        }
        let b = iter.char_extents();
        let left = px(b.x()) - px(r.x());
        let width = px(b.width());
        let offset = if rtl {
            px(r.width()) - left - width
        } else {
            left
        };
        positions.push(offset as f32);
        widths.push(width as f32);
        if !iter.next_char() {
            break;
        }
    }
    if bytes.next().is_some() {
        return;
    }
    if rtl {
        positions.reverse();
        widths.reverse();
    }
    run.set_bounds(accesskit::Rect::new(
        x0,
        y0,
        x0 + px(r.width()),
        y0 + px(r.height()),
    ));
    run.set_text_direction(if rtl {
        TextDirection::RightToLeft
    } else {
        TextDirection::LeftToRight
    });
    run.set_character_positions(positions);
    run.set_character_widths(widths);
}

impl Model {
    pub(super) fn locate_text(&self, target: Target, value: &str, run: &mut accesskit::Node) {
        if let Some(field) = self.fields.borrow().get(&target) {
            locate(run, value, &field.layout, field.x, field.y);
        }
    }
}

impl Field {
    fn hit(&self, editor: &Editor, x: f32) -> Option<usize> {
        let line = self.layout.line_readonly(0)?;
        let pos = line.x_to_index(((x - self.x as f32) * pango::SCALE as f32).round() as i32);
        let displayed = self.layout.text();
        let i = cursor_byte(&displayed, pos.index(), pos.trailing())?;
        let span = editor.mark.as_ref().map(|m| {
            (
                m.text.as_str(),
                editor.cursor.min(editor.anchor),
                editor.cursor.max(editor.anchor),
            )
        });
        committed_hit(&editor.value, &displayed, span, i)
    }
}

impl Model {
    pub fn point_field(&mut self, x: f32, extend: bool) {
        let Some(e) = self.editor.as_mut() else {
            return;
        };
        if self.held != Some(Hit::Control(e.target)) {
            return;
        }
        let hit = self
            .fields
            .borrow()
            .get(&e.target)
            .and_then(|field| field.hit(e, x));
        self.dirty |= e.cancel_mark();
        if let Some(i) = hit {
            self.dirty |= i != e.cursor || (!extend && i != e.anchor);
            e.cursor = i;
            if !extend {
                e.anchor = i;
            }
        }
    }

    fn draw_field(
        &self,
        ctx: &Canvas,
        c: &Control,
        r: Rect,
        label: pango::Layout,
    ) -> Result<(), String> {
        let editor = self.editor.as_ref().filter(|e| e.target == c.target);
        label.set_single_paragraph_mode(true);
        let (cursor, anchor, visible) = match editor {
            Some(e) => e.layout_text(&label),
            None => {
                label.set_text(&c.title);
                (0, 0, false)
            }
        };
        let (_, logical) = label.pixel_extents();
        let mut x = r.x + 8;
        let y = r.y + (r.h - logical.height()).div_euclid(2) - logical.y();
        if let Some(e) = editor {
            let at = label.cursor_pos(cursor as i32).0.x() / pango::SCALE;
            let width = (r.w - 18).max(0);
            let end = (logical.width() - width).max(0);
            let scroll = e
                .scroll
                .get()
                .min(end)
                .clamp((at - width).max(0), at.max(0));
            e.scroll.set(scroll);
            x -= scroll;
            if anchor != cursor {
                if let Some(line) = label.line_readonly(0) {
                    let a = anchor.min(cursor) as i32;
                    let b = anchor.max(cursor) as i32;
                    for range in line.x_ranges(a, b).chunks_exact(2) {
                        let left = range[0] / pango::SCALE;
                        let right = range[1] / pango::SCALE;
                        fill(
                            ctx,
                            Rect::new(x + left, y, right - left, logical.height()),
                            0xb5d8ffff,
                        )?;
                    }
                }
            }
            let caret = Rect::new(x + at, y, 1, logical.height());
            e.caret.set(caret);
            if visible {
                fill(ctx, caret, 0x202020ff)?;
            }
        }
        color(ctx, 0x202020ff);
        ctx.move_to(x as f64, y as f64);
        show_layout(ctx, &label);
        self.fields.borrow_mut().insert(
            c.target,
            Field {
                layout: label,
                x,
                y,
            },
        );
        Ok(())
    }
}

// Compiled row backgrounds and selection colors are opaque. At fractional
// scales a shared edge can still blend with the previous buffer contents.
fn covers(view: Rect, scale: u32, clip: Rect, top: i32, height: i32, count: usize) -> bool {
    scale % ONE == 0
        && clip == view
        && top >= 0
        && height > 0
        && (top as usize + view.h as usize) <= count.saturating_mul(height as usize)
}

pub(super) struct Slot {
    layout: pango::Layout,
    run: text::Run,
    title: String,
}
impl Model {
    fn rows(&self, ctx: &Canvas, c: &Control, r: Rect, data: &Snapshot) -> Result<(), String> {
        let Some(run) = self
            .frame
            .controls
            .iter()
            .find(|c| c.kind == Kind::Pressable)
            .and_then(|c| c.runs.first())
            .map(|r| r.whole())
        else {
            return Err("no label for the row template".into());
        };
        let h = data.height;
        let top = self.top(c.target);
        let mut slots = self.labels.borrow_mut();
        let count = ((r.h + h - 1) / h + 1) as usize;
        slots.resize_with(count, || None);
        let first = (top / h) as usize;
        let last = (((top + r.h + h - 1) / h) as usize).min(data.rows.len());
        for i in first..last {
            let row = Rect::new(r.x, r.y + i as i32 * h - top, r.w, h);
            fill(ctx, row, data.fill(i))?;
            let item = &data.rows[i];
            let slot = slots[i % count].get_or_insert_with(|| {
                let layout = layout(ctx);
                layout.set_attributes(Some(&run.attributes()));
                Slot {
                    layout,
                    run,
                    title: String::new(),
                }
            });
            if slot.run != run {
                slot.layout.set_attributes(Some(&run.attributes()));
                slot.run = run;
            }
            if slot.title != item.caption {
                slot.layout.set_text(&item.caption);
                slot.title.clone_from(&item.caption);
            }
            slot.layout.set_width(r.w.saturating_mul(pango::SCALE));
            caption(ctx, &slot.layout, row);
            if self.keyboard_focus && self.focused == Some(Hit::Row(c.target, i)) {
                ring(ctx, row)?;
            }
        }
        Ok(())
    }
    fn covered(&self) -> bool {
        let [p] = self.placed.as_slice() else {
            return false;
        };
        let c = &self.frame.controls[p.index];
        let Some(data) = c.port.as_ref().and_then(|port| port.program.as_ref()) else {
            return false;
        };
        let (w, h) = self.viewport;
        p.rect == p.clip
            && covers(
                Rect::new(0, 0, w as i32, h as i32),
                self.scale,
                p.clip,
                self.top(c.target),
                data.height,
                data.rows.len(),
            )
    }
    fn base(&self, ctx: &Canvas) -> Result<(), String> {
        let (w, h) = self.frame.size;
        let data = match &self.ground {
            Some(Background::Pixels(p)) if p.len() == 4 => {
                let rgb = u32::from_ne_bytes(p[..].try_into().unwrap());
                color(ctx, rgb << 8 | 255);
                return ctx.paint().map_err(|e| e.to_string());
            }
            Some(Background::Pixels(p)) => p.clone(),
            Some(Background::Fills(f)) => {
                let mut dest = crate::Frame::new(w, h, 0xffffffff);
                for q in f {
                    q.rasterize(&mut dest);
                }
                dest.pixels.iter().flat_map(|p| p.to_ne_bytes()).collect()
            }
            None => {
                color(ctx, 0xffffffff);
                return ctx.paint().map_err(|e| e.to_string());
            }
        };
        if data.len() != (w as usize) * (h as usize) * 4 {
            return Err("ground size mismatch".into());
        }
        let image = cairo::ImageSurface::create_for_data(
            data,
            cairo::Format::Rgb24,
            w as i32,
            h as i32,
            w as i32 * 4,
        )
        .map_err(|e| e.to_string())?;
        ctx.set_source_surface(image, 0., 0.)
            .map_err(|e| e.to_string())?;
        ctx.paint().map_err(|e| e.to_string())
    }
    fn draw(&self, ctx: &Canvas) -> Result<(), String> {
        if let Some(first) = &self.first {
            color(ctx, 0xffffffff);
            ctx.paint().map_err(|e| e.to_string())?;
            let w = self.viewport.0 as i32;
            let h = first.table.height;
            let label = layout(ctx);
            let attrs = text::Run::opening(first.size, first.ink).attributes();
            label.set_width(w.saturating_mul(pango::SCALE));
            label.set_attributes(Some(&attrs));
            for (i, item) in first.table.rows.iter().enumerate() {
                let y = i as i32 * h;
                if y >= self.viewport.1 as i32 {
                    break;
                }
                let r = Rect::new(0, y, w, h);
                fill(ctx, r, first.table.fill(i))?;
                label.set_text(&item.caption);
                caption(ctx, &label, r);
            }
            let h = self.viewport.1 as i32;
            let total = first.table.rows.len() as i32 * first.table.height;
            if total > h && h > 1 && w >= 5 {
                let thumb = (i64::from(h) * i64::from(h) / i64::from(total))
                    .max(40)
                    .min(i64::from(h - 1)) as i32;
                fill(ctx, Rect::new(w - 5, 0, 5, h), 0x202734ff)?;
                fill(ctx, Rect::new(w - 5, 0, 5, thumb), 0x787d86ff)?;
            }
            return ctx.status().map_err(|e| e.to_string());
        }
        let covered = self.covered();
        if !covered {
            self.base(ctx)?;
        }
        self.fields.borrow_mut().clear();
        for p in &self.placed {
            if p.clip.w <= 0 || p.clip.h <= 0 {
                continue;
            }
            let c = &self.frame.controls[p.index];
            let r = p.rect;
            ctx.save().map_err(|e| e.to_string())?;
            path(ctx, p.clip);
            ctx.clip();
            if let Some(bg) = c.background.filter(|_| !covered) {
                fill(
                    ctx,
                    r,
                    c.palette.pick([bg.background_light, bg.background_dark]),
                )?;
            } else if c.kind == Kind::Field || c.kind == Kind::Button {
                fill(ctx, r, 0xb2b2b2ff)?;
                fill(
                    ctx,
                    Rect::new(r.x + 1, r.y + 1, r.w - 2, r.h - 2),
                    if c.kind == Kind::Field {
                        0xffffffff
                    } else {
                        0xf2f2f2ff
                    },
                )?;
            }
            if let Some(program) = c.port.as_ref().and_then(|port| port.program.as_ref()) {
                self.rows(ctx, c, r, program)?;
            } else if !c.title.is_empty() || c.kind == Kind::Field {
                let label = layout(ctx);
                label.set_attributes(Some(&text::attrs(c)));
                if c.kind == Kind::Field {
                    self.draw_field(ctx, c, r, label)?;
                } else {
                    label.set_width(r.w.saturating_mul(pango::SCALE));
                    label.set_text(&c.title);
                    caption(ctx, &label, r);
                }
            }
            if self.focused == Some(Hit::Control(c.target)) {
                ring(ctx, r)?;
            }
            ctx.restore().map_err(|e| e.to_string())?;
        }
        for p in &self.placed {
            if let Some(thumb) = self.thumb_rect(p) {
                let track = Rect::new(thumb.x, p.rect.y, thumb.w, p.rect.h);
                fill(ctx, track.intersect(p.clip), 0x202734ff)?;
                fill(ctx, thumb.intersect(p.clip), 0x787d86ff)?;
            }
        }
        ctx.status().map_err(|e| e.to_string())
    }
    pub fn write(&self, page: &mut [u8]) -> Result<(), String> {
        let (w, h) = self.physical()?;
        if page.len() != (w as usize) * (h as usize) * 4 {
            return Err("buffer size mismatch".into());
        }
        // SAFETY: the image and canvas stay local and drop before commit. Cached
        // Pango layouts retain text and font data only.
        let surface = unsafe {
            cairo::ImageSurface::create_for_data_unsafe(
                page.as_mut_ptr(),
                cairo::Format::Rgb24,
                w as i32,
                h as i32,
                w as i32 * 4,
            )
        }
        .map_err(|e| e.to_string())?;
        let ctx = Canvas::new(&surface).map_err(|e| e.to_string())?;
        ctx.scale(
            w as f64 / self.viewport.0 as f64,
            h as f64 / self.viewport.1 as f64,
        );
        self.draw(&ctx)?;
        surface.flush();
        Ok(())
    }
}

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
