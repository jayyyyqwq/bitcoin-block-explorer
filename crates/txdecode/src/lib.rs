//! Decodes raw Bitcoin transactions without copying them.
//!
//! The parser reports the position of every field it reads, so a caller can
//! show exactly which bytes mean what. Nothing here depends on a Bitcoin
//! library: `rust-bitcoin` is only used by the tests, as an independent check.
//!
//! ```
//! let raw = txdecode::hex::decode("01000000010000000000000000000000000000000000000000000000000000000000000000ffffffff0100ffffffff0100000000000000000000000000").unwrap();
//! let tx = txdecode::Transaction::decode(&raw).unwrap();
//! assert!(tx.is_coinbase());
//! ```

pub mod address;
mod error;
pub mod hash;
pub mod hex;
mod reader;
pub mod report;
pub mod script;
mod story;
mod tx;
pub mod xray;

pub use address::Network;
pub use error::DecodeError;
pub use hash::Hash32;
pub use reader::Reader;
pub use tx::{Field, FieldSink, Transaction, TxIn, TxOut};
