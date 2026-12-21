//! One XInput slot for player zero. A physical and a virtual copy must never
//! drive the same action twice.
use super::{Duration, Pad, Session, World};
use exact_game_core::Player;
use exact_game_session::{GamepadAxis::*, GamepadButton::*};
use windows_sys::Win32::UI::Input::XboxController::*;

impl World {
    pub(crate) fn enable_gamepad(&mut self) {
        if self.script.is_none()
            && self
                .session
                .device_bindings()
                .is_some_and(|b| b.wants_gamepad(Player(0)))
        {
            self.pad = Some(Source {
                read,
                next: Some(Duration::ZERO),
                active: None,
                blocked: 0,
            });
        }
    }
}

#[allow(unsafe_code)]
fn read(index: u32) -> Option<XINPUT_GAMEPAD> {
    let mut state = XINPUT_STATE::default();
    // SAFETY: the call writes one live state and retains no pointer.
    (unsafe { XInputGetState(index, &mut state) } == 0).then_some(state.Gamepad)
}

pub(super) struct Source {
    read: fn(u32) -> Option<XINPUT_GAMEPAD>,
    next: Option<Duration>,
    active: Option<(u32, XINPUT_GAMEPAD)>,
    blocked: u16,
}

impl Source {
    pub(super) fn timeout(&self, now: Duration, wait: Duration) -> Duration {
        self.next
            .map_or(wait, |at| wait.min(at.saturating_sub(now)))
    }

    pub(super) fn focus(&mut self, focused: bool, session: &mut Session) -> Result<(), String> {
        self.next = focused.then_some(Duration::ZERO);
        if !focused {
            self.leave(session)?;
        }
        Ok(())
    }

    fn leave(&mut self, session: &mut Session) -> Result<(), String> {
        if let Some((index, old)) = self.active.take() {
            self.blocked |= old.wButtons;
            session.host_pad(index, Pad::Left)?;
        }
        Ok(())
    }

    pub(super) fn poll(&mut self, now: Duration, session: &mut Session) -> Result<bool, String> {
        if self.next.is_none_or(|at| at > now) {
            return Ok(false);
        }
        self.next = Some(now + Duration::from_millis(8));
        let (index, old, mut sample) = if let Some((index, old)) = self.active {
            let Some(sample) = (self.read)(index) else {
                self.leave(session)?;
                return Ok(true);
            };
            (index, old, sample)
        } else {
            let Some((index, sample)) =
                (0..XUSER_MAX_COUNT).find_map(|i| (self.read)(i).map(|s| (i, s)))
            else {
                self.next = Some(now + Duration::from_millis(500));
                return Ok(false);
            };
            session.host_pad(index, Pad::Joined(Player(0)))?;
            (index, XINPUT_GAMEPAD::default(), sample)
        };
        // A press spanning a focus or connection break needs a release first.
        self.blocked &= sample.wButtons;
        sample.wButtons &= !self.blocked;
        self.active = Some((index, sample));
        let mut changed = false;
        changes(old, sample, |event| {
            changed = true;
            session.host_pad(index, event)?;
            Ok(())
        })?;
        Ok(changed)
    }
}

fn changes(
    old: XINPUT_GAMEPAD,
    new: XINPUT_GAMEPAD,
    mut send: impl FnMut(Pad) -> Result<(), String>,
) -> Result<(), String> {
    // Both XInput and the session use positive Y for up.
    for (axis, before, after) in [
        (LeftX, old.sThumbLX, new.sThumbLX),
        (LeftY, old.sThumbLY, new.sThumbLY),
    ] {
        if before != after {
            send(Pad::Axis(
                axis,
                f32::from(after) / if after < 0 { 32768.0 } else { 32767.0 },
            ))?;
        }
    }
    for (button, bit) in [(South, XINPUT_GAMEPAD_A), (East, XINPUT_GAMEPAD_B)] {
        if (old.wButtons ^ new.wButtons) & bit != 0 {
            send(Pad::Button(button, new.wButtons & bit != 0))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
