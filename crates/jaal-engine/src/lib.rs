//! Safe Rust API over `jaal_engine.h`, the engine's C API.
//!
//! The UI library gets an [`Engine`] from the `get_api` function the engine
//! passes to `jaal_ui_main`. Every call runs on the engine's UI thread (the
//! main thread), and events arrive later from the top of the loop, never from
//! inside a call. See docs/engine.md › The C API.

pub use jaal_engine_sys as sys;
use std::ffi::{CStr, CString, c_char, c_void};
use std::fmt;
use std::marker::PhantomData;
