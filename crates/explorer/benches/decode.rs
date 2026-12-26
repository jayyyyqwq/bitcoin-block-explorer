//! Compares this decoder with rust-bitcoin on the same blocks. Uses the small
//! sample, or a full file: `BLOCK_DIR=... cargo bench -p explorer`

use std::{hint::black_box, path::Path};

use blockfile::Block;
use criterion::{criterion_group, criterion_main, Criterion, Throughput};

fn blocks() -> Vec<Vec<u8>> {
    let file = match std::env::var("BLOCK_DIR") {
        Ok(dir) => Path::new(&dir).join("blk04330.dat"),
        Err(_) => Path::new(env!("CARGO_MANIFEST_DIR")).join("../blockfile/tests/data/blk.dat"),
    };
    let file = std::fs::read(file).unwrap();
    let mut rest = file.as_slice();
    let mut blocks = Vec::new();
    while rest.len() > 8 && rest.starts_with(&[0xf9, 0xbe, 0xb4, 0xd9]) {
        let len = u32::from_le_bytes(rest[4..8].try_into().unwrap()) as usize;
        blocks.push(rest[8..8 + len].to_vec());
        rest = &rest[8 + len..];
    }
    blocks
}

fn decode(c: &mut Criterion) {
    let blocks = blocks();
    let mut group = c.benchmark_group("decode");
    group.sample_size(10);
    group.throughput(Throughput::Bytes(
        blocks.iter().map(|b| b.len() as u64).sum(),
    ));
    group.bench_function("txdecode", |b| {
        b.iter(|| {
            blocks
                .iter()
                .for_each(|raw| drop(black_box(Block::decode(raw).unwrap())))
        })
    });
    group.bench_function("rust-bitcoin", |b| {
        b.iter(|| {
            blocks.iter().for_each(|raw| {
                drop(black_box(
                    bitcoin::consensus::deserialize::<bitcoin::Block>(raw).unwrap(),
                ))
            })
        })
    });
    group.bench_function("txdecode, with txids and merkle root", |b| {
        b.iter(|| {
            blocks.iter().for_each(|raw| {
                black_box(Block::decode(raw).unwrap().verify().unwrap());
            })
        })
    });
    group.finish();
}

criterion_group!(benches, decode);
criterion_main!(benches);
