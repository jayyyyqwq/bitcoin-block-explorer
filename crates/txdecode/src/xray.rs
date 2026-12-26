//! Accounts for every byte of a transaction: where it is and what it means.

use serde::Serialize;

use crate::{DecodeError, Field, FieldSink, Transaction};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub group: Group,
    pub label: String,
    pub meaning: &'static str,
}

/// Broad kind of field, used for colouring.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    Header,
    Count,
    Source,
    Unlock,
    Amount,
    Lock,
    Witness,
}

struct Spans(Vec<Span>);

impl FieldSink for Spans {
    fn field(&mut self, field: Field, start: usize, end: usize) {
        if start == end {
            return;
        }
        let (group, label, meaning) = describe(field);
        self.0.push(Span {
            start,
            end,
            group,
            label,
            meaning,
        });
    }
}

/// Labels every byte. The spans are in order and leave no gaps.
pub fn xray(raw: &[u8]) -> Result<Vec<Span>, DecodeError> {
    let mut spans = Spans(Vec::new());
    Transaction::decode_with(raw, &mut spans)?;
    Ok(spans.0)
}

fn describe(field: Field) -> (Group, String, &'static str) {
    let label = |text: &str| text.to_owned();
    match field {
        Field::Version => (
            Group::Header,
            label("Version"),
            "Which rules apply. Version 2 and later allow relative timelocks.",
        ),
        Field::SegwitMarker => (
            Group::Header,
            label("SegWit marker"),
            "A zero where the input count would be. It tells newer software that witness data follows.",
        ),
        Field::SegwitFlag => (Group::Header, label("SegWit flag"), "Always 1 today."),
        Field::InputCount => (Group::Count, label("Input count"), "How many coins are being spent."),
        Field::PrevTxid(i) => (
            Group::Source,
            format!("Input {i}: source transaction"),
            "The transaction that created the coin being spent, stored backwards.",
        ),
        Field::PrevIndex(i) => (
            Group::Source,
            format!("Input {i}: source output"),
            "Which output of that transaction is being spent, counting from zero.",
        ),
        Field::ScriptSigLength(i) => (
            Group::Count,
            format!("Input {i}: unlocking script length"),
            "How long the next field is. Zero for native SegWit coins.",
        ),
        Field::ScriptSig(i) => (
            Group::Unlock,
            format!("Input {i}: unlocking script"),
            "Proof that the spender may use the coin, in the older position.",
        ),
        Field::Sequence(i) => (
            Group::Header,
            format!("Input {i}: sequence"),
            "Controls whether the transaction can be replaced and how old the coin must be.",
        ),
        Field::OutputCount => (Group::Count, label("Output count"), "How many new coins are created."),
        Field::Value(i) => (
            Group::Amount,
            format!("Output {i}: amount"),
            "Value in satoshis, smallest byte first.",
        ),
        Field::ScriptPubkeyLength(i) => (
            Group::Count,
            format!("Output {i}: locking script length"),
            "How long the next field is.",
        ),
        Field::ScriptPubkey(i) => (
            Group::Lock,
            format!("Output {i}: locking script"),
            "The condition for spending this coin. An address is a short form of it.",
        ),
        Field::WitnessCount(i) => (
            Group::Count,
            format!("Input {i}: witness item count"),
            "How many pieces of proof follow for this input.",
        ),
        Field::WitnessItemLength(i, j) => (
            Group::Count,
            format!("Input {i}: witness item {j} length"),
            "How long the next field is.",
        ),
        Field::WitnessItem(i, j) => (
            Group::Witness,
            format!("Input {i}: witness item {j}"),
            "A signature, key or script. These bytes count for a quarter of the others.",
        ),
        Field::LockTime => (
            Group::Header,
            label("Lock time"),
            "The earliest block or time this can be mined. Zero means any time.",
        ),
    }
}
