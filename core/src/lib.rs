//! Brand-neutral program model for PLC ladder programs.
//!
//! This crate holds no I/O and no platform calls, so it compiles to `wasm32`.

pub mod address;
pub mod checks;
pub mod diff;
pub mod layout;
pub mod program;
pub mod rung;
pub mod symbol;
pub mod xref;

pub use address::{Address, AddressError, Area};
pub use layout::Diagram;
pub use program::{BitOperand, FunctionCall, InfoField, Instruction, Net, Op, Param, Program};
pub use rung::{Coil, CoilKind, Logic, Rung, RungError};
pub use symbol::{Message, Symbol};
pub use xref::{CrossReference, Use, UseKind, XrefKey};
