use crate::{hash::sha256d, DecodeError, Hash32, Reader};

/// What a run of bytes in a transaction means. Numbers are input, output or
/// witness item positions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Version,
    SegwitMarker,
    SegwitFlag,
    InputCount,
    PrevTxid(usize),
    PrevIndex(usize),
    ScriptSigLength(usize),
    ScriptSig(usize),
    Sequence(usize),
    OutputCount,
    Value(usize),
    ScriptPubkeyLength(usize),
    ScriptPubkey(usize),
    WitnessCount(usize),
    WitnessItemLength(usize, usize),
    WitnessItem(usize, usize),
    LockTime,
}

/// Receives the position of each field while a transaction is parsed.
///
/// The fast path uses `()`, which compiles to nothing, so the byte map and the
/// decoder share one parser and cannot disagree.
pub trait FieldSink {
    fn field(&mut self, field: Field, start: usize, end: usize);
}

impl FieldSink for () {
    #[inline(always)]
    fn field(&mut self, _: Field, _: usize, _: usize) {}
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TxIn<'a> {
    pub prev_txid: Hash32,
    pub prev_index: u32,
    pub script_sig: &'a [u8],
    pub sequence: u32,
    pub witness: Vec<&'a [u8]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TxOut<'a> {
    pub value: u64,
    pub script_pubkey: &'a [u8],
}

/// A decoded transaction that borrows its scripts from the original bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transaction<'a> {
    pub version: u32,
    pub inputs: Vec<TxIn<'a>>,
    pub outputs: Vec<TxOut<'a>>,
    pub lock_time: u32,
    pub segwit: bool,
    raw: &'a [u8],
    /// Input and output lists as serialized, used to compute the txid.
    body: &'a [u8],
}

const MIN_INPUT: usize = 32 + 4 + 1 + 4;
const MIN_OUTPUT: usize = 8 + 1;

impl<'a> Transaction<'a> {
    /// Decodes exactly one transaction. Leftover bytes are an error.
    pub fn decode(raw: &'a [u8]) -> Result<Self, DecodeError> {
        Self::decode_with(raw, &mut ())
    }

    /// Like [`Transaction::decode`], reporting each field to `sink`.
    pub fn decode_with(raw: &'a [u8], sink: &mut impl FieldSink) -> Result<Self, DecodeError> {
        let mut reader = Reader::new(raw);
        let tx = Self::read(&mut reader, sink)?;
        match reader.remaining() {
            0 => Ok(tx),
            extra => Err(DecodeError::TrailingBytes {
                offset: reader.position(),
                extra,
            }),
        }
    }

    /// Reads one transaction and leaves the cursor just after it.
    pub fn read(r: &mut Reader<'a>, sink: &mut impl FieldSink) -> Result<Self, DecodeError> {
        // Runs one read and reports the bytes it consumed.
        macro_rules! field {
            ($field:expr, $read:expr) => {{
                let start = r.position();
                let value = $read;
                sink.field($field, start, r.position());
                value
            }};
        }

        let tx_start = r.position();
        let version = field!(Field::Version, r.u32()?);

        // An input count of zero is the SegWit marker.
        let segwit = r.clone().u8()? == 0;
        if segwit {
            field!(Field::SegwitMarker, r.u8()?);
            let offset = r.position();
            let flag = field!(Field::SegwitFlag, r.u8()?);
            if flag != 1 {
                return Err(DecodeError::UnknownSegwitFlag { offset, flag });
            }
        }

        let body_start = r.position();
        let input_count = field!(Field::InputCount, r.count(MIN_INPUT)?);
        let mut inputs = Vec::with_capacity(input_count);
        for i in 0..input_count {
            let prev_txid = Hash32(field!(Field::PrevTxid(i), r.array()?));
            let prev_index = field!(Field::PrevIndex(i), r.u32()?);
            let len = field!(Field::ScriptSigLength(i), r.count(1)?);
            let script_sig = field!(Field::ScriptSig(i), r.take(len)?);
            let sequence = field!(Field::Sequence(i), r.u32()?);
            inputs.push(TxIn {
                prev_txid,
                prev_index,
                script_sig,
                sequence,
                witness: Vec::new(),
            });
        }

        let output_count = field!(Field::OutputCount, r.count(MIN_OUTPUT)?);
        let mut outputs = Vec::with_capacity(output_count);
        for i in 0..output_count {
            let value = field!(Field::Value(i), r.u64()?);
            let len = field!(Field::ScriptPubkeyLength(i), r.count(1)?);
            let script_pubkey = field!(Field::ScriptPubkey(i), r.take(len)?);
            outputs.push(TxOut {
                value,
                script_pubkey,
            });
        }
        let body = r.since(body_start);

        if segwit {
            for (i, input) in inputs.iter_mut().enumerate() {
                let items = field!(Field::WitnessCount(i), r.count(1)?);
                input.witness.reserve_exact(items);
                for j in 0..items {
                    let len = field!(Field::WitnessItemLength(i, j), r.count(1)?);
                    input
                        .witness
                        .push(field!(Field::WitnessItem(i, j), r.take(len)?));
                }
            }
            if inputs.iter().all(|input| input.witness.is_empty()) {
                return Err(DecodeError::EmptyWitness);
            }
        }

        let lock_time = field!(Field::LockTime, r.u32()?);
        Ok(Self {
            version,
            inputs,
            outputs,
            lock_time,
            segwit,
            raw: r.since(tx_start),
            body,
        })
    }

    pub fn raw(&self) -> &'a [u8] {
        self.raw
    }

    /// Identifies the transaction without its signatures' witness data.
    pub fn txid(&self) -> Hash32 {
        let end = self.raw.len() - 4;
        sha256d(&[&self.raw[..4], self.body, &self.raw[end..]])
    }

    /// Identifies the transaction including its witness data.
    pub fn wtxid(&self) -> Hash32 {
        sha256d(&[self.raw])
    }

    /// Size in bytes without the marker, flag and witnesses.
    pub fn base_size(&self) -> usize {
        self.body.len() + 8
    }

    pub fn total_size(&self) -> usize {
        self.raw.len()
    }

    /// BIP 141 weight: witness bytes count once, all others four times.
    pub fn weight(&self) -> usize {
        self.base_size() * 3 + self.total_size()
    }

    pub fn vsize(&self) -> usize {
        self.weight().div_ceil(4)
    }

    pub fn is_coinbase(&self) -> bool {
        matches!(self.inputs.as_slice(), [only]
            if only.prev_index == u32::MAX && only.prev_txid == Hash32::default())
    }

    /// Sum of the outputs, or `None` if hostile values overflow.
    pub fn output_total(&self) -> Option<u64> {
        self.outputs
            .iter()
            .try_fold(0u64, |sum, output| sum.checked_add(output.value))
    }
}
