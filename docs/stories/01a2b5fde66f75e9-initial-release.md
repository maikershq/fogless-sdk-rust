---
date: 2026-12-27
type: success
status: validated
related_specs:
  - ../specs/01a2b5fde66f75e9-rust-sdk.md
evidence_links:
  - ../../tests/sdk_test.rs
---

# Initial Release of `fogless-sdk` Rust Crate (`v0.1.0`)

## Context

Rust Solana systems needed a `rustls`-only async crate supporting Fogless `/api/rpc`, MCP `2026-07-28`, SQL, and Ed25519 receipt verification.

## What Worked

- Using `rustls-tls` avoids OpenSSL system-library friction across Linux/macOS/container builds.
- Local `tokio::net::TcpListener` integration tests verified the exact cross-language Ed25519 receipt vector and error variants cleanly.
