use fogless_sdk::{
    canonical_json, verify_receipt, verify_tool_result_receipt, FoglessClient, FoglessError,
    McpReceipt, RpcBatchItem,
};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const VECTOR_PEM: &str = "-----BEGIN PUBLIC KEY-----\nMCowBQYDK2VwAyEAwOmKXueN/zmyka5RUS3Km8VFebBNQpa4G5JGYdSewI0=\n-----END PUBLIC KEY-----\n";

fn vector_receipt() -> McpReceipt {
    McpReceipt {
        v: 1,
        alg: "Ed25519".into(),
        key_id: "fgl-ed25519-4be46d60d6d9e7f9".into(),
        tool: "price_check".into(),
        args_hash: "6cda80e346b6771e2530a675dc347bece2d72e5dabcb3b66dbc68024f9229c12".into(),
        slot_watermark: Some(486481447),
        coverage_hash: Some(
            "ccbc6726842d83aea07933c211d212d83713fd67442f8d13bd743ad93fb89bc3".into(),
        ),
        result_sha256: "c51857d29b203dc6492f711ed550a2991ef30c99c2f290c2a822823a62bbdde0".into(),
        issued_at: "2026-12-27T05:30:00.000Z".into(),
        sig:
            "hPD0VPoPUgfRJKAegDjh192FwTqLaFfv2xnhZlA8aVC5h4jehc6yU32h5rtUONxzqNPdS_4ZfHb7DsZ_oA_GAQ"
                .into(),
    }
}

#[test]
fn canonical_and_ed25519_vector() {
    let c = canonical_json(&json!({ "b": 2, "a": { "d": 4, "c": 3 } }));
    assert_eq!(c, r#"{"a":{"c":3,"d":4},"b":2}"#);

    let rc = vector_receipt();
    assert!(verify_receipt(&rc, VECTOR_PEM));
    let mut tampered = rc.clone();
    tampered.slot_watermark = Some(1);
    assert!(!verify_receipt(&tampered, VECTOR_PEM));

    assert!(verify_tool_result_receipt(
        &json!([{ "type": "text", "text": "SOL price ok" }]),
        &json!({ "ok": true, "priceUsd": 182.5, "coverage": { "complete": true }, "receipt": rc }),
        &rc,
        VECTOR_PEM
    ));
}

async fn spawn_mock_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let mut buf = vec![0u8; 16384];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");
                let path = first_line.split_whitespace().nth(1).unwrap_or("/");
                let body = req.split("\r\n\r\n").nth(1).unwrap_or("");

                let (status, extra_headers, resp_body) = match path {
                    "/api/health" => (200, "", r#"{"ok":true}"#.to_string()),
                    "/.well-known/fogless-receipt-key.json" => (
                        200,
                        "",
                        json!({
                            "issuer": "https://fogless.example",
                            "format": "fogless-mcp-receipt-v1",
                            "alg": "Ed25519",
                            "keyId": "fgl-ed25519-4be46d60d6d9e7f9",
                            "ephemeral": true,
                            "publicKeyPem": VECTOR_PEM,
                            "publicKeyJwk": {}
                        })
                        .to_string(),
                    ),
                    "/api/rpc" => {
                        if body.trim_start().starts_with('[') {
                            (
                                200,
                                "X-Fogless-Credits-Cost: 3\r\n",
                                r#"[{"jsonrpc":"2.0","id":1,"result":{"ok":true}},{"jsonrpc":"2.0","id":2,"result":{"ok":true}}]"#.to_string(),
                            )
                        } else if body.contains("getTransaction") {
                            (
                                200,
                                "",
                                r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32601,"message":"not supported","data":{"notValidatorRpc":true,"hint":"Use fogless_getSignatureEffects"}}}"#.to_string(),
                            )
                        } else {
                            (
                                200,
                                "X-Fogless-Credits-Cost: 1\r\nX-Fogless-Credits-Remaining: 2499\r\n",
                                r#"{"jsonrpc":"2.0","id":1,"result":{"tipSlot":486481447}}"#.to_string(),
                            )
                        }
                    }
                    "/mcp" => (
                        200,
                        "X-Fogless-Sync-State: live\r\nX-Fogless-Lag-Slots: 0\r\nX-Fogless-Tier: vip\r\n",
                        json!({
                            "jsonrpc": "2.0",
                            "id": 1,
                            "result": {
                                "isError": false,
                                "content": [{ "type": "text", "text": "SOL price ok" }],
                                "structuredContent": {
                                    "ok": true,
                                    "priceUsd": 182.5,
                                    "coverage": { "complete": true },
                                    "receipt": vector_receipt()
                                }
                            }
                        })
                        .to_string(),
                    ),
                    _ => (404, "", r#"{"error":"not found"}"#.to_string()),
                };

                let http = format!(
                    "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{extra_headers}Connection: close\r\n\r\n{resp_body}",
                    resp_body.len()
                );
                let _ = stream.write_all(http.as_bytes()).await;
            });
        }
    });
    format!("http://{addr}")
}

#[tokio::test]
async fn rpc_mcp_and_error_mapping() {
    let base = spawn_mock_server().await;
    let client = FoglessClient::builder()
        .base_url(&base)
        .api_key("fgl_testkey1234567890123456789012345678901234")
        .max_retries(0)
        .build()
        .unwrap();

    let h = client.health().await.unwrap();
    assert_eq!(h["ok"], json!(true));

    let fresh = client.get_freshness().await.unwrap();
    assert_eq!(fresh.result["tipSlot"], json!(486481447));
    assert_eq!(fresh.credits.unwrap().remaining, Some(2499));

    let batch = client
        .rpc_batch(&[
            RpcBatchItem {
                method: "fogless_getFreshness".into(),
                params: None,
            },
            RpcBatchItem {
                method: "fogless_getOverview".into(),
                params: None,
            },
        ])
        .await
        .unwrap();
    assert_eq!(batch.results.len(), 2);

    let err = client.rpc_call("getTransaction", None).await.unwrap_err();
    assert!(matches!(
        err,
        FoglessError::MethodNotSupported {
            not_validator_rpc: true,
            ..
        }
    ));

    let tool = client
        .price_check("So11111111111111111111111111111111111111112", true)
        .await
        .unwrap();
    assert_eq!(tool.receipt_verified, Some(true));
    assert_eq!(tool.sync.unwrap().state.as_deref(), Some("live"));
}
