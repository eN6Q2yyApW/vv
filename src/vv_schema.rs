use anyhow::{Context, Result, anyhow};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::model::{Node, NodeAuth, NodeMetadata, NodeProtocol, NodeTransport};

#[derive(Debug, Clone, Deserialize)]
struct VvOutboundV1 {
    schema_version: u32,
    name: String,
    protocol: NodeProtocol,
    server: String,
    port: u16,
    #[serde(default)]
    auth: NodeAuth,
    #[serde(default)]
    transport: NodeTransport,
    #[serde(default = "empty_object")]
    extensions: Value,
}

fn empty_object() -> Value {
    json!({})
}

fn sha256_hex(s: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(s.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn parse_vv_schema_json(raw: &str, source: &str) -> Result<Node> {
    let raw_value: Value = serde_json::from_str(raw).context("invalid vv schema json")?;
    let vv: VvOutboundV1 =
        serde_json::from_value(raw_value.clone()).context("invalid vv schema fields")?;

    if vv.schema_version != 1 {
        return Err(anyhow!(
            "unsupported vv schema version {}, expected 1",
            vv.schema_version
        ));
    }
    if vv.name.trim().is_empty() {
        return Err(anyhow!("vv schema field name is required"));
    }
    if vv.server.trim().is_empty() {
        return Err(anyhow!("vv schema field server is required"));
    }
    if !vv.extensions.is_object() {
        return Err(anyhow!("vv schema field extensions must be a JSON object"));
    }

    let node = Node {
        id: Uuid::new_v4().to_string(),
        name: vv.name.trim().to_string(),
        protocol: vv.protocol,
        server: vv.server.trim().to_string(),
        port: vv.port,
        auth: vv.auth,
        transport: vv.transport,
        extra: json!({
            "vv_schema": raw_value,
            "extensions": vv.extensions,
        }),
        metadata: NodeMetadata {
            source: source.to_string(),
            hash_full: sha256_hex(raw),
            hash_url: sha256_hex(&format!("{}:{}", vv.server.trim(), vv.port)),
            hash_name: sha256_hex(vv.name.trim()),
            updated_at: Utc::now().to_rfc3339(),
            deleted_at: None,
            latency: Default::default(),
        },
    };

    Ok(node)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_vv_schema_json_works() {
        let raw = r#"{
          "schema_version": 1,
          "name": "demo-vmess",
          "protocol": "vmess",
          "server": "example.com",
          "port": 443,
          "auth": { "secret": "uuid-1", "cipher": "auto" },
          "transport": {
            "type": "ws",
            "path": "/ws",
            "host": "cdn.example.com",
            "tls": { "enable": true, "allow_insecure": false, "sni": "example.com", "alpn": ["h2"] }
          },
          "extensions": {
            "v2ray": { "mux": { "enabled": true } }
          }
        }"#;

        let node = parse_vv_schema_json(raw, "man").unwrap();
        assert_eq!(node.name, "demo-vmess");
        assert_eq!(node.protocol, NodeProtocol::Vmess);
        assert_eq!(node.server, "example.com");
        assert_eq!(node.port, 443);
        assert_eq!(node.metadata.source, "man");
        assert!(node.extra.get("vv_schema").is_some());
    }

    #[test]
    fn parse_vv_schema_json_rejects_version() {
        let raw = r#"{
          "schema_version": 2,
          "name": "demo",
          "protocol": "vless",
          "server": "example.com",
          "port": 443
        }"#;
        let err = parse_vv_schema_json(raw, "man").unwrap_err();
        assert!(err.to_string().contains("unsupported vv schema version"));
    }

    #[test]
    fn parse_vv_schema_json_rejects_non_object_extensions() {
        let raw = r#"{
          "schema_version": 1,
          "name": "demo",
          "protocol": "trojan",
          "server": "example.com",
          "port": 443,
          "extensions": ["bad"]
        }"#;
        let err = parse_vv_schema_json(raw, "man").unwrap_err();
        assert!(err.to_string().contains("extensions must be a JSON object"));
    }
}
