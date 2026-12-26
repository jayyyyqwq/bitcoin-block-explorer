use k256::elliptic_curve::{point::DecompressPoint, sec1::ToEncodedPoint, subtle::Choice};
use txdecode::{hash::sha256d, report::Prevout, DecodeError, Hash32, Reader};

use crate::{Block, BlockError};

/// The coins a block spent: one list per transaction after the coinbase, in
/// input order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockUndo {
    pub spent: Vec<Vec<Prevout>>,
}

impl BlockUndo {
    /// Bitcoin Core stores a checksum over the previous block's hash and the
    /// undo data. It proves which block an undo record belongs to.
    pub fn checksum(prev_block_hash: Hash32, undo: &[u8]) -> Hash32 {
        sha256d(&[&prev_block_hash.0, undo])
    }

    pub fn decode(raw: &[u8]) -> Result<Self, BlockError> {
        // Smallest coin: height code, version, amount, script type and 1 byte.
        const SMALLEST_COIN: usize = 4;
        let mut r = Reader::new(raw);
        let transactions = r.count(1)?;
        let mut spent = Vec::with_capacity(transactions);
        for _ in 0..transactions {
            let inputs = r.count(SMALLEST_COIN)?;
            let mut coins = Vec::with_capacity(inputs);
            for _ in 0..inputs {
                coins.push(read_coin(&mut r)?);
            }
            spent.push(coins);
        }
        match r.remaining() {
            0 => Ok(Self { spent }),
            extra => Err(BlockError::Decode(DecodeError::TrailingBytes {
                offset: r.position(),
                extra,
            })),
        }
    }

    /// Checks that there is one coin for every input that spends one.
    pub fn check_shape(&self, block: &Block) -> Result<(), BlockError> {
        let spenders = block.transactions.get(1..).unwrap_or_default();
        let matches = self.spent.len() == spenders.len()
            && spenders
                .iter()
                .zip(&self.spent)
                .all(|(tx, coins)| tx.inputs.len() == coins.len());
        matches.then_some(()).ok_or(BlockError::UndoShape)
    }
}

fn read_coin(r: &mut Reader) -> Result<Prevout, BlockError> {
    // Height times two, plus one if the coin came from a coinbase.
    let code = varint(r)?;
    if code >> 1 > 0 {
        // A leftover version number that old releases needed.
        varint(r)?;
    }
    let value = decompress_amount(varint(r)?);
    Ok(Prevout {
        value,
        script_pubkey: read_script(r)?,
    })
}

/// Bitcoin Core's internal variable-length integer: seven bits per byte, most
/// significant first, with one added per continuation. This is not CompactSize.
fn varint(r: &mut Reader) -> Result<u64, DecodeError> {
    let offset = r.position();
    let mut n: u64 = 0;
    loop {
        let byte = r.u8()?;
        if n > u64::MAX >> 7 {
            return Err(DecodeError::ImpossibleCount { offset, count: n });
        }
        n = n << 7 | u64::from(byte & 0x7f);
        if byte & 0x80 == 0 {
            return Ok(n);
        }
        n = n
            .checked_add(1)
            .ok_or(DecodeError::ImpossibleCount { offset, count: n })?;
    }
}

/// Undoes the amount encoding that shortens round numbers by storing their
/// trailing zeros as a power of ten.
fn decompress_amount(stored: u64) -> u64 {
    let Some(x) = stored.checked_sub(1) else {
        return 0;
    };
    let (mut rest, exponent) = (x / 10, (x % 10) as u32);
    let digits = if exponent < 9 {
        let last = rest % 9 + 1;
        rest /= 9;
        rest.wrapping_mul(10).wrapping_add(last)
    } else {
        rest.wrapping_add(1)
    };
    digits.wrapping_mul(10u64.pow(exponent))
}

/// Common scripts are stored as a type number and a hash or key.
fn read_script(r: &mut Reader) -> Result<Vec<u8>, BlockError> {
    const SPECIAL_TYPES: u64 = 6;
    let kind = varint(r)?;
    Ok(match kind {
        0 => [&[0x76, 0xa9, 20], r.take(20)?, &[0x88, 0xac]].concat(),
        1 => [&[0xa9, 20], r.take(20)?, &[0x87]].concat(),
        2 | 3 => [&[33, kind as u8], r.take(32)?, &[0xac]].concat(),
        4 | 5 => {
            // The key was uncompressed: rebuild y from x and its parity.
            let x = r.array::<32>()?;
            let parity = Choice::from((kind - 4) as u8);
            let point =
                Option::<k256::AffinePoint>::from(k256::AffinePoint::decompress(&x.into(), parity))
                    .ok_or(BlockError::BadPublicKey)?;
            [&[65], point.to_encoded_point(false).as_bytes(), &[0xac]].concat()
        }
        _ => {
            let len = usize::try_from(kind - SPECIAL_TYPES).unwrap_or(usize::MAX);
            r.take(len)?.to_vec()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts() {
        // From Bitcoin Core's compress_tests.cpp.
        const COIN: u64 = 100_000_000;
        for (value, stored) in [
            (0, 0x0),
            (1, 0x1),
            (COIN / 100, 0x7),
            (COIN, 0x9),
            (50 * COIN, 0x32),
            (21_000_000 * COIN, 0x140_6f40),
        ] {
            assert_eq!(decompress_amount(stored), value);
        }
    }

    #[test]
    fn varints() {
        let read = |bytes: &[u8]| varint(&mut Reader::new(bytes));
        assert_eq!(read(&[0x00]), Ok(0));
        assert_eq!(read(&[0x7f]), Ok(127));
        assert_eq!(read(&[0x80, 0x00]), Ok(128));
        assert_eq!(read(&[0xff, 0x7f]), Ok(16511));
        assert_eq!(read(&[0x82, 0xfe, 0x7f]), Ok(65535));
        assert!(read(&[0xff; 12]).is_err());
        assert!(read(&[0x80]).is_err());
    }

    #[test]
    fn restores_uncompressed_keys() {
        // The public key in the genesis block's coinbase.
        let key = "04678afdb0fe5548271967f1a67130b7105cd6a828e03909a67962e0ea1f61deb6\
                   49f6bc3f4cef38c4f35504e51ec112de5c384df7ba0b8d578a4c702b6bf11d5f";
        let key = txdecode::hex::decode(key).unwrap();
        let mut stored = vec![4 + (key[64] & 1)];
        stored.extend_from_slice(&key[1..33]);
        let script = read_script(&mut Reader::new(&stored)).unwrap();
        assert_eq!(script, [&[65], key.as_slice(), &[0xac]].concat());
    }

    #[test]
    fn rejects_keys_off_the_curve() {
        let mut stored = vec![4];
        stored.extend_from_slice(&[0xff; 32]);
        assert_eq!(
            read_script(&mut Reader::new(&stored)),
            Err(BlockError::BadPublicKey)
        );
    }
}
