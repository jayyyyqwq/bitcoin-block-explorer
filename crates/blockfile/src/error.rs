use std::fmt;

use txdecode::{report::ReportError, DecodeError, Hash32};

/// Why a block or its undo data cannot be trusted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockError {
    Decode(DecodeError),
    MerkleMismatch {
        header: Hash32,
        computed: Hash32,
    },
    NoCoinbase,
    /// No undo record matches this block's checksum.
    MissingUndo,
    /// Undo data does not cover the same transactions or inputs as the block.
    UndoShape,
    /// A compressed public key in the undo data is not on the curve.
    BadPublicKey,
    Amount(ReportError),
}

impl BlockError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Decode(error) => error.code(),
            Self::MerkleMismatch { .. } => "MERKLE_MISMATCH",
            Self::NoCoinbase => "NO_COINBASE",
            Self::MissingUndo => "MISSING_UNDO",
            Self::UndoShape => "UNDO_SHAPE",
            Self::BadPublicKey => "BAD_PUBLIC_KEY",
            Self::Amount(error) => error.code(),
        }
    }
}

impl fmt::Display for BlockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Decode(error) => write!(f, "{error}"),
            Self::MerkleMismatch { header, computed } => write!(
                f,
                "merkle root in the header is {header}, but the transactions give {computed}"
            ),
            Self::NoCoinbase => write!(f, "first transaction is not a coinbase"),
            Self::MissingUndo => write!(f, "no undo record matches this block"),
            Self::UndoShape => write!(f, "undo data does not match the block's inputs"),
            Self::BadPublicKey => write!(f, "undo data contains an invalid public key"),
            Self::Amount(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for BlockError {}

impl From<DecodeError> for BlockError {
    fn from(error: DecodeError) -> Self {
        Self::Decode(error)
    }
}

impl From<ReportError> for BlockError {
    fn from(error: ReportError) -> Self {
        Self::Amount(error)
    }
}
