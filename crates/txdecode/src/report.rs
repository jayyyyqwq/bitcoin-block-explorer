//! Turns a decoded transaction into a report with sizes, fees, script types,
//! timelocks and warnings.

use std::{collections::HashMap, fmt};

use serde::Serialize;

use crate::{
    address, hex,
    script::{self, InputType, OutputType},
    story, Hash32, Network, Transaction, TxIn,
};

/// Lock times below this are block heights, others are Unix times.
const LOCK_TIME_THRESHOLD: u32 = 500_000_000;
const DUST_SATS: u64 = 546;
const HIGH_FEE_SATS: u64 = 1_000_000;
const HIGH_FEE_RATE: f64 = 200.0;

/// The coin an input spends. Not part of the transaction itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prevout {
    pub value: u64,
    pub script_pubkey: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReportError {
    MissingPrevout(Hash32, u32),
    DuplicatePrevout(Hash32, u32),
    UnusedPrevout(Hash32, u32),
    /// Outputs are worth more than the coins spent.
    NegativeFee,
    /// Amounts add up to more than 64 bits can hold.
    AmountOverflow,
}

impl ReportError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::MissingPrevout(..) => "MISSING_PREVOUT",
            Self::DuplicatePrevout(..) => "DUPLICATE_PREVOUT",
            Self::UnusedPrevout(..) => "UNUSED_PREVOUT",
            Self::NegativeFee => "NEGATIVE_FEE",
            Self::AmountOverflow => "AMOUNT_OVERFLOW",
        }
    }
}

impl fmt::Display for ReportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingPrevout(txid, vout) => write!(f, "no spent coin given for {txid}:{vout}"),
            Self::DuplicatePrevout(txid, vout) => write!(f, "spent coin {txid}:{vout} given twice"),
            Self::UnusedPrevout(txid, vout) => write!(f, "no input spends {txid}:{vout}"),
            Self::NegativeFee => write!(f, "outputs are worth more than the inputs"),
            Self::AmountOverflow => write!(f, "amounts overflow"),
        }
    }
}

impl std::error::Error for ReportError {}

