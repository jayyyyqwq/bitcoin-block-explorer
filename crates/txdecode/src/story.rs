//! Explains a transaction in sentences a newcomer can follow.

use crate::report::{LockTimeType, RelativeTimelock, TxReport};

pub(crate) fn tell(tx: &TxReport) -> Vec<String> {
    let mut story = vec![what_happened(tx)];
    story.extend(cost(tx));
    story.extend(discount(tx));
    story.extend(waiting(tx));
    if tx.rbf_signaling {
        story.push(
            "Until it is in a block, the sender can replace it with a version that pays a higher fee."
                .into(),
        );
    }
    let notes = tx.vout.iter().filter(|o| o.op_return.is_some()).count();
    if notes > 0 {
        story.push(format!(
            "It also stores {} on the blockchain. No one can ever spend that output.",
            count(notes, "piece of data", "pieces of data")
        ));
    }
    story
}

fn what_happened(tx: &TxReport) -> String {
    let outputs = count(tx.vout.len(), "new coin", "new coins");
    if tx.coinbase {
        return format!(
            "This is the miner's reward. It pays out {}, made of newly created bitcoin plus the fees from this block.",
            btc(tx.total_output_sats)
        );
    }
    let inputs = count(tx.vin.len(), "coin", "coins");
    match tx.total_input_sats {
        Some(total) => {
            let verb = if tx.vin.len() == 1 { "was" } else { "were" };
            format!("{inputs} worth {} {verb} turned into {outputs}.", btc(total))
        }
        None => format!(
            "{inputs} turned into {outputs} worth {}. The value going in is not stored in the transaction itself.",
            btc(tx.total_output_sats)
        ),
    }
}

fn cost(tx: &TxReport) -> Option<String> {
    let (fee, rate) = (tx.fee_sats?, tx.fee_rate_sat_vb?);
    Some(format!(
        "The sender paid {} satoshis to the miner. That is the difference between what went in and what came out, or {rate} for each unit of space used.",
        thousands(fee)
    ))
}

fn discount(tx: &TxReport) -> Option<String> {
    let savings = tx.segwit_savings.as_ref()?;
    Some(format!(
        "Its signatures sit in a separate section that counts for less, which made it {:.0}% cheaper to send.",
        savings.savings_pct
    ))
}

fn waiting(tx: &TxReport) -> Vec<String> {
    let mut lines = Vec::new();
    if tx.locktime_enforced {
        lines.push(match tx.locktime_type {
            LockTimeType::UnixTimestamp => {
                format!("It could not be mined before Unix time {}.", tx.locktime)
            }
            _ => format!(
                "It could not be mined in block {} or earlier.",
                thousands(tx.locktime.into())
            ),
        });
    }
    let longest = |pick: fn(RelativeTimelock) -> Option<u32>| {
        tx.vin
            .iter()
            .filter_map(|input| pick(input.relative_timelock))
            .max()
            .filter(|value| *value > 0)
    };
    if let Some(blocks) = longest(|lock| match lock {
        RelativeTimelock::Blocks(n) => Some(n),
        _ => None,
    }) {
        lines.push(format!(
            "At least one coin had to be {} old before it could move.",
            count(blocks as usize, "block", "blocks")
        ));
    }
    if let Some(seconds) = longest(|lock| match lock {
        RelativeTimelock::Time(n) => Some(n),
        _ => None,
    }) {
        lines.push(format!(
            "At least one coin had to wait about {:.1} hours before it could move.",
            f64::from(seconds) / 3600.0
        ));
    }
    lines
}

fn count(n: usize, one: &str, many: &str) -> String {
    format!(
        "{} {}",
        thousands(n as u64),
        if n == 1 { one } else { many }
    )
}

fn btc(sats: u64) -> String {
    let fraction = format!("{:08}", sats % 100_000_000);
    let trimmed = fraction.trim_end_matches('0');
    let whole = thousands(sats / 100_000_000);
    if trimmed.is_empty() {
        format!("{whole} BTC")
    } else {
        format!("{whole}.{trimmed} BTC")
    }
}

fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(digit);
    }
    out
}
