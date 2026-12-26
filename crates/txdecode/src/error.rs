use std::fmt;

/// Why some bytes are not a valid transaction. Offsets count from the start
/// of the buffer being read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodeError {
    UnexpectedEnd {
        offset: usize,
        needed: usize,
    },
    /// A length was written in more bytes than it needs.
    NonMinimalSize {
        offset: usize,
    },
    /// A count claims more items than the remaining bytes could hold.
    ImpossibleCount {
        offset: usize,
        count: u64,
    },
    UnknownSegwitFlag {
        offset: usize,
        flag: u8,
    },
    /// The SegWit marker is present but every witness is empty.
    EmptyWitness,
    TrailingBytes {
        offset: usize,
        extra: usize,
    },
    BadHex {
        offset: usize,
    },
    OddHexLength,
}

impl DecodeError {
    /// A stable name for programs to match on.
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnexpectedEnd { .. } => "UNEXPECTED_END",
            Self::NonMinimalSize { .. } => "NON_MINIMAL_SIZE",
            Self::ImpossibleCount { .. } => "IMPOSSIBLE_COUNT",
            Self::UnknownSegwitFlag { .. } => "UNKNOWN_SEGWIT_FLAG",
            Self::EmptyWitness => "EMPTY_WITNESS",
            Self::TrailingBytes { .. } => "TRAILING_BYTES",
            Self::BadHex { .. } => "BAD_HEX",
            Self::OddHexLength => "ODD_HEX_LENGTH",
        }
    }
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnexpectedEnd { offset, needed } => {
                write!(f, "data ends at byte {offset}, {needed} more needed")
            }
            Self::NonMinimalSize { offset } => {
                write!(f, "length at byte {offset} is not in its shortest form")
            }
            Self::ImpossibleCount { offset, count } => {
                write!(f, "count {count} at byte {offset} cannot fit in the data")
            }
            Self::UnknownSegwitFlag { offset, flag } => {
                write!(f, "unknown SegWit flag {flag} at byte {offset}")
            }
            Self::EmptyWitness => write!(f, "SegWit marker present but no input has a witness"),
            Self::TrailingBytes { offset, extra } => {
                write!(
                    f,
                    "{extra} extra bytes after the transaction ends at byte {offset}"
                )
            }
            Self::BadHex { offset } => write!(f, "character {offset} is not hexadecimal"),
            Self::OddHexLength => write!(f, "hex must have an even number of characters"),
        }
    }
}

impl std::error::Error for DecodeError {}
