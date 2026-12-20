//! The owner of a windowed list's scroll placement (LLP 1172.002.001).
//!
//! Core keeps one [`Planner`] per mounted list. It decides whether the
//! viewport opens or stays at the list's end, or keeps the first visible
//! surviving key where it was, and holds the outstanding [`Request`]. The
//! scene publishes it with the list's node and that node's generation, which
//! a reused node advances. A host applies a request after layout, at most once
//! per sequence of a node generation, and acknowledges it with the offset it
//! observed. The request stays outstanding until then, so a host that skips,
//! retries or drops a snapshot converges on the same viewport.
//!
//! Offsets are logical points from the start of the host's scroll range, so
//! a host converts them to its content and adjusted insets alone. A directed
//! reveal keeps its own command path and supersedes this one for its turn.
#![no_std]

/// The literal `scroll-start` value of a windowed list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Start {
    #[default]
    Start,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Policy {
    pub start: Start,
    /// `scrollFollowEnd`: stay at the end across edits while the reader is there.
    pub follow_end: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Payload {
    /// Place the viewport at the measured end of the scroll range.
    End,
    /// Move the viewport by `total` less what the host already applied for
    /// `run`. Only the `uniform` part of that total survives a distant rest.
    Delta {
        run: u32,
        total: f64,
        uniform: Option<f64>,
    },
}

/// The outstanding placement of one list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Request {
    /// Strictly increasing within a mount, from 1.
    pub sequence: u32,
    /// The host input epoch core had observed when it issued the row. A host
    /// cancels an `End` from an earlier epoch: a gesture began since.
    pub input_epoch: u32,
    /// A first delivery can follow this gesture's settlement.
    pub gesture: bool,
    pub payload: Payload,
}

/// What a core turn left: the facts end placement depends on, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    pub count: usize,
    /// The rows' total block extent with the list's block padding.
    pub extent: f64,
    pub viewport: f64,
    /// Block start and end padding.
    pub insets: [f64; 2],
    /// Whether every row of the end window has a measured extent. An empty
    /// list is measured.
    pub end_measured: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turn {
    pub geometry: Geometry,
    /// How far the first visible surviving key moved in content coordinates,
    /// estimate corrections included. Zero when no key survived or none moved.
    pub displacement: f64,
    /// Cumulative height of the proven prepend prefix in this run.
    pub uniform: Option<f64>,
    /// The turn revealed a row through the directed command path.
    pub reveal: bool,
}

/// Why a host reported its position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// A drag, its deceleration, a wheel or a key moved the viewport.
    User,
    /// A directed reveal finished.
    Directed,
    /// The host applied a row. An echo never starts a placement.
    Placement,
    /// The host's range changed under a still viewport: an inset, its bounds
    /// or a clamp.
    Layout,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Report {
    /// Advanced by the host when a gesture begins.
    pub epoch: u32,
    pub offset: f64,
    pub maximum: f64,
    /// A gesture or its deceleration is moving the viewport.
    pub live: bool,
    pub origin: Origin,
}

/// A host's answer to one row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ack {
    pub sequence: u32,
    pub epoch: u32,
    /// The run and the total the host has applied for it, after this row.
    pub run: u32,
    pub applied: f64,
    /// For a row, the offset after application or cancellation. For an
    /// epoch notice, the gesture endpoint before placement moves it.
    pub offset: f64,
    /// The host cancelled an end after a new gesture, a reveal or a move
    /// away. For a Delta this cancels the anchor for the whole run. The
    /// applied amount then counts only the prefix, including on a late answer.
    pub cancelled: bool,
}

impl Ack {
    /// A reveal or the reader's movement cancelled this gesture's outstanding end.
    pub fn supersedes_end(self, pending: Option<Request>) -> bool {
        let end = pending.filter(|row| row.payload == Payload::End && self.cancelled);
        end.is_some_and(|row| row.sequence == self.sequence && row.input_epoch == self.epoch)
    }
}

