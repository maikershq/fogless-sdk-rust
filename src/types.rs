use reqwest::header::HeaderMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::canonical::McpReceipt;

pub const DEFAULT_BASE_URL: &str = "https://fogless.xyz";
pub const DEFAULT_TIMEOUT_SECS: u64 = 30;
pub const DEFAULT_MAX_RETRIES: u32 = 2;
pub const FOGLESS_RPC_MAX_BATCH: usize = 10;
pub const MCP_PROTOCOL_VERSION: &str = "2026-07-28";
pub const MCP_LEGACY_VERSION: &str = "2025-11-25";

#[derive(Debug, Clone, Default)]
pub struct RpcCredits {
    pub cost: Option<i64>,
    pub remaining: Option<i64>,
    pub limit: Option<i64>,
    pub reset_at: Option<String>,
}

#[derive(Debug, Clone)]
pub struct RpcResponse {
    pub result: Value,
    pub credits: Option<RpcCredits>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RpcBatchItem {
    pub method: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RpcBatchResultItem {
    pub id: Value,
    pub result: Option<Value>,
    pub error: Option<Value>,
}

#[derive(Debug, Clone)]
pub struct RpcBatchResponse {
    pub results: Vec<RpcBatchResultItem>,
    pub credits: Option<RpcCredits>,
}

#[derive(Debug, Clone, Default)]
pub struct McpSyncMeta {
    pub state: Option<String>,
    pub updated_at: Option<i64>,
    pub tip_slot: Option<i64>,
    pub indexed_slot: Option<i64>,
    pub lag_slots: Option<i64>,
    pub slots_to_sync: Option<i64>,
    pub estimated: Option<bool>,
}

#[derive(Debug, Clone, Default)]
pub struct McpRateLimit {
    pub limit: Option<i64>,
    pub remaining: Option<i64>,
    pub reset_sec: Option<i64>,
    pub hour_limit: Option<i64>,
    pub hour_remaining: Option<i64>,
    pub tier: Option<String>,
    pub multiplier: Option<i64>,
    pub retry_after_sec: Option<u64>,
    pub retry_after_jitter_sec: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct McpToolResult {
    pub content: Value,
    pub structured_content: Option<Value>,
    pub receipt: Option<McpReceipt>,
    pub receipt_verified: Option<bool>,
    pub is_error: bool,
    pub sync: Option<McpSyncMeta>,
    pub rate_limit: Option<McpRateLimit>,
    pub raw: Value,
}

pub(crate) fn header_str(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

pub(crate) fn header_i64(headers: &HeaderMap, name: &str) -> Option<i64> {
    header_str(headers, name)?.parse().ok()
}

pub(crate) fn header_u64(headers: &HeaderMap, name: &str) -> Option<u64> {
    header_str(headers, name)?.parse().ok()
}

pub(crate) fn parse_credits(headers: &HeaderMap) -> Option<RpcCredits> {
    let c = RpcCredits {
        cost: header_i64(headers, "X-Fogless-Credits-Cost"),
        remaining: header_i64(headers, "X-Fogless-Credits-Remaining"),
        limit: header_i64(headers, "X-Fogless-Credits-Limit"),
        reset_at: header_str(headers, "X-Fogless-Credits-Reset"),
    };
    if c.cost.is_none() && c.remaining.is_none() && c.limit.is_none() && c.reset_at.is_none() {
        None
    } else {
        Some(c)
    }
}

pub(crate) fn parse_sync(headers: &HeaderMap) -> Option<McpSyncMeta> {
    let s = McpSyncMeta {
        state: header_str(headers, "X-Fogless-Sync-State"),
        updated_at: header_i64(headers, "X-Fogless-Sync-Updated-At"),
        tip_slot: header_i64(headers, "X-Fogless-Tip-Slot"),
        indexed_slot: header_i64(headers, "X-Fogless-Indexed-Slot"),
        lag_slots: header_i64(headers, "X-Fogless-Lag-Slots"),
        slots_to_sync: header_i64(headers, "X-Fogless-Slots-To-Sync"),
        estimated: header_str(headers, "X-Fogless-Sync-Estimated")
            .map(|v| v.eq_ignore_ascii_case("true")),
    };
    if s.state.is_none() && s.tip_slot.is_none() && s.indexed_slot.is_none() {
        None
    } else {
        Some(s)
    }
}

pub(crate) fn parse_rate_limit(headers: &HeaderMap) -> Option<McpRateLimit> {
    let r = McpRateLimit {
        limit: header_i64(headers, "RateLimit-Limit"),
        remaining: header_i64(headers, "RateLimit-Remaining"),
        reset_sec: header_i64(headers, "RateLimit-Reset"),
        hour_limit: header_i64(headers, "X-RateLimit-Limit-Hour"),
        hour_remaining: header_i64(headers, "X-RateLimit-Remaining-Hour"),
        tier: header_str(headers, "X-Fogless-Tier"),
        multiplier: header_i64(headers, "X-Fogless-Multiplier"),
        retry_after_sec: header_u64(headers, "Retry-After"),
        retry_after_jitter_sec: header_u64(headers, "X-Fogless-Retry-After-Jitter"),
    };
    if r.limit.is_none() && r.remaining.is_none() && r.tier.is_none() && r.retry_after_sec.is_none()
    {
        None
    } else {
        Some(r)
    }
}
