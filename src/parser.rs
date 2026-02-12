use std::collections::HashMap;

use anyhow::{Context, Result, anyhow};
use base64::{Engine, engine::general_purpose};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use url::Url;
use uuid::Uuid;

use crate::model::{
    Node, NodeAuth, NodeMetadata, NodeProtocol, NodeTransport, TlsSetting, TransportType,
};

fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339()
}

fn sha256_hex(s: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(s.as_bytes());
    hex::encode(hasher.finalize())
}

fn safe_b64_decode(raw: &str) -> Result<Vec<u8>> {
    let mut candidates = vec![raw.to_string()];
    if raw.len() % 4 != 0 {
        let mut padded = raw.to_string();
        while padded.len() % 4 != 0 {
            padded.push('=');
        }
        candidates.push(padded);
    }

    for c in candidates {
        if let Ok(v) = general_purpose::STANDARD.decode(&c) {
            return Ok(v);
        }
        if let Ok(v) = general_purpose::URL_SAFE.decode(&c) {
            return Ok(v);
        }
        if let Ok(v) = general_purpose::URL_SAFE_NO_PAD.decode(&c) {
            return Ok(v);
        }
    }
    Err(anyhow!("failed to decode base64 payload"))
}

fn parse_transport(params: &HashMap<String, String>) -> NodeTransport {
    let transport_type = match params.get("type").map(|s| s.as_str()) {
        Some("ws") => TransportType::Ws,
        Some("grpc") => TransportType::Grpc,
        Some("quic") => TransportType::Quic,
        Some("udp") => TransportType::Udp,
        Some("h2") => TransportType::H2,
        _ => TransportType::Tcp,
    };

    let tls = match params.get("security").map(|v| v.as_str()) {
        Some("tls") | Some("reality") => Some(TlsSetting {
            enable: true,
            allow_insecure: params
                .get("allowInsecure")
                .map(|v| v == "1" || v == "true")
                .unwrap_or(false),
            alpn: params
                .get("alpn")
                .map(|v| v.split(',').map(|s| s.trim().to_string()).collect())
                .unwrap_or_default(),
            sni: params.get("sni").cloned(),
        }),
        _ => None,
    };

    NodeTransport {
        transport_type,
        path: params.get("path").cloned(),
        host: params
            .get("host")
            .or_else(|| params.get("authority"))
            .cloned(),
        tls,
    }
}

fn finalize_node(mut node: Node, source: &str, raw_for_hash: &str, url_identity: &str) -> Node {
    let hash_full = sha256_hex(raw_for_hash);
    let hash_url = sha256_hex(url_identity);
    let hash_name = sha256_hex(&node.name);
    node.metadata = NodeMetadata {
        source: source.to_string(),
        hash_full,
        hash_url,
        hash_name,
        updated_at: now_rfc3339(),
        deleted_at: None,
        latency: Default::default(),
    };
    node
}

fn parse_vmess(link: &str, source: &str) -> Result<Node> {
    let payload = link
        .strip_prefix("vmess://")
        .ok_or_else(|| anyhow!("invalid vmess link"))?;
    let decoded = safe_b64_decode(payload)?;
    let json: Value = serde_json::from_slice(&decoded).context("invalid vmess json payload")?;

    let name = json
        .get("ps")
        .and_then(|v| v.as_str())
        .unwrap_or("vmess")
        .to_string();
    let server = json
        .get("add")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow!("vmess field add missing"))?
        .to_string();
    let port = if let Some(p) = json.get("port").and_then(|v| v.as_u64()) {
        p as u16
    } else if let Some(p) = json.get("port").and_then(|v| v.as_str()) {
        p.parse::<u16>()
            .map_err(|_| anyhow!("vmess field port invalid"))?
    } else {
        return Err(anyhow!("vmess field port missing"));
    };

    let transport_type = match json.get("net").and_then(|v| v.as_str()).unwrap_or("tcp") {
        "ws" => TransportType::Ws,
        "grpc" => TransportType::Grpc,
        "quic" => TransportType::Quic,
        "kcp" | "tcp" => TransportType::Tcp,
        _ => TransportType::Tcp,
    };

    let tls_enabled = json.get("tls").and_then(|v| v.as_str()) == Some("tls");
    let tls = if tls_enabled {
        Some(TlsSetting {
            enable: true,
            allow_insecure: false,
            alpn: json
                .get("alpn")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default(),
            sni: json
                .get("sni")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
        })
    } else {
        None
    };

    let node = Node {
        id: Uuid::new_v4().to_string(),
        name,
        protocol: NodeProtocol::Vmess,
        server,
        port,
        auth: NodeAuth {
            secret: json
                .get("id")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            cipher: json
                .get("scy")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
        },
        transport: NodeTransport {
            transport_type,
            path: json
                .get("path")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            host: json
                .get("host")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            tls,
        },
        extra: json,
        metadata: NodeMetadata::new(
            "".to_string(),
            "".to_string(),
            "".to_string(),
            "".to_string(),
        ),
    };

    let url_identity = format!("{}:{}", node.server, node.port);
    Ok(finalize_node(node, source, link, &url_identity))
}