const F_LIVE: u16 = 1 << 0;
const F_TOUCHED: u16 = 1 << 1;
const F_OPENED: u16 = 1 << 2;
const F_PINNED: u16 = 1 << 3;
const F_END_WANTED: u16 = 1 << 4;
const F_RETIRED: u16 = 1 << 5;
const F_PROVEN: u16 = 1 << 6;
const F_END_MEASURED: u16 = 1 << 7;
const F_DEPARTED: u16 = 1 << 8;
const F_HAS_RUN: u16 = 1 << 9;
const F_PENDING_END: u16 = 1 << 10;
const F_PENDING_DELTA: u16 = 1 << 11;
const F_GESTURE: u16 = 1 << 12;

#[derive(Clone, Debug, Default)]
pub struct Planner {
    /// Points per physical pixel: the tolerance of the measured end.
    pixel: f64,
    /// Scene row count and viewport, followed by extent and both insets.
    geom: (u32, f32, f64, [f64; 2]),
    uniform: f64,
    /// `[offset, maximum]`.
    pos: [f64; 2],
    /// Cumulative displacement, consumed displacement and gesture origin.
    run: [f64; 3],
    /// `(sequence, answered, run_id)`.
    seq: (u32, u32, u32),
    /// `(epoch, pending_epoch)`.
    epochs: (u32, u32),
    flags: u16,
    policy: Policy,
}

impl Planner {
    fn has(&self, bit: u16) -> bool {
        self.flags & bit != 0
    }

    fn set(&mut self, bit: u16, on: bool) {
        self.flags = (self.flags & !bit) | (bit & u16::from(on).wrapping_neg());
    }

    pub fn new(policy: Policy, pixel: f64) -> Self {
        Self {
            pixel,
            pos: [f64::NAN; 2],
            policy,
            ..Self::default()
        }
    }

    /// A changed policy samples the old window before an edit. Keep issued
    /// sequences and the host's applied totals until their answers arrive.
    pub fn set_follow_end(&mut self, enabled: bool, gap: Option<f64>) {
        self.policy.follow_end = enabled;
        let pinned = enabled && gap.is_some_and(|d| d <= self.pixel + 1e-6);
        self.set(F_PINNED, pinned);
        self.set(F_END_WANTED, self.has(F_END_WANTED) && pinned);
    }

    pub fn set_pixel(&mut self, pixel: f64) {
        self.pixel = pixel;
    }

    /// The row to publish, until the host acknowledges it.
    pub fn pending(&self) -> Option<Request> {
        let payload = match self.flags & (F_PENDING_END | F_PENDING_DELTA) {
            F_PENDING_END => Payload::End,
            F_PENDING_DELTA => Payload::Delta {
                run: self.seq.2,
                total: self.run[0],
                uniform: self.has(F_PROVEN).then_some(self.uniform),
            },
            _ => return None,
        };
        Some(Request {
            sequence: self.seq.0,
            input_epoch: self.epochs.1,
            gesture: self.has(F_GESTURE),
            payload,
        })
    }

    pub fn pinned(&self) -> bool {
        self.has(F_PINNED)
    }

    /// The gesture moving the list or still waiting for its settled report.
    pub fn gesture_epoch(&self) -> Option<u32> {
        self.has(F_LIVE | F_TOUCHED).then_some(self.epochs.0)
    }

    /// An epoch notice can begin a newer gesture or settle the current one. Each issued
    /// sequence advances the applied total at most once.
    pub fn accepts(&self, ack: &Ack) -> bool {
        !self.has(F_RETIRED)
            && ((ack.sequence == 0 && ack.epoch >= self.epochs.0)
                || (self.seq.1 < ack.sequence && ack.sequence <= self.seq.0))
    }

    /// Whether core should choose the list's window from its end.
    pub fn from_end(&self) -> bool {
        !self.has(F_RETIRED)
            && (self.has(F_PINNED | F_END_WANTED)
                || (self.policy.start == Start::End
                    && (!self.has(F_OPENED) || self.has(F_PENDING_END))))
    }

