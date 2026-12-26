//! Transactions given as JSON together with the coins they spend.

use serde::Deserialize;
use txdecode::{
    hex,
    report::{analyze, match_prevouts, Prevout, TxReport},
    Hash32, Network, Transaction,
};

use crate::Failure;

#[derive(Debug, Deserialize)]
pub struct TxInput {
    #[serde(default)]
    pub network: Network,
    pub raw_tx: String,
    /// Leave out to decode without fees.
    pub prevouts: Option<Vec<SpentCoin>>,
}

#[derive(Debug, Deserialize)]
pub struct SpentCoin {
    pub txid: String,
    pub vout: u32,
    pub value_sats: u64,
    pub script_pubkey_hex: String,
}

impl TxInput {
    /// Accepts the JSON form, or bare transaction hex.
    pub fn parse(text: &str) -> Result<Self, Failure> {
        let text = text.trim();
        if !text.starts_with('{') {
            return Ok(Self {
                network: Network::Mainnet,
                raw_tx: text.to_owned(),
                prevouts: None,
            });
        }
        serde_json::from_str(text).map_err(|error| Failure::new("INVALID_INPUT", error))
    }

    /// Returns the raw bytes along with the report.
    pub fn analyze(&self) -> Result<(Vec<u8>, TxReport), Failure> {
        let raw = hex::decode(self.raw_tx.trim())?;
        let tx = Transaction::decode(&raw)?;
        let coins = self.prevouts.as_ref().map(|coins| {
            coins
                .iter()
                .map(|coin| {
                    let txid = coin.txid.parse::<Hash32>()?;
                    let script_pubkey = hex::decode(&coin.script_pubkey_hex)?;
                    let value = coin.value_sats;
                    Ok((
                        txid,
                        coin.vout,
                        Prevout {
                            value,
                            script_pubkey,
                        },
                    ))
                })
                .collect::<Result<Vec<_>, Failure>>()
        });
        let prevouts = match coins.transpose()? {
            Some(coins) if !tx.is_coinbase() => Some(match_prevouts(&tx, coins)?),
            _ => None,
        };
        let report = analyze(&tx, prevouts.as_deref(), self.network)?;
        Ok((raw, report))
    }
}
