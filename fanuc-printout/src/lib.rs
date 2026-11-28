//! Parser for FAPT LADDER-style text printouts.
//!
//! Used as the test oracle for the ROM decoders and as an import format.
//!
//! Start with [`Printout::from_bytes`], which cleans printer control codes
//! and splits the text into pages; section parsers such as
//! [`symbols::parse`] then work on those pages.

pub mod ladder;
pub mod page;
pub mod symbols;
pub mod text;
pub mod xref;

pub use page::{Page, Printout};

/// A parse error, with the 1-based line number in the printout.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("line {line}: {message}")]
    Syntax { line: usize, message: String },
    #[error("page {page} of {section}: column header not found")]
    MissingHeader { section: String, page: u32 },
}

impl Error {
    pub(crate) fn syntax(line: usize, message: impl Into<String>) -> Self {
        Self::Syntax {
            line,
            message: message.into(),
        }
    }
}
