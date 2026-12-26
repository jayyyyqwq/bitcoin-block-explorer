# Bitcoin block explorer

My first Bitcoin project. I wanted to know what is actually inside a transaction, so this reads real Bitcoin blocks and explains them, down to the single byte. It is written in Rust.

![Opening a block, then a transaction, and pointing at its bytes](docs/explorer.gif)

## Run it

You need [Rust](https://rustup.rs) 1.88 or newer. Two real blocks are built in, so there is nothing else to download.

```sh
cargo run --release -p explorer -- serve
```

Then open http://localhost:3000, pick a block and pick a transaction.

## What it shows

For each transaction you see where the money came from, where it went and what the miner got. A few plain sentences say what happened. Below that is the raw transaction, and pointing at any byte tells you what it is.

![The money flow and the bytes of one transaction](docs/explorer.png)

Each block has its own page, with what every transaction in it paid:

![What every transaction in a block paid](docs/explorer-block.png)

## Your own blocks

If you run Bitcoin Core, its `blocks` folder has files called `blk*.dat` and `rev*.dat`. Use two with the same number. A pruned node is enough.

```sh
cargo run --release -p explorer -- serve --blk blk04330.dat --rev rev04330.dat
```

If there is an `xor.dat` in the same folder, add `--xor xor.dat`. Newer versions of Bitcoin Core scramble the files with it.

To check a file without the web page:

```sh
cargo run --release -p explorer -- blocks --blk blk04330.dat --rev rev04330.dat
```

You can also give it one transaction as raw hex, and it prints everything it knows as JSON:

```sh
cargo run --release -p explorer -- tx RAWHEX
```

## Things worth knowing

- A transaction doesn't say how much its inputs are worth. It only points at the older outputs it spends. That is why fees need the `rev` file, which keeps the coins each block spent.
- Transaction IDs are shown with their bytes reversed. If you look for an ID in the raw bytes, read it backwards.
- Witness bytes (the signatures in newer transactions) count for a quarter of a normal byte, so they are cheaper to send.

## How it is laid out

| Crate | What it does |
| --- | --- |
| `txdecode` | Decodes a transaction and remembers where every field was. Uses no Bitcoin library |
| `blockfile` | Reads Bitcoin Core's `blk`, `rev` and `xor` files |
| `explorer` | The command line and the web page |

## Tests

```sh
cargo test
```

The tests compare my decoder with [rust-bitcoin](https://github.com/rust-bitcoin/rust-bitcoin), using Bitcoin Core's test transactions and the two real blocks. They also feed it damaged and cut-off data, which has to give an error and not a crash. The merkle root of every block is worked out again and compared with its header.

## What it can't do

- It reads files. It doesn't follow a running node.
- Without the `rev` file it can't know the fees, and says so.
- It can't tell what is behind a P2SH address until someone spends from it.
- It only recognises a few of the protocols that put data in `OP_RETURN` outputs. The rest is shown as unknown data.

## Credits

The transaction test cases are from [Bitcoin Core](https://github.com/bitcoin/bitcoin). The web server is [axum](https://github.com/tokio-rs/axum), the command line is [clap](https://github.com/clap-rs/clap), and the hashing and curve maths come from [RustCrypto](https://github.com/RustCrypto).

MIT licence.