    /// The displacement published to the host and not yet applied there.
    pub fn unapplied(&self) -> f64 {
        // Revocation cancels only the outstanding part. Never undo a consumed prefix.
        let revoked = self.has(F_DEPARTED) && !self.has(F_PROVEN);
        let active = self.has(F_HAS_RUN) && !revoked;
        active.then_some(self.run[0] - self.run[1]).unwrap_or(0.)
    }

    /// A host offset in core's frame, which already holds every published
    /// displacement.
    pub fn observed(&self, host_offset: f64) -> f64 {
        host_offset + self.unapplied()
    }

    pub fn turn(&mut self, turn: Turn) -> Option<Request> {
        if self.has(F_RETIRED) {
            return None;
        }
        let g = turn.geometry;
        let next = (g.count as u32, g.viewport as f32, g.extent, g.insets);
        let moved = self.geom != next;
        self.geom = next;
        self.set(F_END_MEASURED, g.end_measured);
        if turn.reveal {
            self.flags = (self.flags | F_OPENED)
                & !(F_PINNED | F_PENDING_END | F_PENDING_DELTA | F_HAS_RUN | F_END_WANTED);
            return None;
        }
        // A measured page that fits, even an empty one, needs no report to pin the end.
        if self.policy.follow_end && g.end_measured && g.extent <= g.viewport + self.pixel {
            self.flags |= F_PINNED;
        }
        if !self.has(F_OPENED) {
            let end = self.policy.start == Start::End;
            if g.count == 0 || (end && !g.end_measured) {
                return None;
            }
            self.flags |= F_OPENED | ((self.policy.follow_end && end) as u16 * F_PINNED);
            self.set(F_END_WANTED, end || self.has(F_PINNED));
            return self.publish_end(false);
        }
        let active = self.has(F_HAS_RUN);
        if self.from_end() {
            self.flags |= (moved as u16) * F_END_WANTED;
            if self.gesture_epoch().is_none() {
                return self.publish_end(false);
            }
        }
        let previous = (active && self.has(F_PROVEN)).then_some(self.uniform);
        let departed = active && self.has(F_DEPARTED);
        if turn.uniform == previous && (turn.displacement == 0. || departed) {
            return None;
        }
        if !active {
            self.seq.2 = self.seq.2.wrapping_add(1).max(1);
            self.run[..2].fill(0.);
            self.flags = (self.flags | F_HAS_RUN) & !F_DEPARTED;
        }
        self.set(F_PROVEN, turn.uniform.is_some());
        self.uniform = turn.uniform.unwrap_or(0.);
        let total = self.run[0] + turn.displacement;
        self.run[0] = if departed { self.uniform } else { total };
        self.issue(F_PENDING_DELTA)
    }

    fn depart(&mut self) {
        self.flags |= F_DEPARTED;
        if !self.has(F_PROVEN) {
            self.flags &= !(F_HAS_RUN | F_PENDING_DELTA);
        } else if self.run[0] != self.uniform {
            self.run[0] = self.uniform;
            self.issue(F_PENDING_DELTA);
        }
    }

    pub fn report(&mut self, report: Report) -> Option<Request> {
        if self.has(F_RETIRED) {
            return None;
        }
        self.epochs.0 = self.epochs.0.max(report.epoch);
        let [old, limit] = self.pos;
        self.pos[1] = report.maximum;
        // A range report or placement echo can precede the epoch's raw rest notice.
        if !report.live && self.has(F_TOUCHED) && self.has(F_HAS_RUN) {
            return None;
        }
        if report.live && !self.has(F_LIVE) {
            self.run[2] = report.offset;
        }
        let changed = old.is_finite() && limit.max(old) != report.maximum;
        if report.origin == Origin::Layout && self.has(F_PINNED) && changed {
            self.flags |= F_END_WANTED;
        }
        let directed = report.origin == Origin::Directed;
        if directed || report.origin == Origin::User {
            self.move_to(report.offset, report.live, directed);
        }
        self.pos[0] = report.offset;
        self.publish_end(false)
    }

