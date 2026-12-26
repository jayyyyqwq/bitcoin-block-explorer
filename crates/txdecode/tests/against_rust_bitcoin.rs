//! `rust-bitcoin` acts as the referee for everything this crate computes.

use bitcoin::{consensus, Address, Network as RefNetwork, ScriptBuf};
use proptest::prelude::*;
use txdecode::{address, hex, script::OutputType, xray::xray, Network, Transaction};

fn core_vectors() -> Vec<Vec<u8>> {
    let json: Vec<serde_json::Value> =
        serde_json::from_str(include_str!("data/tx_valid.json")).unwrap();
    json.iter()
        .filter(|case| case.as_array().unwrap().len() > 1)
        .map(|case| hex::decode(case[1].as_str().unwrap()).unwrap())
        .collect()
}

/// Both decoders accept with equal results, or both reject.
fn compare(raw: &[u8]) {
    let theirs = consensus::deserialize::<bitcoin::Transaction>(raw);
    let ours = Transaction::decode(raw);
    let (Ok(theirs), Ok(ours)) = (&theirs, &ours) else {
        assert_eq!(
            ours.is_ok(),
            theirs.is_ok(),
            "{ours:?} {theirs:?} {}",
            hex::encode(raw)
        );
        return;
    };
    assert_eq!(ours.txid().to_string(), theirs.compute_txid().to_string());
    assert_eq!(ours.wtxid().to_string(), theirs.compute_wtxid().to_string());
    assert_eq!(ours.weight() as u64, theirs.weight().to_wu());
    assert_eq!(ours.vsize(), theirs.vsize());
    assert_eq!(ours.is_coinbase(), theirs.is_coinbase());

    let spans = xray(raw).unwrap();
    let end = spans.iter().fold(0, |at, span| {
        assert_eq!(span.start, at, "gap or overlap in the byte map");
        span.end
    });
    assert_eq!(end, raw.len());
}

#[test]
fn bitcoin_core_vectors() {
    let vectors = core_vectors();
    assert_eq!(vectors.len(), 122);
    vectors.iter().for_each(|raw| compare(raw));
}

#[test]
fn every_truncation_is_an_error() {
    for raw in core_vectors() {
        for end in 0..raw.len().min(2000) {
            assert!(Transaction::decode(&raw[..end]).is_err());
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4000))]

    #[test]
    fn damaged_transactions(
        pick in any::<prop::sample::Index>(),
        edits in prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..4),
    ) {
        let vectors = core_vectors();
        let mut raw = pick.get(&vectors).clone();
        for (at, byte) in edits {
            let at = at.index(raw.len());
            raw[at] = byte;
        }
        compare(&raw);
    }

    #[test]
    fn random_bytes_never_panic(raw in prop::collection::vec(any::<u8>(), 0..300)) {
        compare(&raw);
    }

    #[test]
    fn addresses(hash in any::<[u8; 32]>()) {
        let scripts = [
            [&[0x76, 0xa9, 20], &hash[..20], &[0x88, 0xac]].concat(),
            [&[0xa9, 20], &hash[..20], &[0x87]].concat(),
            [&[0x00, 20], &hash[..20]].concat(),
            [&[0x00, 32], &hash[..]].concat(),
            [&[0x51, 32], &hash[..]].concat(),
        ];
        for script in scripts {
            prop_assert_ne!(OutputType::of(&script), OutputType::Unknown);
            for (ours, theirs) in [
                (Network::Mainnet, RefNetwork::Bitcoin),
                (Network::Signet, RefNetwork::Signet),
                (Network::Regtest, RefNetwork::Regtest),
            ] {
                let expected = Address::from_script(&ScriptBuf::from(script.clone()), theirs)
                    .unwrap()
                    .to_string();
                prop_assert_eq!(address::from_script(&script, ours).unwrap(), expected.clone());
                prop_assert_eq!(address::to_script(&expected, ours), Some(script.clone()));
                // Any single wrong letter is noticed.
                let mut wrong = expected.into_bytes();
                let at = 5 + usize::from(hash[0]) % (wrong.len() - 5);
                wrong[at] = if wrong[at] == b'q' { b'p' } else { b'q' };
                prop_assert_eq!(address::to_script(std::str::from_utf8(&wrong).unwrap(), ours), None);
            }
        }
    }
}
