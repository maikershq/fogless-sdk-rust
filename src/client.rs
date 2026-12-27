use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderName, HeaderValue, ACCEPT, AUTHORIZATION, CONTENT_TYPE};
use serde_json::{json, Value};
use tokio::sync::Mutex;

use crate::canonical::{verify_tool_result_receipt, McpReceipt, ReceiptKeyDocument};
use crate::error::{map_rpc_error, FoglessError};
use crate::types::{
    header_u64, parse_credits, parse_rate_limit, parse_sync, McpToolResult, RpcBatchItem,
    RpcBatchResponse, RpcBatchResultItem, RpcResponse, DEFAULT_BASE_URL, DEFAULT_MAX_RETRIES,
    DEFAULT_TIMEOUT_SECS, FOGLESS_RPC_MAX_BATCH, MCP_LEGACY_VERSION, MCP_PROTOCOL_VERSION,
};

const VERSION_META: &str = "io.modelcontextprotocol/protocolVersion";
const CLIENT_CAPS_META: &str = "io.modelcontextprotocol/clientCapabilities";

#[derive(Clone)]
pub struct FoglessClientBuilder {
    api_key: Option<String>,
    base_url: String,
    timeout: Duration,
    max_retries: u32,
    toolset: String,
}

impl Default for FoglessClientBuilder {
    fn default() -> Self {
        let api_key = std::env::var("FOGLESS_API_KEY")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        Self {
            api_key,
            base_url: DEFAULT_BASE_URL.to_string(),
            timeout: Duration::from_secs(DEFAULT_TIMEOUT_SECS),
            max_retries: DEFAULT_MAX_RETRIES,
            toolset: "all".to_string(),
        }
    }
}

impl FoglessClientBuilder {
    pub fn api_key(mut self, key: impl Into<String>) -> Self {
        let trimmed = key.into().trim().to_string();
        self.api_key = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        };
        self
    }

    pub fn base_url(mut self, url: impl Into<String>) -> Self {
        self.base_url = url.into().trim_end_matches('/').to_string();
        self
    }

    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn max_retries(mut self, retries: u32) -> Self {
        self.max_retries = retries;
        self
    }

    pub fn toolset(mut self, toolset: impl Into<String>) -> Self {
        self.toolset = toolset.into();
        self
    }

    pub fn build(self) -> Result<FoglessClient, FoglessError> {
        let http = reqwest::Client::builder()
            .timeout(self.timeout)
            .user_agent("fogless-sdk-rust/0.1.0")
            .build()?;
        Ok(FoglessClient {
            inner: Arc::new(ClientInner {
                api_key: self.api_key,
                base_url: self.base_url,
                max_retries: self.max_retries,
                toolset: self.toolset,
                http,
                seq: AtomicI64::new(1),
                cached_key: Mutex::new(None),
            }),
        })
    }
}

struct ClientInner {
    api_key: Option<String>,
    base_url: String,
    max_retries: u32,
    toolset: String,
    http: reqwest::Client,
    seq: AtomicI64,
    cached_key: Mutex<Option<ReceiptKeyDocument>>,
}

#[derive(Clone)]
pub struct FoglessClient {
    inner: Arc<ClientInner>,
}

impl FoglessClient {
    pub fn builder() -> FoglessClientBuilder {
        FoglessClientBuilder::default()
    }

    pub fn from_env() -> Result<Self, FoglessError> {
        Self::builder().build()
    }

