//! One immutable generation per session. A leaf retains its generation across yields and rollback.
use super::{point_units, Measurement};
use crate::CoreFault;
use alloc::{boxed::Box, collections::BTreeMap, rc::Rc, string::String};
use core::cell::RefCell;

#[cfg(exact_date_metrics)]
use super::{DateLimits, DateMeasure, DateRequest};

#[derive(Clone, Copy)]
pub struct ButtonRequest<'a> {
    pub configuration: [u32; 2],
    pub title: &'a str,
    pub symbol: [i32; 2],
    /// In layout units. None asks for max-content, zero for min-content.
    pub width: Option<i32>,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Face {
    Button([u32; 2], [i32; 2]),
    #[cfg(exact_date_metrics)]
    Date(DateLimits),
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    face: Face,
    width: Option<i32>,
    title: String,
}

type Measure = dyn Fn(ButtonRequest<'_>) -> [f32; 3];

type Symbol = dyn Fn(&str) -> Option<(f32, f32)>;

pub struct ButtonMetrics {
    symbol: Box<Symbol>,
    pub generation: u64,
    measure: Box<Measure>,
    #[cfg(exact_date_metrics)]
    date: Option<Box<DateMeasure>>,
    cache: RefCell<BTreeMap<Key, Measurement>>,
}

impl ButtonMetrics {
    pub fn new(
        generation: u64,
        measure: impl Fn(ButtonRequest<'_>) -> [f32; 3] + 'static,
    ) -> Rc<Self> {
        Self::with_symbols(generation, measure, |_| None)
    }

    pub fn with_symbols(
        generation: u64,
        measure: impl Fn(ButtonRequest<'_>) -> [f32; 3] + 'static,
        symbol: impl Fn(&str) -> Option<(f32, f32)> + 'static,
    ) -> Rc<Self> {
        Self::with_controls(
            generation,
            measure,
            symbol,
            #[cfg(exact_date_metrics)]
            None,
        )
    }

    pub fn with_controls(
        generation: u64,
        measure: impl Fn(ButtonRequest<'_>) -> [f32; 3] + 'static,
        symbol: impl Fn(&str) -> Option<(f32, f32)> + 'static,
        #[cfg(exact_date_metrics)] date: Option<Box<DateMeasure>>,
    ) -> Rc<Self> {
        Rc::new(Self {
            symbol: Box::new(symbol),
            generation,
            measure: Box::new(measure),
            #[cfg(exact_date_metrics)]
            date,
            cache: Default::default(),
        })
    }

    pub fn symbol_size(&self, source: &str) -> Option<(f32, f32)> {
        (self.symbol)(source.strip_prefix("symbol:")?)
    }

    pub fn button_receipt(&self, request: ButtonRequest<'_>) -> Result<Measurement, CoreFault> {
        self.receipt(
            Face::Button(request.configuration, request.symbol),
            request.title,
            request.width,
            || (self.measure)(request),
        )
    }

    #[cfg(exact_date_metrics)]
    pub fn measures_dates(&self) -> bool {
        self.date.is_some()
    }

    #[cfg(exact_date_metrics)]
    pub fn date_receipt(&self, request: DateRequest<'_>) -> Result<Measurement, CoreFault> {
        let measure = self.date.as_ref().ok_or(CoreFault::OutOfBounds)?;
        self.receipt(
            Face::Date(request.limits),
            request.value,
            request.width,
            || measure(request),
        )
    }

    fn receipt(
        &self,
        face: Face,
        title: &str,
        width: Option<i32>,
        measure: impl FnOnce() -> [f32; 3],
    ) -> Result<Measurement, CoreFault> {
        let key = (title.len() <= 4096).then(|| Key {
            face,
            title: title.into(),
            width,
        });
        if let Some(hit) = key
            .as_ref()
            .and_then(|k| self.cache.borrow().get(k).copied())
        {
            return Ok(hit);
        }
        let [width, height, baseline] = measure();
        let receipt = Measurement {
            width: point_units(width)?,
            height: point_units(height)?,
            baseline: point_units(baseline)?,
        };
        if receipt.baseline > receipt.height {
            return Err(CoreFault::OutOfBounds);
        }
        // Keep transient labels from retaining an unbounded history of a live list.
        if let Some(key) = key {
            let mut cache = self.cache.borrow_mut();
            if cache.len() >= 256 {
                cache.clear();
            }
            cache.insert(key, receipt);
        }
        Ok(receipt)
    }
}
