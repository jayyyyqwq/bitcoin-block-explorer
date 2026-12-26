//! Reads the files Bitcoin Core stores blocks in, without a running node.
//!
//! * `blk*.dat` holds blocks.
//! * `rev*.dat` holds undo data: the coins each block spent. Without it, fees
//!   are unknowable, because transactions do not store their input values.
//! * `xor.dat` holds an 8-byte key both are scrambled with.

mod block;
mod error;
mod storage;
mod undo;

pub use block::{merkle_root, Block, Header};
pub use error::BlockError;
pub use storage::{BlockStore, Record, StoreError, XorKey};
pub use undo::BlockUndo;