    async fn send(
        &self,
        method: reqwest::Method,
        path: &str,
        auth: bool,
        extra_headers: &[(&str, &str)],
        body: Option<String>,
        accept: &str,
    ) -> Result<(u16, HeaderMap, String), FoglessError> {
        let mut headers = HeaderMap::new();
        headers.insert(
            ACCEPT,
            HeaderValue::from_str(accept)
                .unwrap_or_else(|_| HeaderValue::from_static("application/json")),
        );
        if body.is_some() {
            headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        }
        for (k, v) in extra_headers {
            if let (Ok(hn), Ok(hv)) = (
                HeaderName::from_bytes(k.as_bytes()),
                HeaderValue::from_str(v),
            ) {
                headers.insert(hn, hv);
            }
        }
        if auth {
            let key = self.inner.api_key.as_deref().ok_or_else(|| FoglessError::Auth {
                message: "Fogless API key required. Set FOGLESS_API_KEY or pass .api_key() (https://fogless.xyz/agents).".into(),
                status: Some(401),
                code: Some(-32001),
            })?;
            let hv = HeaderValue::from_str(&format!("Bearer {key}")).map_err(|_| {
                FoglessError::Auth {
                    message: "Invalid API key header characters.".into(),
                    status: Some(401),
                    code: Some(-32001),
                }
            })?;
            headers.insert(AUTHORIZATION, hv);
        }

        let url = format!(
            "{}{}",
            self.inner.base_url,
            if path.starts_with('/') {
                path.to_string()
            } else {
                format!("/{path}")
            }
        );

        let mut attempt: u32 = 0;
        loop {
            let mut req = self
                .inner
                .http
                .request(method.clone(), &url)
                .headers(headers.clone());
            if let Some(ref payload) = body {
                req = req.body(payload.clone());
            }
            let resp = req.send().await.map_err(|e| {
                if e.is_timeout() {
                    FoglessError::Timeout {
                        message: "Fogless request timed out".into(),
                        status: Some(504),
                        code: Some(-32054),
                    }
                } else {
                    FoglessError::Http(e)
                }
            })?;
            let status = resp.status().as_u16();
            let resp_headers = resp.headers().clone();
            if (status == 429 || status == 503) && attempt < self.inner.max_retries {
                let wait = header_u64(&resp_headers, "X-Fogless-Retry-After-Jitter")
                    .or_else(|| header_u64(&resp_headers, "Retry-After"))
                    .unwrap_or(1)
                    .clamp(1, 30);
                attempt += 1;
                tokio::time::sleep(Duration::from_secs(wait)).await;
                continue;
            }
            let text = resp.text().await?;
            return Ok((status, resp_headers, text));
        }
    }

