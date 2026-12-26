//! Tests against real mainnet blocks.
//!
//! The small pair in `data` always runs. Point `BLOCK_DIR` at a folder of
//! `blkNNNNN.dat` and `revNNNNN.dat` files to check those too:
//! `BLOCK_DIR=... cargo test --release -p blockfile -- --ignored`

use std::path::{Path, PathBuf};

use bitcoin::consensus::deserialize;
use blockfile::{BlockError, BlockStore, StoreError, XorKey};
use txdecode::report::fee;

fn data(name: &str) -> Vec<u8> {
    std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data")
            .join(name),
    )
    .unwrap()
}

fn sample() -> BlockStore {
    BlockStore::from_bytes(data("blk.dat"), data("rev.dat"), XorKey::default()).unwrap()
}

/// Checks every block against rust-bitcoin; returns blocks and transactions seen.
fn check(store: &BlockStore) -> (usize, usize) {
    let mut transactions = 0;
    for index in 0..store.len() {
        let block = store.block(index).unwrap();
        let txids = block.verify().unwrap();
        let undo = store.undo(index).unwrap();
        undo.check_shape(&block).unwrap();
        for (tx, (txid, spent)) in block.transactions[1..]
            .iter()
            .zip(txids[1..].iter().zip(&undo.spent))
        {
            fee(tx, spent).unwrap();
            let theirs: bitcoin::Transaction = deserialize(tx.raw()).unwrap();
            assert_eq!(txid.to_string(), theirs.compute_txid().to_string());
            assert_eq!(tx.weight() as u64, theirs.weight().to_wu());
        }
        // A block's fees plus the subsidy must cover what the miner took.
        let fees: u64 = block.transactions[1..]
            .iter()
            .zip(&undo.spent)
            .map(|(tx, spent)| fee(tx, spent).unwrap())
            .sum();
        let subsidy = 5_000_000_000u64 >> (block.height().unwrap() / 210_000);
        assert!(block.transactions[0].output_total().unwrap() <= subsidy + fees);
        transactions += block.transactions.len();
    }
    (store.len(), transactions)
}

#[test]
fn small_real_blocks() {
    let (blocks, transactions) = check(&sample());
    assert!(blocks >= 2 && transactions > 10);
}

#[test]
fn scrambled_files_read_the_same() {
    let key = XorKey::new([0x5a, 1, 2, 0xff, 4, 5, 0, 7]);
    let (mut blk, mut rev) = (data("blk.dat"), data("rev.dat"));
    key.apply(&mut blk);
    key.apply(&mut rev);
    assert!(matches!(
        BlockStore::from_bytes(blk.clone(), rev.clone(), XorKey::default()),
        Err(StoreError::NotABlockFile)
    ));
    let store = BlockStore::from_bytes(blk, rev, key).unwrap();
    assert_eq!(check(&store), check(&sample()));
}

#[test]
fn a_changed_transaction_breaks_the_merkle_root() {
    let mut blk = data("blk.dat");
    // Lock time of the first block's last transaction.
    let end = 8 + u32::from_le_bytes(blk[4..8].try_into().unwrap()) as usize;
    blk[end - 1] ^= 1;
    let store = BlockStore::from_bytes(blk, data("rev.dat"), XorKey::default()).unwrap();
    let error = store.block(0).unwrap().verify().unwrap_err();
    assert!(matches!(error, BlockError::MerkleMismatch { .. }));
}

#[test]
fn damaged_undo_data_is_not_used() {
    let mut rev = data("rev.dat");
    rev[20] ^= 1;
    let store = BlockStore::from_bytes(data("blk.dat"), rev, XorKey::default()).unwrap();
    // The sample undo file is in reverse order, so this hits the last block.
    assert_eq!(store.undo(1), Err(BlockError::MissingUndo));
    assert!(store.undo(0).is_ok());
}

#[test]
fn cut_short_files_keep_the_whole_blocks() {
    let mut blk = data("blk.dat");
    let padding = 64;
    blk.truncate(blk.len() - padding - 5);
    let store = BlockStore::from_bytes(blk, data("rev.dat"), XorKey::default()).unwrap();
    assert!(store.truncated);
    assert_eq!(store.len(), sample().len() - 1);
}

#[test]
#[ignore = "needs BLOCK_DIR"]
fn full_block_files() {
    let dir = PathBuf::from(std::env::var("BLOCK_DIR").expect("set BLOCK_DIR"));
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap();
        let Some(number) = name.strip_prefix("blk").filter(|n| n.ends_with(".dat")) else {
            continue;
        };
        let rev = dir.join(format!("rev{number}"));
        let store = BlockStore::open(&path, Some(&rev), Some(&dir.join("xor.dat"))).unwrap();
        let (blocks, transactions) = check(&store);
        println!("{name}: {blocks} blocks, {transactions} transactions, all match rust-bitcoin");
    }
}
