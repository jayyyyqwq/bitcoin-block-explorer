//! Checks and summarises every block in a file, then answers lookups.

use std::collections::{BTreeMap, HashMap};

use blockfile::{BlockError, BlockStore, Header};
use rayon::prelude::*;
use serde::Serialize;
use txdecode::{
    report::{analyze, fee, TxReport},
    script::OutputType,
    Hash32,
};

use crate::Failure;

#[derive(Debug, Clone, Serialize)]
pub struct BlockSummary {
    #[serde(flatten)]
    pub header: Header,
    pub height: Option<u32>,
    pub merkle_root_valid: bool,
    pub tx_count: usize,
    pub size_bytes: usize,
    pub weight: usize,
    /// Null if the undo data is missing.
    pub total_fees_sats: Option<u64>,
    pub avg_fee_rate_sat_vb: Option<f64>,
    pub reward_sats: u64,
    pub output_types: BTreeMap<OutputType, usize>,
}

/// One line of a block's transaction list.
#[derive(Debug, Clone, Serialize)]
pub struct TxRow {
    pub txid: Hash32,
    pub vbytes: usize,
    pub inputs: usize,
    pub outputs: usize,
    pub output_sats: u64,
    pub fee_sats: Option<u64>,
}

/// A transaction found in the file.
pub struct Found {
    pub raw: Vec<u8>,
    pub report: TxReport,
    /// Index of the block that holds it.
    pub block: usize,
}

pub struct Explorer {
    store: BlockStore,
    summaries: Vec<BlockSummary>,
    /// Block and position of every transaction.
    locations: HashMap<Hash32, (u32, u32)>,
}

impl Explorer {
    /// Reads and verifies every block. The first bad block is an error.
    pub fn new(store: BlockStore) -> Result<Self, Failure> {
        let checked = (0..store.len())
            .into_par_iter()
            .map(|index| summarize(&store, index))
            .collect::<Result<Vec<_>, _>>()?;
        let mut summaries = Vec::with_capacity(checked.len());
        let mut locations = HashMap::with_capacity(checked.iter().map(|(_, ids)| ids.len()).sum());
        for (block, (summary, txids)) in checked.into_iter().enumerate() {
            summaries.push(summary);
            for (position, txid) in txids.into_iter().enumerate() {
                locations.insert(txid, (block as u32, position as u32));
            }
        }
        Ok(Self {
            store,
            summaries,
            locations,
        })
    }

    pub fn store(&self) -> &BlockStore {
        &self.store
    }

    pub fn blocks(&self) -> &[BlockSummary] {
        &self.summaries
    }

    pub fn contains(&self, txid: &Hash32) -> bool {
        self.locations.contains_key(txid)
    }

    /// Finds a block by hash or height.
    pub fn find_block(&self, query: &str) -> Option<usize> {
        let height = query.parse::<u32>().ok();
        let hash = query.parse::<Hash32>().ok();
        self.summaries.iter().position(|block| {
            hash == Some(block.header.block_hash) || (height.is_some() && height == block.height)
        })
    }

    pub fn rows(&self, index: usize) -> Result<Vec<TxRow>, BlockError> {
        let block = self.store.block(index)?;
        let undo = self.store.undo(index).ok();
        let rows = block.transactions.iter().enumerate().map(|(i, tx)| TxRow {
            txid: tx.txid(),
            vbytes: tx.vsize(),
            inputs: tx.inputs.len(),
            outputs: tx.outputs.len(),
            output_sats: tx.output_total().unwrap_or(u64::MAX),
            fee_sats: i
                .checked_sub(1)
                .and_then(|spender| fee(tx, &undo.as_ref()?.spent[spender]).ok()),
        });
        Ok(rows.collect())
    }

    pub fn transaction(&self, txid: &Hash32) -> Option<Result<Found, Failure>> {
        let &(block, position) = self.locations.get(txid)?;
        let (index, position) = (block as usize, position as usize);
        let build = || {
            let block = self.store.block(index)?;
            let tx = &block.transactions[position];
            let undo = self.store.undo(index).ok();
            let spent = position
                .checked_sub(1)
                .and_then(|spender| Some(undo.as_ref()?.spent[spender].as_slice()));
            let report = analyze(tx, spent, self.store.network())?;
            Ok(Found {
                raw: tx.raw().to_vec(),
                report,
                block: index,
            })
        };
        Some(build())
    }
}

fn summarize(store: &BlockStore, index: usize) -> Result<(BlockSummary, Vec<Hash32>), BlockError> {
    let block = store.block(index)?;
    let txids = block.verify()?;
    let total_fees_sats = match store.undo(index) {
        Ok(undo) => {
            undo.check_shape(&block)?;
            let mut total = 0;
            for (tx, spent) in block.transactions[1..].iter().zip(&undo.spent) {
                total += fee(tx, spent)?;
            }
            Some(total)
        }
        Err(BlockError::MissingUndo) => None,
        Err(error) => return Err(error),
    };

    let mut output_types = BTreeMap::new();
    for output in block.transactions.iter().flat_map(|tx| &tx.outputs) {
        *output_types
            .entry(OutputType::of(output.script_pubkey))
            .or_default() += 1;
    }
    let spender_vbytes: usize = block.transactions[1..].iter().map(|tx| tx.vsize()).sum();
    let count_size = match block.transactions.len() {
        0..=0xfc => 1,
        0xfd..=0xffff => 3,
        _ => 5,
    };
    let overhead = Header::SIZE + count_size;
    let summary = BlockSummary {
        height: block.height(),
        merkle_root_valid: true,
        tx_count: block.transactions.len(),
        size_bytes: overhead
            + block
                .transactions
                .iter()
                .map(|tx| tx.total_size())
                .sum::<usize>(),
        weight: overhead * 4
            + block
                .transactions
                .iter()
                .map(|tx| tx.weight())
                .sum::<usize>(),
        total_fees_sats,
        avg_fee_rate_sat_vb: total_fees_sats
            .filter(|_| spender_vbytes > 0)
            .map(|fees| (fees as f64 / spender_vbytes as f64 * 100.0).round() / 100.0),
        reward_sats: block.transactions[0].output_total().unwrap_or(u64::MAX),
        output_types,
        header: block.header,
    };
    Ok((summary, txids))
}