    async fn get_json(&self, path: &str, auth: bool) -> Result<Value, FoglessError> {
        let (status, headers, text) = self
            .send(
                reqwest::Method::GET,
                path,
                auth,
                &[],
                None,
                "application/json",
            )
            .await?;
        let parsed: Value = if text.trim().is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&text)?
        };
        if status >= 400 {
            let msg = extract_error(&parsed, status);
            return Err(map_rpc_error(
                0,
                msg,
                Some(status),
                None,
                header_u64(&headers, "Retry-After"),
                header_u64(&headers, "X-Fogless-Retry-After-Jitter"),
            ));
        }
        Ok(parsed)
    }

    // Public REST endpoints (no API key required)
    pub async fn health(&self) -> Result<Value, FoglessError> {
        self.get_json("/api/health", false).await
    }

    pub async fn network(&self) -> Result<Value, FoglessError> {
        self.get_json("/api/network", false).await
    }

    pub async fn price_sources(&self, mint: Option<&str>) -> Result<Value, FoglessError> {
        let path = match mint {
            Some(m) => format!("/api/price-sources?mint={m}"),
            None => "/api/price-sources".to_string(),
        };
        self.get_json(&path, false).await
    }

    pub async fn long_tail(&self) -> Result<Value, FoglessError> {
        self.get_json("/api/long-tail", false).await
    }

    pub async fn receipt_key(&self) -> Result<ReceiptKeyDocument, FoglessError> {
        let v = self
            .get_json("/.well-known/fogless-receipt-key.json", false)
            .await?;
        Ok(serde_json::from_value(v)?)
    }

    pub async fn llms_txt(&self) -> Result<String, FoglessError> {
        let (status, _, text) = self
            .send(
                reqwest::Method::GET,
                "/llms.txt",
                false,
                &[],
                None,
                "text/plain",
            )
            .await?;
        if status >= 400 {
            return Err(FoglessError::Rpc {
                message: format!("Fogless HTTP {status}"),
                status: Some(status),
                code: None,
                data: None,
            });
        }
        Ok(text)
    }

    // Encoded Archive SQL (/api/encoded/sql)
    pub async fn sql_schema(&self) -> Result<Value, FoglessError> {
        self.get_json("/api/encoded/sql", true).await
    }

    pub async fn sql_query(
        &self,
        sql: &str,
        from: Option<u64>,
        to: Option<u64>,
    ) -> Result<Value, FoglessError> {
        let mut body = json!({ "sql": sql });
        if let Some(f) = from {
            body["from"] = json!(f);
        }
        if let Some(t) = to {
            body["to"] = json!(t);
        }
        let (status, headers, text) = self
            .send(
                reqwest::Method::POST,
                "/api/encoded/sql",
                true,
                &[],
                Some(body.to_string()),
                "application/json",
            )
            .await?;
        let parsed: Value = serde_json::from_str(&text)?;
        if status >= 400 {
            return Err(map_rpc_error(
                0,
                extract_error(&parsed, status),
                Some(status),
                None,
                header_u64(&headers, "Retry-After"),
                header_u64(&headers, "X-Fogless-Retry-After-Jitter"),
            ));
        }
        Ok(parsed)
    }

    // History, Effects & DAS JSON-RPC 2.0 (/api/rpc)
    pub async fn rpc_catalogue(&self) -> Result<Value, FoglessError> {
        self.get_json("/api/rpc", false).await
    }

    pub async fn rpc_call(
        &self,
        method: &str,
        params: Option<Value>,
    ) -> Result<RpcResponse, FoglessError> {
        let id = self.inner.seq.fetch_add(1, Ordering::Relaxed);
        let mut payload = json!({ "jsonrpc": "2.0", "id": id, "method": method });
        if let Some(p) = params {
            payload["params"] = p;
        }
        let (status, headers, text) = self
            .send(
                reqwest::Method::POST,
                "/api/rpc",
                true,
                &[],
                Some(payload.to_string()),
                "application/json",
            )
            .await?;
        let parsed: Value = serde_json::from_str(&text)?;
        let credits = parse_credits(&headers);
        if let Some(err) = parsed.get("error").filter(|v| !v.is_null()) {
            let code = err.get("code").and_then(Value::as_i64).unwrap_or(-32052);
            let msg = err
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("Fogless RPC error")
                .to_string();
            return Err(map_rpc_error(
                code,
                msg,
                Some(status),
                err.get("data").cloned(),
                header_u64(&headers, "Retry-After"),
                header_u64(&headers, "X-Fogless-Retry-After-Jitter"),
            ));
        }
        Ok(RpcResponse {
            result: parsed.get("result").cloned().unwrap_or(Value::Null),
            credits,
        })
    }

    pub async fn rpc_batch(
        &self,
        items: &[RpcBatchItem],
    ) -> Result<RpcBatchResponse, FoglessError> {
        if items.is_empty() || items.len() > FOGLESS_RPC_MAX_BATCH {
            return Err(FoglessError::Rpc {
                message: format!(
                    "JSON-RPC batch must contain between 1 and {FOGLESS_RPC_MAX_BATCH} requests."
                ),
                status: None,
                code: Some(-32600),
                data: None,
            });
        }
        let payload: Vec<Value> = items
            .iter()
            .map(|item| {
                let id = self.inner.seq.fetch_add(1, Ordering::Relaxed);
                let mut obj = json!({ "jsonrpc": "2.0", "id": id, "method": item.method });
                if let Some(ref p) = item.params {
                    obj["params"] = p.clone();
                }
                obj
            })
            .collect();
        let (status, headers, text) = self
            .send(
                reqwest::Method::POST,
                "/api/rpc",
                true,
                &[],
                Some(Value::Array(payload).to_string()),
                "application/json",
            )
            .await?;
        let credits = parse_credits(&headers);
        let parsed: Value = serde_json::from_str(&text)?;
        if let Some(arr) = parsed.as_array() {
            let results: Vec<RpcBatchResultItem> = arr
                .iter()
                .map(|v| serde_json::from_value(v.clone()))
                .collect::<Result<_, _>>()?;
            return Ok(RpcBatchResponse { results, credits });
        }
        if let Some(err) = parsed.get("error") {
            let code = err.get("code").and_then(Value::as_i64).unwrap_or(-32600);
            let msg = err
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("Batch failed")
                .to_string();
            return Err(map_rpc_error(
                code,
                msg,
                Some(status),
                err.get("data").cloned(),
                None,
                None,
            ));
        }
        Err(FoglessError::Rpc {
            message: format!("Unexpected batch response (HTTP {status})"),
            status: Some(status),
            code: None,
            data: None,
        })
    }

    // Streamable HTTP MCP 2026-07-28 (/mcp)
    fn mcp_path(&self, toolset: Option<&str>) -> String {
        let selected = toolset.unwrap_or(&self.inner.toolset);
        if selected.is_empty() || selected == "all" {
            "/mcp".to_string()
        } else {
            format!("/mcp?toolset={selected}")
        }
    }

    pub async fn mcp_initialize(&self) -> Result<Value, FoglessError> {
        let id = self.inner.seq.fetch_add(1, Ordering::Relaxed);
        let body = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "initialize",
            "params": {
                "protocolVersion": MCP_LEGACY_VERSION,
                "capabilities": {},
                "clientInfo": { "name": "fogless-sdk-rust", "version": "0.1.0" }
            }
        });
        let (status, headers, text) = self
            .send(
                reqwest::Method::POST,
                &self.mcp_path(None),
                true,
                &[],
                Some(body.to_string()),
                "application/json, text/event-stream",
            )
            .await?;
        let parsed: Value = serde_json::from_str(&text)?;
        if let Some(err) = parsed.get("error") {
            let code = err.get("code").and_then(Value::as_i64).unwrap_or(-32052);
            let msg = err
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("Initialize failed")
                .to_string();
            return Err(map_rpc_error(
                code,
                msg,
                Some(status),
                err.get("data").cloned(),
                header_u64(&headers, "Retry-After"),
                None,
            ));
        }
        Ok(parsed.get("result").cloned().unwrap_or(Value::Null))
    }

    pub async fn mcp_call_tool(
        &self,
        name: &str,
        arguments: Value,
        verify: bool,
    ) -> Result<McpToolResult, FoglessError> {
        let id = self.inner.seq.fetch_add(1, Ordering::Relaxed);
        let body = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": {
                "name": name,
                "arguments": arguments,
                "_meta": {
                    VERSION_META: MCP_PROTOCOL_VERSION,
                    CLIENT_CAPS_META: {}
                }
            }
        });
        let extra = [
            ("MCP-Protocol-Version", MCP_PROTOCOL_VERSION),
            ("Mcp-Method", "tools/call"),
            ("Mcp-Name", name),
        ];
        let (status, headers, text) = self
            .send(
                reqwest::Method::POST,
                &self.mcp_path(None),
                true,
                &extra,
                Some(body.to_string()),
                "application/json, text/event-stream",
            )
            .await?;
        let sync = parse_sync(&headers);
        let rate_limit = parse_rate_limit(&headers);
        let parsed: Value = serde_json::from_str(&text)?;
        if let Some(err) = parsed.get("error").filter(|v| !v.is_null()) {
            let code = err.get("code").and_then(Value::as_i64).unwrap_or(-32052);
            let msg = err
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("MCP error")
                .to_string();
            return Err(map_rpc_error(
                code,
                msg,
                Some(status),
                err.get("data").cloned(),
                rate_limit.as_ref().and_then(|r| r.retry_after_sec),
                rate_limit.as_ref().and_then(|r| r.retry_after_jitter_sec),
            ));
        }
        let result = parsed.get("result").cloned().unwrap_or(Value::Null);
        let content = result.get("content").cloned().unwrap_or(json!([]));
        let structured_content = result.get("structuredContent").cloned();
        let is_error = result
            .get("isError")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let receipt: Option<McpReceipt> = structured_content
            .as_ref()
            .and_then(|sc| sc.get("receipt"))
            .and_then(|r| serde_json::from_value(r.clone()).ok());
        let mut receipt_verified = None;
        if verify && !is_error {
            if let (Some(ref rc), Some(ref sc)) = (&receipt, &structured_content) {
                let pem = self.cached_receipt_pem(&rc.key_id).await?;
                receipt_verified = Some(verify_tool_result_receipt(&content, sc, rc, &pem));
            }
        }
        Ok(McpToolResult {
            content,
            structured_content,
            receipt,
            receipt_verified,
            is_error,
            sync,
            rate_limit,
            raw: result,
        })
    }

    async fn cached_receipt_pem(&self, key_id: &str) -> Result<String, FoglessError> {
        {
            let guard = self.inner.cached_key.lock().await;
            if let Some(ref doc) = *guard {
                if doc.key_id == key_id {
                    return Ok(doc.public_key_pem.clone());
                }
            }
        }
        let doc = self.receipt_key().await?;
        let pem = doc.public_key_pem.clone();
        *self.inner.cached_key.lock().await = Some(doc);
        Ok(pem)
    }

    // Convenience typed wrappers for key RPC & MCP methods
    pub async fn get_freshness(&self) -> Result<RpcResponse, FoglessError> {
        self.rpc_call("fogless_getFreshness", None).await
    }
    pub async fn get_overview(&self) -> Result<RpcResponse, FoglessError> {
        self.rpc_call("fogless_getOverview", None).await
    }
    pub async fn get_signature_effects(
        &self,
        signature: &str,
    ) -> Result<RpcResponse, FoglessError> {
        self.rpc_call(
            "fogless_getSignatureEffects",
            Some(json!({ "signature": signature })),
        )
        .await
    }
    pub async fn get_wallet_postings(
        &self,
        address: &str,
        limit: Option<u32>,
    ) -> Result<RpcResponse, FoglessError> {
        let mut p = json!({ "address": address });
        if let Some(l) = limit {
            p["limit"] = json!(l);
        }
        self.rpc_call("fogless_getWalletPostings", Some(p)).await
    }
    pub async fn get_wallet_summary(&self, address: &str) -> Result<RpcResponse, FoglessError> {
        self.rpc_call(
            "fogless_getWalletSummary",
            Some(json!({ "address": address })),
        )
        .await
    }
    pub async fn get_first_funder(&self, address: &str) -> Result<RpcResponse, FoglessError> {
        self.rpc_call(
            "fogless_getFirstFunder",
            Some(json!({ "address": address })),
        )
        .await
    }
    pub async fn get_mint_launch(&self, mint: &str) -> Result<RpcResponse, FoglessError> {
        self.rpc_call("fogless_getMintLaunch", Some(json!({ "mint": mint })))
            .await
    }
    pub async fn get_asset(&self, id: &str) -> Result<RpcResponse, FoglessError> {
        self.rpc_call("getAsset", Some(json!({ "id": id }))).await
    }
    pub async fn price_check(
        &self,
        mint: &str,
        verify: bool,
    ) -> Result<McpToolResult, FoglessError> {
        self.mcp_call_tool("price_check", json!({ "mint": mint }), verify)
            .await
    }
}

fn extract_error(parsed: &Value, status: u16) -> String {
    parsed
        .get("message")
        .and_then(Value::as_str)
        .or_else(|| parsed.get("error").and_then(Value::as_str))
        .or_else(|| {
            parsed
                .get("error")
                .and_then(|e| e.get("message"))
                .and_then(Value::as_str)
        })
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| format!("Fogless HTTP {status}"))
}