    fn move_to(&mut self, offset: f64, live: bool, directed: bool) {
        // A pending shrink can move the end past a stationary finger.
        // Compare both in the document that will receive the correction.
        let near = self.pos[1] - offset - self.unapplied().min(0.) <= self.pixel + 1e-6;
        if directed || near || offset != self.pos[0] {
            self.set(F_PINNED, self.policy.follow_end && near);
        }
        if !self.has(F_PINNED) {
            self.flags &= !(F_END_WANTED | F_PENDING_END);
        }
        let far = (offset - self.run[2]).abs() > f64::from(self.geom.1);
        if !live && !directed && far && self.has(F_LIVE) && self.has(F_HAS_RUN) {
            self.depart();
        }
        self.set(F_LIVE, live);
        self.set(F_TOUCHED, self.has(F_TOUCHED) && live);
    }

    /// Record a host's answer. Only the outstanding sequence retires; a late
    /// answer still records what the host applied for its run, and one older
    /// than an answer already recorded changes nothing. Sequence 0 reports the
    /// input epoch: a newer one begins a gesture, the same one ends it.
    pub fn acknowledge(&mut self, ack: Ack) -> Option<Request> {
        if !self.accepts(&ack) {
            return None;
        }
        if ack.sequence == 0 {
            let live = ack.epoch > self.epochs.0;
            if live {
                self.run[2] = ack.offset;
            } else if self.has(F_HAS_RUN) && self.has(F_TOUCHED) {
                self.move_to(ack.offset, false, false);
                self.pos[0] = ack.offset;
            }
            self.set(F_LIVE, live);
            self.flags |= (live as u16) * F_TOUCHED;
            self.epochs.0 = ack.epoch;
            return self.publish_end(false);
        }
        self.epochs.0 = self.epochs.0.max(ack.epoch);
        self.seq.1 = ack.sequence;
        let pending = self.pending();
        let revealed = ack.supersedes_end(pending);
        let same = self.has(F_HAS_RUN) && self.seq.2 == ack.run;
        if !ack.cancelled || revealed || same {
            self.pos[0] = ack.offset;
        }
        if same {
            self.run[2] += ack.applied - self.run[1];
            self.run[1] = ack.applied;
            if ack.cancelled && ack.sequence < self.seq.0 {
                self.depart();
            }
        }
        let row = pending.filter(|row| row.sequence == ack.sequence)?;
        self.flags &= !(F_PENDING_END | F_PENDING_DELTA);
        if let Payload::Delta { total, .. } = row.payload {
            // Only the current row can retire a total echoed at scene precision.
            let paid = ack.applied == total || ack.applied == f64::from(total as f32);
            if ack.cancelled || (same && paid) {
                self.flags &= !F_HAS_RUN;
            }
        } else if revealed {
            self.flags &= !(F_PINNED | F_END_WANTED);
        } else if ack.cancelled && self.has(F_PINNED) {
            self.flags |= F_END_WANTED;
            return self.publish_end(false);
        }
        None
    }

    /// The list unmounted: retire its identity and every outstanding request.
    pub fn retire(&mut self) {
        self.flags = F_RETIRED;
    }

    pub fn measured_end_wanted(&self) -> bool {
        self.has(F_END_WANTED) && self.has(F_END_MEASURED)
    }

    /// A host resolving a reveal can take the measured end early and defer it locally.
    pub fn publish_end(&mut self, allow_live: bool) -> Option<Request> {
        if !self.measured_end_wanted() || (self.has(F_LIVE) && !allow_live) {
            return None;
        }
        self.flags &= !(F_END_WANTED | F_HAS_RUN);
        self.issue(F_PENDING_END)
    }

    fn issue(&mut self, kind: u16) -> Option<Request> {
        self.seq.0 += 1;
        self.epochs.1 = self.epochs.0;
        self.set(F_GESTURE, kind == F_PENDING_DELTA && self.has(F_LIVE));
        self.flags = (self.flags & !(F_PENDING_END | F_PENDING_DELTA)) | kind;
        self.pending()
    }
}
