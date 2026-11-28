//! Brand-neutral program model for PLC ladder programs.
//!
//! This crate holds no I/O and no platform calls, so it compiles to `wasm32`.

pub mod address;
pub mod symbol;

pub use address::{Address, AddressError, Area};
pub use symbol::Symbol;
