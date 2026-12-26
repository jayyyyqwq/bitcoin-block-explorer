//! Script reading: opcodes, text form, and recognising standard types.

use std::fmt::Write;

use serde::Serialize;

use crate::hex;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Instruction<'a> {
    /// Data pushed by the given opcode (0x01 to 0x4e).
    Push(u8, &'a [u8]),
    Op(u8),
    /// A push that claims more bytes than the script has left.
    TruncatedPush(u8),
}

/// Splits a script into instructions. Stops after a truncated push.
pub struct Instructions<'a>(&'a [u8]);

pub fn instructions(script: &[u8]) -> Instructions<'_> {
    Instructions(script)
}

impl<'a> Iterator for Instructions<'a> {
    type Item = Instruction<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        let (&opcode, rest) = self.0.split_first()?;
        self.0 = rest;
        let length_bytes = match opcode {
            0x01..=0x4b => 0,
            0x4c => 1,
            0x4d => 2,
            0x4e => 4,
            _ => return Some(Instruction::Op(opcode)),
        };
        let truncated = Some(Instruction::TruncatedPush(opcode));
        self.0 = &[];
        if rest.len() < length_bytes {
            return truncated;
        }
        let (prefix, rest) = rest.split_at(length_bytes);
        let len = if length_bytes == 0 {
            usize::from(opcode)
        } else {
            prefix.iter().rev().fold(0, |n, b| n << 8 | usize::from(*b))
        };
        if rest.len() < len {
            return truncated;
        }
        let (data, rest) = rest.split_at(len);
        self.0 = rest;
        Some(Instruction::Push(opcode, data))
    }
}

/// Human-readable form, for example `OP_DUP OP_HASH160 OP_PUSHBYTES_20 89ab…`.
pub fn asm(script: &[u8]) -> String {
    let mut out = String::new();
    for instruction in instructions(script) {
        if !out.is_empty() {
            out.push(' ');
        }
        match instruction {
            Instruction::Op(opcode) => write_opcode(&mut out, opcode),
            Instruction::Push(opcode, data) => {
                write_opcode(&mut out, opcode);
                out.push(' ');
                out.push_str(&hex::encode(data));
            }
            Instruction::TruncatedPush(opcode) => {
                write_opcode(&mut out, opcode);
                out.push_str(" <push past end>");
            }
        }
    }
    out
}

fn write_opcode(out: &mut String, opcode: u8) {
    // Writing to a String cannot fail.
    let _ = match opcode {
        0x01..=0x4b => write!(out, "OP_PUSHBYTES_{opcode}"),
        0x51..=0x60 => write!(out, "OP_{}", opcode - 0x50),
        _ => match opcode_name(opcode) {
            Some(name) => write!(out, "{name}"),
            None => write!(out, "OP_UNKNOWN_<0x{opcode:02x}>"),
        },
    };
}