fn decode_fragment(fragment: Option<&str>) -> String {
    fragment
        .map(|f| {
            let bytes = urlencoding::decode_binary(f.as_bytes());
            String::from_utf8_lossy(&bytes).to_string()
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unnamed".to_string())
}

fn parse_vless(link: &str, source: &str) -> Result<Node> {
    let parsed = Url::parse(link).context("invalid vless url")?;
    if parsed.scheme() != "vless" {
        return Err(anyhow!("invalid scheme for vless: {}", parsed.scheme()));
    }

    let params: HashMap<String, String> = parsed.query_pairs().into_owned().collect();
    let node = Node {
        id: Uuid::new_v4().to_string(),
        name: decode_fragment(parsed.fragment()),
        protocol: NodeProtocol::Vless,
        server: parsed
            .host_str()
            .ok_or_else(|| anyhow!("vless host missing"))?
            .to_string(),
        port: parsed
            .port_or_known_default()
            .ok_or_else(|| anyhow!("vless port missing"))? as u16,
        auth: NodeAuth {
            secret: Some(parsed.username().to_string()),
            cipher: params.get("encryption").cloned(),
        },
        transport: parse_transport(&params),
        extra: serde_json::to_value(&params)?,
        metadata: NodeMetadata::new(
            "".to_string(),
            "".to_string(),
            "".to_string(),
            "".to_string(),
        ),
    };

    let url_identity = format!("{}:{}", node.server, node.port);
    Ok(finalize_node(node, source, link, &url_identity))
}

fn parse_trojan(link: &str, source: &str) -> Result<Node> {
    let parsed = Url::parse(link).context("invalid trojan url")?;
    if parsed.scheme() != "trojan" {
        return Err(anyhow!("invalid scheme for trojan: {}", parsed.scheme()));
    }

    let params: HashMap<String, String> = parsed.query_pairs().into_owned().collect();
    let node = Node {
        id: Uuid::new_v4().to_string(),
        name: decode_fragment(parsed.fragment()),
        protocol: NodeProtocol::Trojan,
        server: parsed
            .host_str()
            .ok_or_else(|| anyhow!("trojan host missing"))?
            .to_string(),
        port: parsed
            .port_or_known_default()
            .ok_or_else(|| anyhow!("trojan port missing"))? as u16,
        auth: NodeAuth {
            secret: Some(parsed.username().to_string()),
            cipher: None,
        },
        transport: parse_transport(&params),
        extra: serde_json::to_value(&params)?,
        metadata: NodeMetadata::new(
            "".to_string(),
            "".to_string(),
            "".to_string(),
            "".to_string(),
        ),
    };

    let url_identity = format!("{}:{}", node.server, node.port);
    Ok(finalize_node(node, source, link, &url_identity))
}

fn parse_ss(link: &str, source: &str) -> Result<Node> {
    let raw = link
        .strip_prefix("ss://")
        .ok_or_else(|| anyhow!("invalid ss link"))?;

    let (before_frag, frag) = raw.split_once('#').map_or((raw, ""), |(a, b)| (a, b));
    let name = decode_fragment((!frag.is_empty()).then_some(frag));

    let before_q = before_frag.split('?').next().unwrap_or(before_frag);

    let resolved = if before_q.contains('@') {
        before_q.to_string()
    } else {
        let decoded = safe_b64_decode(before_q)?;
        String::from_utf8(decoded).context("invalid ss base64 userinfo")?
    };

    let (userinfo, hostport) = resolved
        .split_once('@')
        .ok_or_else(|| anyhow!("invalid ss link, missing @"))?;
    let (cipher, secret) = userinfo
        .split_once(':')
        .ok_or_else(|| anyhow!("invalid ss userinfo"))?;
    let (server, port_s) = hostport
        .rsplit_once(':')
        .ok_or_else(|| anyhow!("invalid ss host:port"))?;

    let port = port_s.parse::<u16>().context("invalid ss port")?;

    let node = Node {
        id: Uuid::new_v4().to_string(),
        name,
        protocol: NodeProtocol::Shadowsocks,
        server: server.to_string(),
        port,
        auth: NodeAuth {
            secret: Some(secret.to_string()),
            cipher: Some(cipher.to_string()),
        },
        transport: NodeTransport::default(),
        extra: Value::Object(Map::new()),
        metadata: NodeMetadata::new(
            "".to_string(),
            "".to_string(),
            "".to_string(),
            "".to_string(),
        ),
    };

    let url_identity = format!("{}:{}", node.server, node.port);
    Ok(finalize_node(node, source, link, &url_identity))
}

pub fn parse_share_link(link: &str, source: &str) -> Result<Node> {
    if link.starts_with("vmess://") {
        return parse_vmess(link, source);
    }
    if link.starts_with("vless://") {
        return parse_vless(link, source);
    }
    if link.starts_with("trojan://") {
        return parse_trojan(link, source);
    }
    if link.starts_with("ss://") {
        return parse_ss(link, source);
    }
    Err(anyhow!("unsupported share link: {}", link))
}

fn parse_sip008(raw: &str, source: &str) -> Result<Vec<Node>> {
    let v: Value = serde_json::from_str(raw).context("invalid sip008 json")?;
    let arr = v
        .get("servers")
        .and_then(|x| x.as_array())
        .ok_or_else(|| anyhow!("sip008 missing servers"))?;

    let mut out = Vec::new();
    for s in arr {
        let server = s
            .get("server")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("sip008 server missing"))?;
        let port = s
            .get("server_port")
            .and_then(|v| v.as_u64())
            .ok_or_else(|| anyhow!("sip008 server_port missing"))? as u16;
        let method = s
            .get("method")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("sip008 method missing"))?;
        let password = s
            .get("password")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("sip008 password missing"))?;

        let name = s
            .get("remarks")
            .and_then(|v| v.as_str())
            .unwrap_or("sip008")
            .to_string();

        let mut extra = Map::new();
        if let Some(plugin) = s.get("plugin") {
            extra.insert("plugin".to_string(), plugin.clone());
        }
        if let Some(plugin_opts) = s.get("plugin_opts") {
            extra.insert("plugin_opts".to_string(), plugin_opts.clone());
        }

        let node = Node {
            id: Uuid::new_v4().to_string(),
            name,
            protocol: NodeProtocol::Shadowsocks,
            server: server.to_string(),
            port,
            auth: NodeAuth {
                secret: Some(password.to_string()),
                cipher: Some(method.to_string()),
            },
            transport: NodeTransport::default(),
            extra: Value::Object(extra),
            metadata: NodeMetadata::new(
                "".to_string(),
                "".to_string(),
                "".to_string(),
                "".to_string(),
            ),
        };

        out.push(finalize_node(
            node,
            source,
            &serde_json::to_string(s).unwrap_or_default(),
            &format!("{}:{}", server, port),
        ));
    }

    Ok(out)
}

