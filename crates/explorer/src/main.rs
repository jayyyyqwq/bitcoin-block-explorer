use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::ExitCode,
    time::Instant,
};

use blockfile::{BlockStore, XorKey};
use clap::{Args, Parser, Subcommand};
use explorer::{explorer::Explorer, input::TxInput, web, Failure};
use serde_json::json;

/// Explore Bitcoin transactions and block files, byte by byte.
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Explain one transaction as JSON.
    Tx {
        /// Raw hex, a JSON file, or - for standard input.
        input: String,
    },
    /// Check every block in a file and print a summary of each.
    Blocks {
        #[command(flatten)]
        files: Files,
        /// Write a full JSON report for each block into this folder.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Open the web page. Without files it shows two built-in blocks.
    Serve {
        /// A blk*.dat file from Bitcoin Core's blocks folder.
        #[arg(long)]
        blk: Option<PathBuf>,
        /// The matching rev*.dat file. Without it, fees are unknown.
        #[arg(long, requires = "blk")]
        rev: Option<PathBuf>,
        /// xor.dat from the same folder, if there is one.
        #[arg(long, requires = "blk")]
        xor: Option<PathBuf>,
        #[arg(long, env = "PORT", default_value_t = 3000)]
        port: u16,
    },
}

#[derive(Args)]
struct Files {
    /// A blk*.dat file from Bitcoin Core's blocks folder.
    #[arg(long)]
    blk: PathBuf,
    /// The matching rev*.dat file. Without it, fees are unknown.
    #[arg(long)]
    rev: Option<PathBuf>,
    /// xor.dat from the same folder, if there is one.
    #[arg(long)]
    xor: Option<PathBuf>,
}

impl Files {
    fn load(&self) -> Result<Explorer, Failure> {
        let store = BlockStore::open(&self.blk, self.rev.as_deref(), self.xor.as_deref())?;
        if store.truncated {
            eprintln!("warning: the file ends in the middle of a block");
        }
        Explorer::new(store)
    }
}

fn sample() -> Result<Explorer, Failure> {
    let blk = include_bytes!("../../blockfile/tests/data/blk.dat").to_vec();
    let rev = include_bytes!("../../blockfile/tests/data/rev.dat").to_vec();
    Explorer::new(BlockStore::from_bytes(blk, rev, XorKey::default())?)
}

fn main() -> ExitCode {
    match run(Cli::parse().command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            println!("{}", failure.to_json());
            ExitCode::FAILURE
        }
    }
}

fn run(command: Command) -> Result<(), Failure> {
    match command {
        Command::Tx { input } => explain(&input),
        Command::Blocks { files, out } => blocks(&files, out.as_deref()),
        Command::Serve {
            blk,
            rev,
            xor,
            port,
        } => {
            let explorer = match blk {
                Some(blk) => Files { blk, rev, xor }.load()?,
                None => sample()?,
            };
            serve(explorer, port).map_err(|error| Failure::new("SERVER_ERROR", error))
        }
    }
}

fn explain(input: &str) -> Result<(), Failure> {
    let io_error = |error| Failure::new("FILE_ERROR", error);
    let text = if input == "-" {
        let mut text = String::new();
        std::io::stdin()
            .read_to_string(&mut text)
            .map_err(io_error)?;
        text
    } else if Path::new(input).is_file() {
        fs::read_to_string(input).map_err(io_error)?
    } else {
        input.to_owned()
    };
    let (_, report) = TxInput::parse(&text)?.analyze()?;
    print_json(&json!({ "ok": true, "tx": report }))
}

fn blocks(files: &Files, out: Option<&Path>) -> Result<(), Failure> {
    let start = Instant::now();
    let explorer = files.load()?;
    let seconds = start.elapsed().as_secs_f64();
    if let Some(folder) = out {
        write_reports(&explorer, folder).map_err(|error| Failure::new("FILE_ERROR", error))?;
    }

    println!(
        "{:>9}  {:>6}  {:>9}  {:>12}  {:>8}  hash",
        "height", "txs", "MB", "fees (sats)", "sat/vB"
    );
    let mut transactions = 0;
    for block in explorer.blocks() {
        transactions += block.tx_count;
        let or_dash = |value: Option<String>| value.unwrap_or_else(|| "-".into());
        println!(
            "{:>9}  {:>6}  {:>9.2}  {:>12}  {:>8}  {}",
            or_dash(block.height.map(|h| h.to_string())),
            block.tx_count,
            block.size_bytes as f64 / 1e6,
            or_dash(block.total_fees_sats.map(|f| f.to_string())),
            or_dash(block.avg_fee_rate_sat_vb.map(|r| format!("{r:.1}"))),
            block.header.block_hash,
        );
    }
    println!(
        "\n{} blocks and {transactions} transactions checked in {seconds:.2} s. Every merkle root matches.",
        explorer.blocks().len()
    );
    Ok(())
}

fn write_reports(explorer: &Explorer, folder: &Path) -> std::io::Result<()> {
    fs::create_dir_all(folder)?;
    for (index, block) in explorer.blocks().iter().enumerate() {
        let transactions: Vec<_> = explorer
            .rows(index)
            .map_err(std::io::Error::other)?
            .iter()
            .filter_map(|row| explorer.transaction(&row.txid)?.ok())
            .map(|found| found.report)
            .collect();
        let report = json!({ "ok": true, "block": block, "transactions": transactions });
        let file = fs::File::create(folder.join(format!("{}.json", block.header.block_hash)))?;
        serde_json::to_writer(std::io::BufWriter::new(file), &report)?;
    }
    Ok(())
}

fn print_json(value: &serde_json::Value) -> Result<(), Failure> {
    let text = serde_json::to_string_pretty(value).map_err(|e| Failure::new("JSON_ERROR", e))?;
    println!("{text}");
    Ok(())
}

#[tokio::main]
async fn serve(explorer: Explorer, port: u16) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    println!("http://{}", listener.local_addr()?);
    axum::serve(listener, web::router(explorer))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serve_needs_no_files() {
        assert!(Cli::try_parse_from(["explorer", "serve"]).is_ok());
        assert!(Cli::try_parse_from(["explorer", "serve", "--rev", "rev0.dat"]).is_err());
        assert!(Cli::try_parse_from(["explorer", "blocks"]).is_err());
        assert_eq!(sample().unwrap().blocks().len(), 2);
    }
}
