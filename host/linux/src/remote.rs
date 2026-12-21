//! A D-pad's focus search (LLP 1115.001.003 D3, D4). A device with no pointer moves the
//! focus with its arrows, by the rules of Android's `FocusFinder`
//! (`frameworks/base/core/java/android/view/FocusFinder.java`).

use crate::frame::Rect;

/// The way an arrow moves the focus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Clone, Copy)]
struct Distance {
    in_beam: bool,
    beyond: bool,
    gap: f32,
    reach: f32,
    weighted: f32,
}

/// Of `candidates`, the one the focus moves to from `from` in `d`.
pub fn nearest(
    d: Direction,
    from: Rect,
    candidates: impl IntoIterator<Item = (u32, Rect)>,
) -> Option<u32> {
    // Project each box onto the direction of travel and its perpendicular.
    // Reflect after conversion so even large screen coordinates round as before.
    let edges = |r: Rect| {
        let (x, y) = (r.x as f32, r.y as f32);
        let (right, bottom) = ((r.x + r.w) as f32, (r.y + r.h) as f32);
        match d {
            Direction::Right => (x, right, y, bottom),
            Direction::Left => (-right, -x, y, bottom),
            Direction::Down => (y, bottom, x, right),
            Direction::Up => (-bottom, -y, x, right),
        }
    };
    let (start, end, low, high) = edges(from);
    // In a row the beam always wins. In a column a nearer diagonal can win.
    let across = matches!(d, Direction::Left | Direction::Right);
    let beats = |a: Distance, b: Distance| {
        a.in_beam && !b.in_beam && (across || !b.beyond || a.gap < b.reach)
    };
    let mut best = None;
    for (id, rect) in candidates {
        let (near, far, lo, hi) = edges(rect);
        if far <= end || (near <= start && near < end) {
            continue;
        }
        let gap = (near - end).max(0.);
        let cross = (low + high) / 2. - (lo + hi) / 2.;
        let a = Distance {
            in_beam: hi > low && lo < high,
            beyond: near >= end,
            gap,
            reach: (far - end).max(1.),
            weighted: 13. * gap * gap + cross * cross,
        };
        if best.is_none_or(|(_, b)| beats(a, b) || (!beats(b, a) && a.weighted < b.weighted)) {
            best = Some((id, a));
        }
    }
    best.map(|(id, _)| id)
}
