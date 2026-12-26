use serde::Serialize;
use txdecode::{
    hash::sha256d,
    script::{instructions, Instruction},
    DecodeError, Hash32, Reader, Transaction,
};

use crate::BlockError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Header {
    pub version: u32,
    pub prev_block_hash: Hash32,
    pub merkle_root: Hash32,
    pub timestamp: u32,
    pub bits: u32,
    pub nonce: u32,
    pub block_hash: Hash32,
}

impl Header {
    pub const SIZE: usize = 80;

    pub fn read(r: &mut Reader) -> Result<Self, DecodeError> {
        let raw = r.take(Self::SIZE)?;
        let mut fields = Reader::new(raw);
        Ok(Self {
            version: fields.u32()?,
            prev_block_hash: Hash32(fields.array()?),
            merkle_root: Hash32(fields.array()?),
            timestamp: fields.u32()?,
            bits: fields.u32()?,
            nonce: fields.u32()?,
            block_hash: sha256d(&[raw]),
        })
    }
}

#[derive(Debug, Clone)]
pub struct Block<'a> {
    pub header: Header,
    pub transactions: Vec<Transaction<'a>>,
}

impl<'a> Block<'a> {
    /// Decodes a block without checking it. See [`Block::verify`].
    pub fn decode(raw: &'a [u8]) -> Result<Self, DecodeError> {
        const SMALLEST_TX: usize = 10;
        let mut reader = Reader::new(raw);
        let header = Header::read(&mut reader)?;
        let count = reader.count(SMALLEST_TX)?;
        let mut transactions = Vec::with_capacity(count);
        for _ in 0..count {
            transactions.push(Transaction::read(&mut reader, &mut ())?);
        }
        match reader.remaining() {
            0 => Ok(Self {
                header,
                transactions,
            }),
            extra => Err(DecodeError::TrailingBytes {
                offset: reader.position(),
                extra,
            }),
        }
    }

    /// Checks that the block starts with one coinbase and that its header
    /// commits to exactly these transactions. Returns the txids, in order.
    pub fn verify(&self) -> Result<Vec<Hash32>, BlockError> {
        if !self
            .transactions
            .first()
            .is_some_and(Transaction::is_coinbase)
        {
            return Err(BlockError::NoCoinbase);
        }
        let txids: Vec<_> = self.transactions.iter().map(Transaction::txid).collect();
        let computed = merkle_root(&txids);
        if computed != self.header.merkle_root {
            return Err(BlockError::MerkleMismatch {
                header: self.header.merkle_root,
                computed,
            });
        }
        Ok(txids)
    }

    /// Height the miner wrote in the coinbase (BIP 34). Blocks before that
    /// rule use version 1 and return `None`.
    pub fn height(&self) -> Option<u32> {
        if self.header.version < 2 {
            return None;
        }
        let script = self.transactions.first()?.inputs.first()?.script_sig;
        match instructions(script).next()? {
            Instruction::Op(opcode @ 0x51..=0x60) => Some(u32::from(opcode - 0x50)),
            Instruction::Push(_, number) if number.len() <= 4 => {
                Some(number.iter().rev().fold(0, |n, b| n << 8 | u32::from(*b)))
            }
            _ => None,
        }
    }
}

/// Hashes pairs upwards until one remains. A leftover hash pairs with itself.
pub fn merkle_root(txids: &[Hash32]) -> Hash32 {
    let mut level = txids.to_vec();
    while level.len() > 1 {
        level = level
            .chunks(2)
            .map(|pair| sha256d(&[&pair[0].0, &pair[pair.len() - 1].0]))
            .collect();
    }
    level.first().copied().unwrap_or_default()
}
