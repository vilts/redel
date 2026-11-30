//! Container readers and decoders for FANUC PMC ladder ROM images.
//!
//! See `docs/rb2-rom-format.md` and `docs/31i-pmc-format.md` for the format
//! notes this crate implements. 30i-series memory-card saves give title,
//! symbols and messages; their ladder is not decoded yet.
//!
//! ```ignore
//! let rom = fanuc_pmc::rom::load(&bytes)?;   // everything at once
//! for net in &rom.program.nets { /* … */ }
//! ```
//!
//! The parts can also be used one by one: [`container::load`],
//! [`header::Header::parse`], [`title::decode`], [`symbols::decode`], [`messages::decode`],
//! [`ladder::decode`].

pub mod address_map;
pub mod areas;
pub mod container;
pub mod header;
pub mod ladder;
pub mod ladder30i;
pub mod le;
pub mod messages;
pub mod params;
pub mod rom;
pub mod series30i;
pub mod symbols;
pub mod title;

/// Decoding errors, with readable messages for the viewer.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("not a recognised PMC ROM file ({0})")]
    UnknownContainer(String),
    #[error("bad file: {0}")]
    BadContainer(String),
    #[error("truncated data: need {len} bytes at offset {offset:#06x}, image is {size:#06x} bytes")]
    Truncated {
        offset: usize,
        len: usize,
        size: usize,
    },
    #[error("unknown PMC type: magic word at 0x08 is {0:#06x}, expected 0xA55A")]
    BadMagic(u16),
    #[error("inconsistent header: {0}")]
    BadHeader(String),
    #[error("symbol table entry {index}: {message}")]
    BadSymbol { index: usize, message: String },
    #[error("ladder at offset {offset:#06x}: {message}")]
    BadInstruction { offset: usize, message: String },
}
