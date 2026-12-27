# Fogless Rust SDK (`fogless-sdk`)

[![CI](https://github.com/maikershq/fogless-sdk-rust/actions/workflows/ci.yml/badge.svg)](https://github.com/maikershq/fogless-sdk-rust/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-E8B84A.svg?style=flat-square)](./LICENSE)
[![Rust 1.78+](https://img.shields.io/badge/Rust-1.78%2B-DEA584.svg?style=flat-square)](https://www.rust-lang.org/)

Official async Rust SDK for [Fogless](https://fogless.xyz) by Maikers.
Built on `reqwest` (`rustls-tls`), `tokio`, `serde`, `thiserror`, and `ed25519-dalek` — covering `/api/rpc` (24 methods + batching), Streamable HTTP MCP `2026-07-28`, Encoded Archive SQL, public REST endpoints, and cryptographic Ed25519 receipt verification.

> **Scope note:** Fogless `/api/rpc` is a read-only Solana History, Effects & DAS API, not a validator RPC. Methods such as `sendTransaction` and `getAccountInfo` return `FoglessError::MethodNotSupported` (`-32601`) with server replacement hints.

## Install

```toml
[dependencies]
fogless-sdk = { git = "https://github.com/maikershq/fogless-sdk-rust", tag = "v0.1.0" }
```

## Quickstart

```rust
use fogless_sdk::{FoglessClient, RpcBatchItem};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Reads FOGLESS_API_KEY automatically when set
    let client = FoglessClient::from_env()?;

    // Public endpoint (no key required)
    let health = client.health().await?;
    println!("health: {health}");

    // History & DAS JSON-RPC (/api/rpc)
    let fresh = client.get_freshness().await?;
    println!("freshness: {} credits={:?}", fresh.result, fresh.credits);

    // Batch up to 10 JSON-RPC calls
    let batch = client.rpc_batch(&[
        RpcBatchItem { method: "fogless_getFreshness".into(), params: None },
        RpcBatchItem { method: "fogless_getOverview".into(), params: None },
    ]).await?;
    println!("batch count: {}", batch.results.len());

    // Streamable HTTP MCP 2026-07-28 with Ed25519 receipt verification
    let res = client
        .price_check("So11111111111111111111111111111111111111112", true)
        .await?;
    println!("verified={:?} sync={:?}", res.receipt_verified, res.sync);

    Ok(())
}
```

## Official Fogless SDKs

| Language | Repository |
| --- | --- |
| TypeScript / JS | [maikershq/fogless-sdk-ts](https://github.com/maikershq/fogless-sdk-ts) |
| Python | [maikershq/fogless-sdk-python](https://github.com/maikershq/fogless-sdk-python) |
| Go | [maikershq/fogless-sdk-go](https://github.com/maikershq/fogless-sdk-go) |
| Rust | [maikershq/fogless-sdk-rust](https://github.com/maikershq/fogless-sdk-rust) |
| Java / JVM | [maikershq/fogless-sdk-java](https://github.com/maikershq/fogless-sdk-java) |
| Swift | [maikershq/fogless-sdk-swift](https://github.com/maikershq/fogless-sdk-swift) |
| Ruby | [maikershq/fogless-sdk-ruby](https://github.com/maikershq/fogless-sdk-ruby) |

## Verification

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

See [docs/index.md](./docs/index.md) and [docs.maikers.com/sdk/fogless](https://docs.maikers.com/sdk/fogless).

## License

MIT. See [LICENSE](./LICENSE).