/// Puts spent coins in input order. Each must match exactly one input.
pub fn match_prevouts(
    tx: &Transaction,
    coins: impl IntoIterator<Item = (Hash32, u32, Prevout)>,
) -> Result<Vec<Prevout>, ReportError> {
    let mut by_outpoint = HashMap::new();
    for (txid, vout, coin) in coins {
        if by_outpoint.insert((txid, vout), coin).is_some() {
            return Err(ReportError::DuplicatePrevout(txid, vout));
        }
    }
    let ordered = tx
        .inputs
        .iter()
        .map(|input| {
            let outpoint = (input.prev_txid, input.prev_index);
            by_outpoint
                .remove(&outpoint)
                .ok_or(ReportError::MissingPrevout(outpoint.0, outpoint.1))
        })
        .collect::<Result<Vec<_>, _>>()?;
    match by_outpoint.into_keys().next() {
        Some((txid, vout)) => Err(ReportError::UnusedPrevout(txid, vout)),
        None => Ok(ordered),
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct TxReport {
    pub network: Network,
    pub txid: Hash32,
    pub wtxid: Option<Hash32>,
    pub segwit: bool,
    pub coinbase: bool,
    pub version: u32,
    pub size_bytes: usize,
    pub weight: usize,
    pub vbytes: usize,
    /// These four need the spent coins, and are null without them.
    pub total_input_sats: Option<u64>,
    pub fee_sats: Option<u64>,
    pub fee_rate_sat_vb: Option<f64>,
    pub total_output_sats: u64,
    pub rbf_signaling: bool,
    pub locktime: u32,
    pub locktime_type: LockTimeType,
    /// A lock time only counts if some input has a non-final sequence.
    pub locktime_enforced: bool,
    pub segwit_savings: Option<SegwitSavings>,
    pub vin: Vec<InputReport>,
    pub vout: Vec<OutputReport>,
    pub warnings: Vec<Warning>,
    /// The transaction explained in plain sentences.
    pub story: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LockTimeType {
    None,
    BlockHeight,
    UnixTimestamp,
}

#[derive(Debug, Clone, Serialize)]
pub struct SegwitSavings {
    pub witness_bytes: usize,
    pub non_witness_bytes: usize,
    pub weight_actual: usize,
    pub weight_if_legacy: usize,
    pub savings_pct: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct InputReport {
    pub txid: Hash32,
    pub vout: u32,
    pub sequence: u32,
    pub script_type: Option<InputType>,
    pub address: Option<String>,
    pub value_sats: Option<u64>,
    pub prev_script_hex: Option<String>,
    pub script_sig_hex: String,
    pub script_asm: String,
    pub witness: Vec<String>,
    /// The script revealed by a P2WSH spend.
    pub witness_script_asm: Option<String>,
    pub relative_timelock: RelativeTimelock,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase", tag = "type", content = "value")]
pub enum RelativeTimelock {
    Disabled,
    Blocks(u32),
    /// Seconds.
    Time(u32),
}

#[derive(Debug, Clone, Serialize)]
pub struct OutputReport {
    pub n: usize,
    pub value_sats: u64,
    pub script_type: OutputType,
    /// Extra detail when `script_type` is unknown.
    pub script_hint: Option<&'static str>,
    pub address: Option<String>,
    pub script_pubkey_hex: String,
    pub script_asm: String,
    pub op_return: Option<OpReturn>,
}

#[derive(Debug, Clone, Serialize)]
pub struct OpReturn {
    pub data_hex: String,
    pub data_utf8: Option<String>,
    pub protocol: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Warning {
    HighFee,
    DustOutput,
    UnknownOutputScript,
    RbfSignaling,
}

/// BIP 125: any sequence below 0xfffffffe allows the transaction to be replaced.
pub fn signals_rbf(tx: &Transaction) -> bool {
    !tx.is_coinbase() && tx.inputs.iter().any(|input| input.sequence < 0xffff_fffe)
}

/// BIP 68 relative lock on one input. It needs transaction version 2 or later.
pub fn relative_timelock(tx: &Transaction, input: &TxIn) -> RelativeTimelock {
    const DISABLE: u32 = 1 << 31;
    const TIME_UNITS: u32 = 1 << 22;
    if tx.version < 2 || input.sequence & DISABLE != 0 || tx.is_coinbase() {
        return RelativeTimelock::Disabled;
    }
    let value = input.sequence & 0xffff;
    if input.sequence & TIME_UNITS != 0 {
        RelativeTimelock::Time(value * 512)
    } else {
        RelativeTimelock::Blocks(value)
    }
}

/// Fee in satoshis given the spent coins in input order.
pub fn fee(tx: &Transaction, prevouts: &[Prevout]) -> Result<u64, ReportError> {
    let spent = input_total(prevouts)?;
    let paid = tx.output_total().ok_or(ReportError::AmountOverflow)?;
    spent.checked_sub(paid).ok_or(ReportError::NegativeFee)
}

fn input_total(prevouts: &[Prevout]) -> Result<u64, ReportError> {
    prevouts
        .iter()
        .try_fold(0u64, |sum, coin| sum.checked_add(coin.value))
        .ok_or(ReportError::AmountOverflow)
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// Builds the report. `prevouts` must be in input order; without them the fee
/// and input types are unknown.
pub fn analyze(
    tx: &Transaction,
    prevouts: Option<&[Prevout]>,
    network: Network,
) -> Result<TxReport, ReportError> {
    let coinbase = tx.is_coinbase();
    // A coinbase creates new coins, so it spends nothing and pays no fee.
    let prevouts = prevouts.filter(|_| !coinbase);
    if let Some(coins) = prevouts {
        if let Some(input) = tx.inputs.get(coins.len()) {
            return Err(ReportError::MissingPrevout(
                input.prev_txid,
                input.prev_index,
            ));
        }
    }

    let total_output_sats = tx.output_total().ok_or(ReportError::AmountOverflow)?;
    let total_input_sats = prevouts.map(input_total).transpose()?;
    let fee_sats = prevouts.map(|coins| fee(tx, coins)).transpose()?;
    let fee_rate = fee_sats.map(|fee| fee as f64 / tx.vsize() as f64);

    let vin: Vec<_> = tx
        .inputs
        .iter()
        .enumerate()
        .map(|(i, input)| input_report(tx, input, prevouts.map(|coins| &coins[i]), network))
        .collect();
    let vout: Vec<_> = (0..tx.outputs.len())
        .map(|n| output_report(tx, n, network))
        .collect();

    let mut report = TxReport {
        network,
        txid: tx.txid(),
        wtxid: tx.segwit.then(|| tx.wtxid()),
        segwit: tx.segwit,
        coinbase,
        version: tx.version,
        size_bytes: tx.total_size(),
        weight: tx.weight(),
        vbytes: tx.vsize(),
        total_input_sats,
        fee_sats,
        fee_rate_sat_vb: fee_rate.map(round2),
        total_output_sats,
        rbf_signaling: signals_rbf(tx),
        locktime: tx.lock_time,
        locktime_type: match tx.lock_time {
            0 => LockTimeType::None,
            1..LOCK_TIME_THRESHOLD => LockTimeType::BlockHeight,
            _ => LockTimeType::UnixTimestamp,
        },
        locktime_enforced: tx.lock_time != 0
            && tx.inputs.iter().any(|input| input.sequence != u32::MAX),
        segwit_savings: tx.segwit.then(|| segwit_savings(tx)),
        warnings: warnings(tx, fee_sats, fee_rate, &vout),
        vin,
        vout,
        story: Vec::new(),
    };
    report.story = story::tell(&report);
    Ok(report)
}

fn input_report(
    tx: &Transaction,
    input: &TxIn,
    coin: Option<&Prevout>,
    network: Network,
) -> InputReport {
    let script_type = if tx.is_coinbase() {
        Some(InputType::Coinbase)
    } else {
        coin.map(|coin| InputType::of(&coin.script_pubkey, input.script_sig, &input.witness))
    };
    let reveals_script = matches!(script_type, Some(InputType::P2wsh | InputType::P2shP2wsh));
    InputReport {
        txid: input.prev_txid,
        vout: input.prev_index,
        sequence: input.sequence,
        script_type,
        address: coin.and_then(|coin| address::from_script(&coin.script_pubkey, network)),
        value_sats: coin.map(|coin| coin.value),
        prev_script_hex: coin.map(|coin| hex::encode(&coin.script_pubkey)),
        script_sig_hex: hex::encode(input.script_sig),
        script_asm: script::asm(input.script_sig),
        witness: input.witness.iter().map(|item| hex::encode(item)).collect(),
        witness_script_asm: input
            .witness
            .last()
            .filter(|_| reveals_script)
            .map(|script| script::asm(script)),
        relative_timelock: relative_timelock(tx, input),
    }
}

fn output_report(tx: &Transaction, n: usize, network: Network) -> OutputReport {
    let output = tx.outputs[n];
    let script_type = OutputType::of(output.script_pubkey);
    OutputReport {
        n,
        value_sats: output.value,
        script_type,
        script_hint: (script_type == OutputType::Unknown)
            .then(|| script::unknown_script_hint(output.script_pubkey))
            .flatten(),
        address: address::from_script(output.script_pubkey, network),
        script_pubkey_hex: hex::encode(output.script_pubkey),
        script_asm: script::asm(output.script_pubkey),
        op_return: (script_type == OutputType::OpReturn).then(|| {
            let data = script::op_return_data(output.script_pubkey);
            OpReturn {
                data_hex: hex::encode(&data),
                protocol: script::op_return_protocol(output.script_pubkey),
                data_utf8: String::from_utf8(data).ok(),
            }
        }),
    }
}

fn segwit_savings(tx: &Transaction) -> SegwitSavings {
    let weight_if_legacy = tx.total_size() * 4;
    let saved = 1.0 - tx.weight() as f64 / weight_if_legacy as f64;
    SegwitSavings {
        witness_bytes: tx.total_size() - tx.base_size(),
        non_witness_bytes: tx.base_size(),
        weight_actual: tx.weight(),
        weight_if_legacy,
        savings_pct: round2(saved * 100.0),
    }
}

fn warnings(
    tx: &Transaction,
    fee: Option<u64>,
    fee_rate: Option<f64>,
    outputs: &[OutputReport],
) -> Vec<Warning> {
    let high_fee =
        fee.is_some_and(|sats| sats > HIGH_FEE_SATS) || fee_rate.is_some_and(|r| r > HIGH_FEE_RATE);
    let dust = outputs
        .iter()
        .any(|o| o.script_type != OutputType::OpReturn && o.value_sats < DUST_SATS);
    let unknown = outputs.iter().any(|o| o.script_type == OutputType::Unknown);
    [
        (high_fee, Warning::HighFee),
        (dust, Warning::DustOutput),
        (unknown, Warning::UnknownOutputScript),
        (signals_rbf(tx), Warning::RbfSignaling),
    ]
    .into_iter()
    .filter_map(|(applies, warning)| applies.then_some(warning))
    .collect()
}
