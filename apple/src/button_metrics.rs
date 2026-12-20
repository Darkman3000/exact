//! The UI lends no control to layout. Ownership of one immutable Core Text snapshot
//! moves through the worker mailbox, then to the leaves of a single session.
use super::{c_void, CoreEngine, Metrics, SessionState, Verdict};
#[cfg(all(exact_core_no_std, exact_date_metrics))]
use alloc::boxed::Box;
#[cfg(exact_core_no_std)]
use alloc::format;
use exact_core::layout_seam::ButtonMetrics;

#[cfg(not(exact_date_metrics))]
use alloc::rc::Rc as Shared;
#[cfg(exact_date_metrics)]
use alloc::sync::Arc as Shared;

#[cfg(exact_date_metrics)]
pub type MeasureDate = unsafe extern "C" fn(
    *mut c_void,
    *const u8,
    usize,
    exact_scene::FormControl,
    i32,
    *mut Metrics,
);

/// A date's title must use the locale and zone that produced its bounds.
#[cfg(exact_date_metrics)]
#[derive(Default, Clone)]
pub struct Calendar(Option<Shared<Snapshot>>);

#[cfg(exact_date_metrics)]
impl Calendar {
    /// Borrowed until the next environment change or frame take on this session.
    pub fn context(&self) -> *mut c_void {
        self.0.as_ref().map_or(core::ptr::null_mut(), |s| s.context)
    }
}

fn reply(measure: impl FnOnce(&mut Metrics)) -> [f32; 3] {
    let mut answer = Metrics {
        width: f32::NAN,
        height: f32::NAN,
        baseline: f32::NAN,
    };
    measure(&mut answer);
    [answer.width, answer.height, answer.baseline]
}

pub type Measure =
    unsafe extern "C" fn(*mut c_void, u32, u32, *const u8, usize, i32, i32, i32, *mut Metrics);

pub type Symbol = unsafe extern "C" fn(*mut c_void, *const u8, usize, *mut Metrics);

pub struct Snapshot {
    symbol: Option<Symbol>,
    generation: u64,
    context: *mut c_void,
    measure: Measure,
    #[cfg(exact_date_metrics)]
    date: MeasureDate,
    release: unsafe extern "C" fn(*mut c_void),
}

// SAFETY: take requires immutable, worker-safe storage and callbacks. No UIKit
// object is retained by the context, including when a queued update is discarded.
unsafe impl Send for Snapshot {}

// SAFETY: Date products let the main thread read the immutable calendar while
// the worker measures with it. The last shared owner releases the context.
#[cfg(exact_date_metrics)]
unsafe impl Sync for Snapshot {}

impl Drop for Snapshot {
    fn drop(&mut self) {
        unsafe { (self.release)(self.context) }
    }
}

impl Snapshot {
    /// # Safety
    /// context transfers once. Measurement and release must be safe on the receiving
    /// thread. For Date, the immutable context also permits concurrent reads from
    /// the main thread and can be released on either thread.
    pub unsafe fn take(
        generation: u64,
        context: *mut c_void,
        measure: Measure,
        symbol: Option<Symbol>,
        #[cfg(exact_date_metrics)] date: MeasureDate,
        release: unsafe extern "C" fn(*mut c_void),
    ) -> Self {
        Self {
            generation,
            context,
            measure,
            symbol,
            #[cfg(exact_date_metrics)]
            date,
            release,
        }
    }

    pub fn install(
        self,
        engine: &mut CoreEngine,
        #[cfg(exact_date_metrics)] calendar: &mut Calendar,
    ) -> Verdict {
        let owner = Shared::new(self);
        let symbols = owner.clone();
        #[cfg(exact_date_metrics)]
        let (dates, offered) = (owner.clone(), owner.clone());
        let verdict = engine.set_button_metrics(ButtonMetrics::with_controls(
            owner.generation,
            move |request| {
                let [style, size] = request.configuration;
                let [width, height] = request.symbol;
                // Both callbacks finish before the borrowed text or output can be released.
                reply(|output| unsafe {
                    (owner.measure)(
                        owner.context,
                        style,
                        size,
                        request.title.as_ptr(),
                        request.title.len(),
                        width,
                        height,
                        request.width.unwrap_or(-1),
                        output,
                    )
                })
            },
            move |role| {
                let symbol = symbols.symbol?;
                let [w, h, _] = reply(|output| unsafe {
                    symbol(symbols.context, role.as_ptr(), role.len(), output)
                });
                (w > 0. && h > 0.).then_some((w, h))
            },
            #[cfg(exact_date_metrics)]
            Some(Box::new(move |request| {
                let limits = exact_scene::FormControl::temporal_bounds(
                    0,
                    request.limits.min.map(|d| d as f32),
                    request.limits.max.map(|d| d as f32),
                );
                reply(|output| unsafe {
                    (dates.date)(
                        dates.context,
                        request.value.as_ptr(),
                        request.value.len(),
                        limits,
                        request.width.unwrap_or(-1),
                        output,
                    )
                })
            })),
        ));
        #[cfg(exact_date_metrics)]
        if matches!(verdict, Verdict::Accepted) {
            calendar.0 = Some(offered);
        }
        verdict
    }
}

/// # Safety
/// raw is an exclusive direct Core session. The context transfers as in Snapshot::take.
#[no_mangle]
pub unsafe extern "C" fn exact_session_button_metrics(
    raw: *mut c_void,
    generation: u64,
    context: *mut c_void,
    measure: Measure,
    symbol: Option<Symbol>,
    #[cfg(exact_date_metrics)] date: MeasureDate,
    release: unsafe extern "C" fn(*mut c_void),
) -> bool {
    let snapshot = Snapshot::take(
        generation,
        context,
        measure,
        symbol,
        #[cfg(exact_date_metrics)]
        date,
        release,
    );
    let session = &mut *raw.cast::<SessionState<CoreEngine>>();
    let settle = session.settler();
    #[cfg(exact_date_metrics)]
    let mut calendar = core::mem::take(&mut session.calendar);
    let result = session.engine().and_then(|loaded| {
        match snapshot.install(
            &mut loaded.engine,
            #[cfg(exact_date_metrics)]
            &mut calendar,
        ) {
            Verdict::Idle => Ok(()),
            Verdict::Accepted => {
                settle(loaded);
                Ok(())
            }
            verdict => Err(format!(
                "button measurements refused ({verdict:?}); recapture the session environment"
            )),
        }
    });
    #[cfg(exact_date_metrics)]
    {
        session.calendar = calendar;
    }
    session.record(result)
}

/// # Safety
/// An exclusive direct Core session, immediately after a successful take.
/// Borrow the context until the next session call.
#[cfg(exact_date_metrics)]
#[no_mangle]
pub unsafe extern "C" fn exact_session_calendar_context(raw: *mut c_void) -> *mut c_void {
    (*raw.cast::<SessionState<CoreEngine>>()).calendar.context()
}