fn opcode_name(opcode: u8) -> Option<&'static str> {
    // Opcodes 0x61 to 0xba, in order.
    const NAMES: [&str; 90] = [
        "OP_NOP",
        "OP_VER",
        "OP_IF",
        "OP_NOTIF",
        "OP_VERIF",
        "OP_VERNOTIF",
        "OP_ELSE",
        "OP_ENDIF",
        "OP_VERIFY",
        "OP_RETURN",
        "OP_TOALTSTACK",
        "OP_FROMALTSTACK",
        "OP_2DROP",
        "OP_2DUP",
        "OP_3DUP",
        "OP_2OVER",
        "OP_2ROT",
        "OP_2SWAP",
        "OP_IFDUP",
        "OP_DEPTH",
        "OP_DROP",
        "OP_DUP",
        "OP_NIP",
        "OP_OVER",
        "OP_PICK",
        "OP_ROLL",
        "OP_ROT",
        "OP_SWAP",
        "OP_TUCK",
        "OP_CAT",
        "OP_SUBSTR",
        "OP_LEFT",
        "OP_RIGHT",
        "OP_SIZE",
        "OP_INVERT",
        "OP_AND",
        "OP_OR",
        "OP_XOR",
        "OP_EQUAL",
        "OP_EQUALVERIFY",
        "OP_RESERVED1",
        "OP_RESERVED2",
        "OP_1ADD",
        "OP_1SUB",
        "OP_2MUL",
        "OP_2DIV",
        "OP_NEGATE",
        "OP_ABS",
        "OP_NOT",
        "OP_0NOTEQUAL",
        "OP_ADD",
        "OP_SUB",
        "OP_MUL",
        "OP_DIV",
        "OP_MOD",
        "OP_LSHIFT",
        "OP_RSHIFT",
        "OP_BOOLAND",
        "OP_BOOLOR",
        "OP_NUMEQUAL",
        "OP_NUMEQUALVERIFY",
        "OP_NUMNOTEQUAL",
        "OP_LESSTHAN",
        "OP_GREATERTHAN",
        "OP_LESSTHANOREQUAL",
        "OP_GREATERTHANOREQUAL",
        "OP_MIN",
        "OP_MAX",
        "OP_WITHIN",
        "OP_RIPEMD160",
        "OP_SHA1",
        "OP_SHA256",
        "OP_HASH160",
        "OP_HASH256",
        "OP_CODESEPARATOR",
        "OP_CHECKSIG",
        "OP_CHECKSIGVERIFY",
        "OP_CHECKMULTISIG",
        "OP_CHECKMULTISIGVERIFY",
        "OP_NOP1",
        "OP_CHECKLOCKTIMEVERIFY",
        "OP_CHECKSEQUENCEVERIFY",
        "OP_NOP4",
        "OP_NOP5",
        "OP_NOP6",
        "OP_NOP7",
        "OP_NOP8",
        "OP_NOP9",
        "OP_NOP10",
        "OP_CHECKSIGADD",
    ];
    match opcode {
        0x00 => Some("OP_0"),
        0x4c => Some("OP_PUSHDATA1"),
        0x4d => Some("OP_PUSHDATA2"),
        0x4e => Some("OP_PUSHDATA4"),
        0x4f => Some("OP_1NEGATE"),
        0x50 => Some("OP_RESERVED"),
        0x61..=0xba => Some(NAMES[usize::from(opcode - 0x61)]),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputType {
    P2pkh,
    P2sh,
    P2wpkh,
    P2wsh,
    P2tr,
    OpReturn,
    Unknown,
}

impl OutputType {
    pub fn of(script: &[u8]) -> Self {
        match script {
            [0x76, 0xa9, 20, hash @ .., 0x88, 0xac] if hash.len() == 20 => Self::P2pkh,
            [0xa9, 20, hash @ .., 0x87] if hash.len() == 20 => Self::P2sh,
            [0x00, 20, program @ ..] if program.len() == 20 => Self::P2wpkh,
            [0x00, 32, program @ ..] if program.len() == 32 => Self::P2wsh,
            [0x51, 32, program @ ..] if program.len() == 32 => Self::P2tr,
            [0x6a, ..] => Self::OpReturn,
            _ => Self::Unknown,
        }
    }
}

/// Names well-known scripts that have no address of their own.
pub fn unknown_script_hint(script: &[u8]) -> Option<&'static str> {
    match script {
        [] => Some("empty script, anyone can spend"),
        [0x51, 2, 0x4e, 0x73] => Some("pay to anchor"),
        [33, key @ .., 0xac] if key.len() == 33 => Some("pay to public key"),
        [65, key @ .., 0xac] if key.len() == 65 => Some("pay to public key"),
        [0x51..=0x60, .., 0x51..=0x60, 0xae] => Some("bare multisig"),
        [0x00 | 0x51..=0x60, len @ 2..=40, program @ ..] if program.len() == usize::from(*len) => {
            Some("reserved for a future SegWit version")
        }
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum InputType {
    #[serde(rename = "coinbase")]
    Coinbase,
    #[serde(rename = "p2pkh")]
    P2pkh,
    #[serde(rename = "p2sh")]
    P2sh,
    #[serde(rename = "p2sh-p2wpkh")]
    P2shP2wpkh,
    #[serde(rename = "p2sh-p2wsh")]
    P2shP2wsh,
    #[serde(rename = "p2wpkh")]
    P2wpkh,
    #[serde(rename = "p2wsh")]
    P2wsh,
    #[serde(rename = "p2tr_keypath")]
    P2trKeyPath,
    #[serde(rename = "p2tr_scriptpath")]
    P2trScriptPath,
    #[serde(rename = "unknown")]
    Unknown,
}

impl std::fmt::Display for InputType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Coinbase => "Coinbase",
            Self::P2pkh => "P2PKH",
            Self::P2sh => "P2SH",
            Self::P2shP2wpkh => "P2SH-P2WPKH",
            Self::P2shP2wsh => "P2SH-P2WSH",
            Self::P2wpkh => "P2WPKH",
            Self::P2wsh => "P2WSH",
            Self::P2trKeyPath => "Taproot, key",
            Self::P2trScriptPath => "Taproot, script",
            Self::Unknown => "Unknown",
        })
    }
}

impl InputType {
    /// How a coin was unlocked, from the script that locked it and the data
    /// that unlocked it.
    pub fn of(prev_script: &[u8], script_sig: &[u8], witness: &[&[u8]]) -> Self {
        match OutputType::of(prev_script) {
            OutputType::P2pkh => Self::P2pkh,
            OutputType::P2wpkh => Self::P2wpkh,
            OutputType::P2wsh => Self::P2wsh,
            OutputType::P2sh => match last_push(script_sig).map(OutputType::of) {
                Some(OutputType::P2wpkh) => Self::P2shP2wpkh,
                Some(OutputType::P2wsh) => Self::P2shP2wsh,
                _ => Self::P2sh,
            },
            OutputType::P2tr => {
                // BIP 341: a last item starting 0x50 is an annex, not a proof.
                let has_annex =
                    witness.len() >= 2 && witness.last().and_then(|w| w.first()) == Some(&0x50);
                match witness.len() - usize::from(has_annex) {
                    0 => Self::Unknown,
                    1 => Self::P2trKeyPath,
                    _ => Self::P2trScriptPath,
                }
            }
            OutputType::OpReturn | OutputType::Unknown => Self::Unknown,
        }
    }
}

fn last_push(script: &[u8]) -> Option<&[u8]> {
    match instructions(script).last()? {
        Instruction::Push(_, data) => Some(data),
        _ => None,
    }
}

/// Everything pushed after `OP_RETURN`, joined together.
pub fn op_return_data(script: &[u8]) -> Vec<u8> {
    instructions(script)
        .skip(1)
        .filter_map(|instruction| match instruction {
            Instruction::Push(_, data) => Some(data),
            _ => None,
        })
        .flatten()
        .copied()
        .collect()
}

/// Recognises a few protocols that store data in `OP_RETURN` outputs.
pub fn op_return_protocol(script: &[u8]) -> &'static str {
    let data = op_return_data(script);
    if script.starts_with(&[0x6a, 0x5d]) {
        "runes"
    } else if data.starts_with(b"omni") {
        "omni"
    } else if data.starts_with(&[0x01, 0x09, 0xf9, 0x11, 0x02]) {
        "opentimestamps"
    } else {
        "unknown"
    }
}