fn normalize_subscription_lines(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    let looks_like_single_line_b64 = !trimmed.contains("://")
        && !trimmed.contains('\n')
        && trimmed.chars().all(|c| {
            c.is_ascii_alphanumeric() || c == '+' || c == '/' || c == '=' || c == '-' || c == '_'
        });

    if looks_like_single_line_b64 {
        if let Ok(decoded) = safe_b64_decode(trimmed) {
            if let Ok(s) = String::from_utf8(decoded) {
                if s.contains("://") {
                    return s;
                }
            }
        }
    }

    trimmed.to_string()
}

pub fn parse_subscription_payload(raw: &str, source: &str) -> Result<Vec<Node>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }

    if trimmed.starts_with('{') {
        if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
            if v.get("version").is_some() && v.get("servers").and_then(|x| x.as_array()).is_some() {
                return parse_sip008(trimmed, source);
            }
        }
    }

    let normalized = normalize_subscription_lines(trimmed);
    let mut out = Vec::new();
    for line in normalized.lines() {
        let link = line.trim();
        if link.is_empty() {
            continue;
        }
        if let Ok(node) = parse_share_link(link, source) {
            out.push(node);
        }
    }

    if out.is_empty() {
        return Err(anyhow!("no valid node parsed from subscription payload"));
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_ss_share_link_works() {
        let node = parse_share_link("ss://aes-128-gcm:pass@1.1.1.1:8388#demo", "man").unwrap();
        assert_eq!(node.protocol, NodeProtocol::Shadowsocks);
        assert_eq!(node.name, "demo");
        assert_eq!(node.server, "1.1.1.1");
        assert_eq!(node.port, 8388);
        assert_eq!(node.metadata.source, "man");
    }

    #[test]
    fn parse_subscription_payload_supports_base64_bundle() {
        let raw_links =
            "ss://aes-128-gcm:pass@1.1.1.1:8388#demo-1\nss://aes-128-gcm:pass@2.2.2.2:8388#demo-2";
        let encoded = base64::engine::general_purpose::STANDARD.encode(raw_links);
        let nodes = parse_subscription_payload(&encoded, "sub:test").unwrap();
        assert_eq!(nodes.len(), 2);
        assert!(nodes.iter().all(|n| n.metadata.source == "sub:test"));
    }
}
