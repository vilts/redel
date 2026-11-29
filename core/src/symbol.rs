//! Symbol names and comments attached to addresses.

use crate::Address;

/// A symbol-table entry: a name and/or a comment for one address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    pub address: Address,
    /// Symbol name; empty if the entry only carries a comment.
    pub name: String,
    /// Free-text comment; empty if there is none.
    pub comment: String,
}

/// A message (e.g. an alarm text) shown when a bit is set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    /// The bit that raises the message.
    pub address: Address,
    pub text: String,
}
