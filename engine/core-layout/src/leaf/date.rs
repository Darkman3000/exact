//! A date edit uses the text leaf's transaction and undo record. Keep the
//! field value even if the calendar will display a day inside new bounds.
use super::*;
use exact_core::{
    layout_seam::{DateLimits, DateRequest, DateWrite},
    scene_delta::Text,
};

#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct Day {
    value: Option<Text>,
    limits: DateLimits,
}

impl Day {
    pub(super) fn read<R>(&self, width: Option<i32>, f: impl FnOnce(DateRequest<'_>) -> R) -> R {
        let send = |value: &str| {
            f(DateRequest {
                value,
                limits: self.limits,
                width,
            })
        };
        match &self.value {
            Some(text) => text.with_str(send),
            None => send(""),
        }
    }

    fn written(&self, write: DateWrite<'_>) -> Option<DriverText> {
        let mut day = self.clone();
        match write {
            DateWrite::Value(value) => day.value = value.cloned(),
            DateWrite::Min(min) => day.limits.min = min,
            DateWrite::Max(max) => day.limits.max = max,
        }
        if day == *self {
            None
        } else if day == Self::default() {
            Some(DriverText::Empty)
        } else {
            Some(DriverText::Date(Rc::new(day)))
        }
    }
}

impl core::fmt::Debug for Day {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        self.read(None, |day| {
            f.debug_tuple("Day")
                .field(&day.value)
                .field(&day.limits)
                .finish()
        })
    }
}

impl crate::CoreLayoutDriver {
    pub(crate) fn write_date(
        &mut self,
        id: SlotId,
        part: DateWrite<'_>,
    ) -> Result<bool, CoreFault> {
        let next = self
            .nodes
            .find(&crate::slot_key(id))
            .filter(|meta| meta.kind == LayoutKind::Date)
            .and_then(|meta| match &meta.text {
                DriverText::Date(day) => day.written(part),
                _ => Day::default().written(part),
            });
        match next {
            None => Ok(false),
            Some(text) => {
                self.apply_text_leaf(id, text, false)?;
                Ok(true)
            }
        }
    }
}
