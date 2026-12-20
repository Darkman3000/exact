//! Date layout uses the scene's epoch-day bounds and the field's own value.
//! An iOS calendar can shorten that interval, for example across a skipped date.

use crate::scene_delta::Text;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct DateLimits {
    pub min: Option<i32>,
    pub max: Option<i32>,
}

pub enum DateWrite<'a> {
    Value(Option<&'a Text>),
    Min(Option<i32>),
    Max(Option<i32>),
}

#[derive(Clone, Copy)]
pub struct DateRequest<'a> {
    pub value: &'a str,
    pub limits: DateLimits,
    pub width: Option<i32>,
}

pub type DateMeasure = dyn Fn(DateRequest<'_>) -> [f32; 3];
