use serde::{Deserialize, Serialize};

use crate::{hash::sha256d, script::OutputType};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Network {
    #[default]
    Mainnet,
    Testnet,
    Signet,
    Regtest,
}

impl Network {
    fn pubkey_hash_prefix(self) -> u8 {
        if self == Self::Mainnet {
            0x00
        } else {
            0x6f
        }
    }

    fn script_hash_prefix(self) -> u8 {
        if self == Self::Mainnet {
            0x05
        } else {
            0xc4
        }
    }

    fn segwit_prefix(self) -> &'static str {
        match self {
            Self::Mainnet => "bc",
            Self::Testnet | Self::Signet => "tb",
            Self::Regtest => "bcrt",
        }
    }
}

/// The address for an output script, if that script type has one.
pub fn from_script(script: &[u8], network: Network) -> Option<String> {
    match OutputType::of(script) {
        OutputType::P2pkh => Some(base58check(network.pubkey_hash_prefix(), &script[3..23])),
        OutputType::P2sh => Some(base58check(network.script_hash_prefix(), &script[2..22])),
        OutputType::P2wpkh | OutputType::P2wsh => {
            Some(segwit(network.segwit_prefix(), 0, &script[2..]))
        }
        OutputType::P2tr => Some(segwit(network.segwit_prefix(), 1, &script[2..])),
        OutputType::OpReturn | OutputType::Unknown => None,
    }
}

/// The output script for an address on this network.
///
/// Reads the letters without checking them, then writes the address again.
/// Only a correct address, checksum included, comes out the same.
pub fn to_script(address: &str, network: Network) -> Option<Vec<u8>> {
    let lower = address.to_lowercase();
    let segwit = lower
        .strip_prefix(network.segwit_prefix())
        .and_then(|rest| rest.strip_prefix('1'));
    let (candidates, address) = match segwit {
        Some(data) if lower == address || address.to_uppercase() == address => {
            (vec![read_segwit(data)?], &*lower)
        }
        _ => {
            let payload = read_base58(address)?;
            let p2pkh = [&[0x76, 0xa9, 20][..], &payload, &[0x88, 0xac]].concat();
            let p2sh = [&[0xa9, 20][..], &payload, &[0x87]].concat();
            (vec![p2pkh, p2sh], address)
        }
    };
    candidates
        .into_iter()
        .find(|script| from_script(script, network).as_deref() == Some(address))
}

/// The 20 bytes between the prefix and the checksum.
fn read_base58(text: &str) -> Option<[u8; 20]> {
    let mut bytes = [0u8; 25];
    for letter in text.bytes() {
        let mut carry = BASE58.iter().position(|known| *known == letter)? as u32;
        for byte in bytes.iter_mut().rev() {
            carry += u32::from(*byte) * 58;
            *byte = carry as u8;
            carry >>= 8;
        }
        if carry > 0 {
            return None;
        }
    }
    bytes[1..21].try_into().ok()
}

fn read_segwit(data: &str) -> Option<Vec<u8>> {
    let values: Option<Vec<_>> = data
        .bytes()
        .map(|letter| BECH32.iter().position(|known| *known == letter))
        .collect();
    let values = values?;
    let (version, program) = values[..values.len().checked_sub(6)?].split_first()?;
    let (mut buffer, mut bits, mut bytes) = (0, 0, Vec::new());
    for value in program {
        buffer = (buffer << 5 | value) & 0xfff;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            bytes.push((buffer >> bits) as u8);
        }
    }
    let opcode = if *version == 0 {
        0
    } else {
        0x50 + *version as u8
    };
    Some([&[opcode, bytes.len() as u8][..], &bytes].concat())
}

const BASE58: &[u8; 58] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
const BECH32: &[u8; 32] = b"qpzry9x8gf2tvdw0s3jn54khce6mua7l";

fn base58check(prefix: u8, payload: &[u8]) -> String {
    let mut data = vec![prefix];
    data.extend_from_slice(payload);
    let checksum = sha256d(&[&data]);
    data.extend_from_slice(&checksum.0[..4]);

    // Long division from base 256 to base 58, least significant digit first.
    let mut digits: Vec<u8> = Vec::with_capacity(35);
    for &byte in &data {
        let mut carry = u32::from(byte);
        for digit in &mut digits {
            carry += u32::from(*digit) << 8;
            *digit = (carry % 58) as u8;
            carry /= 58;
        }
        while carry > 0 {
            digits.push((carry % 58) as u8);
            carry /= 58;
        }
    }
    let zeros = data.iter().take_while(|byte| **byte == 0).count();
    std::iter::repeat_n(b'1', zeros)
        .chain(digits.iter().rev().map(|d| BASE58[usize::from(*d)]))
        .map(char::from)
        .collect()
}

/// Bech32 for version 0 (BIP 173), Bech32m for later versions (BIP 350).
fn segwit(prefix: &str, version: u8, program: &[u8]) -> String {
    // Regroup 8-bit bytes into 5-bit values, padding the end with zeros.
    let mut values = vec![version];
    let (mut buffer, mut bits) = (0u32, 0);
    for &byte in program {
        buffer = buffer << 8 | u32::from(byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            values.push((buffer >> bits & 31) as u8);
        }
        buffer &= (1 << bits) - 1;
    }
    if bits > 0 {
        values.push((buffer << (5 - bits) & 31) as u8);
    }

    let constant = if version == 0 { 1 } else { 0x2bc8_30a3 };
    let checksum_input = prefix
        .bytes()
        .map(|c| c >> 5)
        .chain([0])
        .chain(prefix.bytes().map(|c| c & 31))
        .chain(values.iter().copied())
        .chain([0; 6]);
    let checksum = polymod(checksum_input) ^ constant;
    values.extend((0..6).map(|i| (checksum >> (5 * (5 - i)) & 31) as u8));

    let data = values.iter().map(|v| char::from(BECH32[usize::from(*v)]));
    format!("{prefix}1{}", data.collect::<String>())
}

fn polymod(values: impl Iterator<Item = u8>) -> u32 {
    const GENERATOR: [u32; 5] = [
        0x3b6a_57b2,
        0x2650_8e6d,
        0x1ea1_19fa,
        0x3d42_33dd,
        0x2a14_62b3,
    ];
    values.fold(1, |checksum, value| {
        let top = checksum >> 25;
        let next = (checksum & 0x1ff_ffff) << 5 ^ u32::from(value);
        GENERATOR
            .iter()
            .enumerate()
            .filter(|(i, _)| top >> i & 1 == 1)
            .fold(next, |acc, (_, constant)| acc ^ constant)
    })
}
