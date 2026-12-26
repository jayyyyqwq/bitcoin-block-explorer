use std::{collections::HashMap, fmt, fs, io, ops::Range, path::Path};

use txdecode::{DecodeError, Hash32, Network, Reader};

use crate::{Block, BlockError, BlockUndo, Header};

/// Key that Bitcoin Core 28 and later scrambles its block files with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct XorKey([u8; 8]);

impl XorKey {
    pub fn new(key: [u8; 8]) -> Self {
        Self(key)
    }

    /// Applies the key. Doing it twice restores the original.
    pub fn apply(self, data: &mut [u8]) {
        if self.0 == [0; 8] {
            return;
        }
        for chunk in data.chunks_mut(8) {
            for (byte, key) in chunk.iter_mut().zip(self.0) {
                *byte ^= key;
            }
        }
    }
}

#[derive(Debug)]
pub enum StoreError {
    Io(String, io::Error),
    BadXorKey(usize),
    /// The file does not start with a known network's marker. Usually the
    /// wrong file, or a missing or wrong `xor.dat`.
    NotABlockFile,
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(path, error) => write!(f, "{path}: {error}"),
            Self::BadXorKey(len) => write!(f, "xor key must be 8 bytes, found {len}"),
            Self::NotABlockFile => write!(
                f,
                "no block marker at the start of the file; check the xor file and that this is a blk file"
            ),
        }
    }
}

impl std::error::Error for StoreError {}

impl StoreError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Io(..) => "FILE_ERROR",
            Self::BadXorKey(_) => "BAD_XOR_KEY",
            Self::NotABlockFile => "NOT_A_BLOCK_FILE",
        }
    }
}

/// Where one block and its undo data sit in the files.
#[derive(Debug, Clone)]
pub struct Record {
    block: Range<usize>,
    undo: Option<Range<usize>>,
}

/// One `blk` file and its `rev` file, unscrambled and held in memory.
#[derive(Debug)]
pub struct BlockStore {
    blocks: Vec<u8>,
    undo: Vec<u8>,
    records: Vec<Record>,
    network: Network,
    /// Set if the file ends in the middle of a record.
    pub truncated: bool,
}

const RECORD_HEADER: usize = 8;
const CHECKSUM: usize = 32;

impl BlockStore {
    pub fn open(blk: &Path, rev: Option<&Path>, xor: Option<&Path>) -> Result<Self, StoreError> {
        let read = |path: &Path| {
            fs::read(path).map_err(|error| StoreError::Io(path.display().to_string(), error))
        };
        let key = match xor {
            Some(path) => {
                let bytes = read(path)?;
                let len = bytes.len();
                XorKey(bytes.try_into().map_err(|_| StoreError::BadXorKey(len))?)
            }
            None => XorKey::default(),
        };
        let undo = rev.map(read).transpose()?.unwrap_or_default();
        Self::from_bytes(read(blk)?, undo, key)
    }

    pub fn from_bytes(
        mut blocks: Vec<u8>,
        mut undo: Vec<u8>,
        key: XorKey,
    ) -> Result<Self, StoreError> {
        // Reserved space is never scrambled, so find where it starts first.
        let used = |file: &[u8]| {
            file.iter()
                .rposition(|byte| *byte != 0)
                .map_or(0, |last| last + 1)
        };
        let (blocks_used, undo_used) = (used(&blocks), used(&undo));
        key.apply(&mut blocks);
        key.apply(&mut undo);

        let (magic, network) = [
            ([0xf9, 0xbe, 0xb4, 0xd9], Network::Mainnet),
            ([0x0b, 0x11, 0x09, 0x07], Network::Testnet),
            ([0x1c, 0x16, 0x3f, 0x28], Network::Testnet),
            ([0x0a, 0x03, 0xcf, 0x40], Network::Signet),
            ([0xfa, 0xbf, 0xb5, 0xda], Network::Regtest),
        ]
        .into_iter()
        .find(|(magic, _)| blocks.starts_with(magic))
        .ok_or(StoreError::NotABlockFile)?;

        let (block_ranges, truncated) = scan(&blocks, blocks_used, magic, 0);
        let (undo_ranges, _) = scan(&undo, undo_used, magic, CHECKSUM);
        let records = pair(&blocks, block_ranges, &undo, &undo_ranges);
        Ok(Self {
            blocks,
            undo,
            records,
            network,
            truncated,
        })
    }

    pub fn network(&self) -> Network {
        self.network
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }

    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// Bytes of block data, not counting undo data.
    pub fn block_bytes(&self) -> usize {
        self.records.iter().map(|record| record.block.len()).sum()
    }

    /// Decodes the block at `index`, in file order.
    ///
    /// # Panics
    /// If `index` is not below [`BlockStore::len`].
    pub fn block(&self, index: usize) -> Result<Block<'_>, DecodeError> {
        Block::decode(&self.blocks[self.records[index].block.clone()])
    }

    /// Decodes the coins spent by the block at `index`.
    ///
    /// # Panics
    /// If `index` is not below [`BlockStore::len`].
    pub fn undo(&self, index: usize) -> Result<BlockUndo, BlockError> {
        match &self.records[index].undo {
            Some(range) => BlockUndo::decode(&self.undo[range.clone()]),
            // The first block of a chain has no undo record. It spends nothing.
            None if self.block(index)?.transactions.len() == 1 => {
                Ok(BlockUndo { spent: Vec::new() })
            }
            None => Err(BlockError::MissingUndo),
        }
    }
}

/// Finds records of the form marker, length, data, trailer. Bitcoin Core
/// reserves space in advance, so only the first `used` bytes hold data.
fn scan(file: &[u8], used: usize, magic: [u8; 4], trailer: usize) -> (Vec<Range<usize>>, bool) {
    let mut ranges = Vec::new();
    let mut at = 0;
    while file.len() - at >= RECORD_HEADER && file[at..at + 4] == magic {
        let length = u32::from_le_bytes([file[at + 4], file[at + 5], file[at + 6], file[at + 7]]);
        let start = at + RECORD_HEADER;
        let Some(end) = start
            .checked_add(length as usize)
            .filter(|end| end.saturating_add(trailer) <= file.len())
        else {
            return (ranges, true);
        };
        ranges.push(start..end);
        at = end + trailer;
    }
    (ranges, at < used)
}

/// Matches each undo record to its block. The two files can be in different
/// orders, because blocks are stored as they arrive but undo data is stored as
/// they are connected. The checksum settles it.
fn pair(
    blocks: &[u8],
    block_ranges: Vec<Range<usize>>,
    undo: &[u8],
    undo_ranges: &[Range<usize>],
) -> Vec<Record> {
    // Undo data starts with the number of non-coinbase transactions.
    let mut by_count: HashMap<u64, Vec<&Range<usize>>> = HashMap::new();
    for range in undo_ranges {
        if let Ok(count) = Reader::new(&undo[range.clone()]).compact_size() {
            by_count.entry(count).or_default().push(range);
        }
    }
    let find = |block: &Range<usize>| {
        let mut reader = Reader::new(&blocks[block.clone()]);
        let prev: Hash32 = Header::read(&mut reader).ok()?.prev_block_hash;
        let spenders = reader.compact_size().ok()?.checked_sub(1)?;
        by_count.get(&spenders)?.iter().find(|range| {
            let checksum = &undo[range.end..range.end + CHECKSUM];
            BlockUndo::checksum(prev, &undo[(**range).clone()]).0 == checksum
        })
    };
    block_ranges
        .into_iter()
        .map(|block| Record {
            undo: find(&block).map(|range| (**range).clone()),
            block,
        })
        .collect()
}
