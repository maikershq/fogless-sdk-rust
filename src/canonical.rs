use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

const ED25519_SPKI_PREFIX: &[u8] = &[
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpReceipt {
    pub v: u32,
    pub alg: String,
    pub key_id: String,
    pub tool: String,
    pub args_hash: String,
    pub slot_watermark: Option<i64>,
    pub coverage_hash: Option<String>,
    pub result_sha256: String,
    pub issued_at: String,
    pub sig: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReceiptKeyDocument {
    pub issuer: String,
    pub format: String,
    pub alg: String,
    pub key_id: String,
    pub ephemeral: bool,
    pub public_key_pem: String,
    pub public_key_jwk: Value,
}

/// Deterministic compact JSON serialization with lexicographically sorted object keys.
pub fn canonical_json(value: &Value) -> String {
    match value {
        Value::Null => "null".to_string(),
        Value::Bool(b) => {
            if *b {
                "true".to_string()
            } else {
                "false".to_string()
            }
        }
        Value::Number(n) => n.to_string(),
        Value::String(s) => serde_json::to_string(s).unwrap_or_default(),
        Value::Array(arr) => {
            let parts: Vec<String> = arr.iter().map(canonical_json).collect();
            format!("[{}]", parts.join(","))
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let parts: Vec<String> = keys
                .into_iter()
                .map(|k| {
                    let ks = serde_json::to_string(k).unwrap_or_default();
                    format!("{ks}:{}", canonical_json(&map[k]))
                })
                .collect();
            format!("{{{}}}", parts.join(","))
        }
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

fn parse_ed25519_pem(pem_or_jwk_x: &str) -> Option<VerifyingKey> {
    let trimmed = pem_or_jwk_x.trim();
    let raw: [u8; 32] = if trimmed.contains("BEGIN PUBLIC KEY") {
        let body: String = trimmed
            .lines()
            .filter(|l| !l.trim().starts_with("-----"))
            .map(str::trim)
            .collect();
        let der = STANDARD.decode(body).ok()?;
        if der.len() != 44 || !der.starts_with(ED25519_SPKI_PREFIX) {
            return None;
        }
        der[12..44].try_into().ok()?
    } else {
        let bytes = URL_SAFE_NO_PAD.decode(trimmed).ok()?;
        bytes.try_into().ok()?
    };
    VerifyingKey::from_bytes(&raw).ok()
}

/// Verifies an Ed25519 MCPReceipt signature against an SPKI PEM (or JWK `x`) public key.
pub fn verify_receipt(receipt: &McpReceipt, public_key_pem: &str) -> bool {
    if receipt.v != 1 || receipt.alg != "Ed25519" || receipt.sig.is_empty() {
        return false;
    }
    let Some(vk) = parse_ed25519_pem(public_key_pem) else {
        return false;
    };
    let Ok(sig_bytes) = URL_SAFE_NO_PAD.decode(&receipt.sig) else {
        return false;
    };
    let Ok(sig) = Signature::from_slice(&sig_bytes) else {
        return false;
    };
    let mut body = Map::new();
    body.insert("v".into(), Value::from(receipt.v));
    body.insert("alg".into(), Value::from(receipt.alg.clone()));
    body.insert("keyId".into(), Value::from(receipt.key_id.clone()));
    body.insert("tool".into(), Value::from(receipt.tool.clone()));
    body.insert("argsHash".into(), Value::from(receipt.args_hash.clone()));
    body.insert(
        "slotWatermark".into(),
        receipt
            .slot_watermark
            .map(Value::from)
            .unwrap_or(Value::Null),
    );
    body.insert(
        "coverageHash".into(),
        receipt
            .coverage_hash
            .clone()
            .map(Value::from)
            .unwrap_or(Value::Null),
    );
    body.insert(
        "resultSha256".into(),
        Value::from(receipt.result_sha256.clone()),
    );
    body.insert("issuedAt".into(), Value::from(receipt.issued_at.clone()));

    let canonical = canonical_json(&Value::Object(body));
    vk.verify(canonical.as_bytes(), &sig).is_ok()
}

/// Verifies both the Ed25519 receipt signature and the canonical `resultSha256` digest.
pub fn verify_tool_result_receipt(
    content: &Value,
    structured_content: &Value,
    receipt: &McpReceipt,
    public_key_pem: &str,
) -> bool {
    if !verify_receipt(receipt, public_key_pem) {
        return false;
    }
    let Some(sc_obj) = structured_content.as_object() else {
        return false;
    };
    let mut sc_clean = sc_obj.clone();
    sc_clean.remove("receipt");
    let mut combined = Map::new();
    combined.insert("content".into(), content.clone());
    combined.insert("structuredContent".into(), Value::Object(sc_clean));
    sha256_hex(canonical_json(&Value::Object(combined)).as_bytes()) == receipt.result_sha256
}
