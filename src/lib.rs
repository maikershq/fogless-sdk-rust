pub mod canonical;
pub mod client;
pub mod error;
pub mod types;

pub use canonical::{
    canonical_json, sha256_hex, verify_receipt, verify_tool_result_receipt, McpReceipt,
    ReceiptKeyDocument,
};
pub use client::{FoglessClient, FoglessClientBuilder};
pub use error::FoglessError;
pub use types::{
    McpRateLimit, McpSyncMeta, McpToolResult, RpcBatchItem, RpcBatchResponse, RpcBatchResultItem,
    RpcCredits, RpcResponse, DEFAULT_BASE_URL, DEFAULT_MAX_RETRIES, DEFAULT_TIMEOUT_SECS,
    FOGLESS_RPC_MAX_BATCH, MCP_LEGACY_VERSION, MCP_PROTOCOL_VERSION,
};
