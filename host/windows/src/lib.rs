//! Windows presentation trial (LLP 1197 D1 and D4). One engine per window.
#[cfg(windows)]
mod surface;
#[cfg(windows)]
pub use surface::{client_size, paint_window, with_window_class, Bitmap};

// An embedded window already owns its engine and message loop.
#[cfg(feature = "preview")]
include!("preview.rs");
