---
id: 01a2b5fde66f75e9
date: 2026-12-27
type: spec
status: accepted
---

# Fogless Rust SDK (`fogless-sdk`)

## Problem and Goal

Rust Solana builders, MEV/forensics bots, and high-throughput indexers need a `Clone`-safe, `rustls`-backed async crate for Fogless `/api/rpc`, MCP `2026-07-28`, `/api/encoded/sql`, public REST endpoints, and Ed25519 receipt verification.

### Diagram: Fogless Rust SDK Architecture

![Fogless Rust SDK Architecture](./diagrams/01a2b5fde66f75e9/architecture.svg)

This diagram shows how `FoglessClient` shares an `Arc`-wrapped `reqwest::Client` and cached `ReceiptKeyDocument` across RPC, MCP, SQL, and public endpoints. Read it before modifying `src/client.rs` or `src/canonical.rs`.

- Main entities: `FoglessClientBuilder` configures credentials, timeout, retries, and toolset; `FoglessError` maps all HTTP and JSON-RPC error codes into typed enum variants; `canonical.rs` implements sorted-key canonical JSON and `ed25519-dalek` verification.
- References: [client](../../src/client.rs), [canonical](../../src/canonical.rs), [error](../../src/error.rs), [tests](../../tests/sdk_test.rs).
