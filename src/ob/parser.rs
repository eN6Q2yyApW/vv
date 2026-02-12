use std::collections::HashMap;

use crate::ob::data::*;
use anyhow::{Result, anyhow};
use base64::prelude::*;
use once_cell::sync::Lazy;

// Parser function type alias
pub(crate) type ParserFn = fn(&str) -> Result<UniOutbound>;

// Statically initialized map from SubType to parser function
pub(crate) static PARSERS: Lazy<HashMap<SubType, ParserFn>> = Lazy::new(|| {
    let mut m: HashMap<SubType, ParserFn> = HashMap::new();
    m.insert(SubType::VMess, parse_vmess as ParserFn);
    m.insert(SubType::VLess, parse_vless as ParserFn);
    m.insert(SubType::Trojan, parse_trojan as ParserFn);
    m.insert(SubType::SIP008, parse_sip008 as ParserFn);
    m
});

fn extract_field<T: serde::de::DeserializeOwned>(
    v: &serde_json::Value,
    field_name: &str,
) -> Result<T> {
    let field = v
        .get(field_name)
        .ok_or_else(|| anyhow!("field {} not found", field_name))?;
    serde_json::from_value(field.clone())
        .map_err(|e| anyhow!("field {} is invalid: {}", field_name, e))
}

/// Parse a vmess subscription URL into UniOutbound.
/// VMess link format comes from https://github.com/2dust/v2rayN/wiki/Description-of-VMess-share-link
pub(crate) fn parse_vmess(_sub_url: &str) -> Result<UniOutbound> {
    let sub_base64 = _sub_url
        .split("://")
        .last()
        .expect(format!("invalid vmess subscription URL: {}", _sub_url).as_str());

    let sub_raw = BASE64_STANDARD.decode(sub_base64)?;
    let sub_json_str = String::from_utf8(sub_raw)?;
    let sub_json: serde_json::Value = serde_json::from_str(&sub_json_str)?;

    // Extract transport settings
    let transport_type: String = extract_field(&sub_json, "net")?;
    let transport_setting = match transport_type.as_str() {
        "tcp" => TransportSetting::Tcp,
        "ws" => {
            let host: String = extract_field(&sub_json, "host")?;
            let host_list: Vec<String> = host.split(",").map(|s| s.to_string()).collect();
            let path = extract_field(&sub_json, "path")?;

            TransportSetting::Ws(Box::new(WsTransportSetting {
                hosts: host_list,
                path,
                ..Default::default()
            }))
        }
        "kcp" => {
            let setting = KcpTransportSetting {
                camouflage_type: extract_field(&sub_json, "type")?,
                seed: extract_field(&sub_json, "path")?,
            };
            TransportSetting::Kcp(Box::new(setting))
        }
        "quic" => {
            let key = extract_field(&sub_json, "key")?;
            let security = extract_field(&sub_json, "host")?;
            let camouflage_type = extract_field(&sub_json, "type")?;

            TransportSetting::Quic(Box::new(QuicTransportSetting {
                key,
                security,
                camouflage_type,
            }))
        }
        _ => {
            return Err(anyhow!(
                "unsupported transport type in vmess url: {}",
                transport_type
            ));
        }
    };

    // Extract TLS settings
    let tls_enabled: bool = extract_field::<String>(&sub_json, "tls")? == "tls";
    let tls_setting = if tls_enabled {
        Some(Box::new(TlsSetting {
            sni: extract_field(&sub_json, "sni")?,
            alpn: extract_field(&sub_json, "alpn")?,
            fingerprint: extract_field(&sub_json, "fp")?,
            allow_insecure: None,
        }))
    } else {
        None
    };

    let alter_id = extract_field(&sub_json, "aid")?;
    let protocol = ObProtocol::VMess(Box::new(VMessSetting {
        alter_id,
        ..Default::default()
    }));

    let name = extract_field(&sub_json, "ps")?;
    let address = extract_field(&sub_json, "add")?;
    let port = extract_field(&sub_json, "port")?;
    let password = extract_field(&sub_json, "id")?;
    let cipher = extract_field(&sub_json, "scy")?;

    Ok(UniOutbound {
        name,
        address,
        port,
        password,
        cipher,
        transport: ObTransport {
            settings: transport_setting,
            tls_setting,
        },
        protocol,
        ..Default::default()
    })
}

/// Parse a vless subscription URL into UniOutbound.
/// VLess link format is from https://github.com/XTLS/Xray-core/discussions/716
pub(crate) fn parse_vless(_sub_url: &str) -> Result<UniOutbound> {
    let (parsed_uri, fragments) = {
        // Fragments could be malformed in some implementation, if parse error, we extract fragment
        // by ourselves and let uriparse to handle rest parts.
        // We ensure fragment is uri decoded if it's valid.
        if let Ok(uri) = uriparse::URI::try_from(_sub_url) {
            let fragment = uri
                .fragment()
                .map(|s| {
                    let decoded = urlencoding::decode_binary(s.as_bytes());
                    String::from_utf8_lossy(&decoded).into_owned()
                })
                .unwrap_or(String::from(""));
            (uri, fragment)
        } else {
            let split = _sub_url.splitn(2, "#").collect::<Vec<_>>();
            let uri = uriparse::URI::try_from(split[0])
                .map_err(|e| anyhow!("failed to parse vless uri: {}", e))?;
            (
                uri,
                split
                    .get(1)
                    .map(|s| s.to_string())
                    .unwrap_or(String::from("")),
            )
        }
    };

    if !parsed_uri.scheme().eq("vless") {
        return Err(anyhow!(
            "uri scheme {} is not vless",
            parsed_uri.scheme().to_string()
        ));
    }

    // these fields need not further parsing
    let uuid = parsed_uri
        .username()
        .ok_or(anyhow!("username not found"))?
        .to_string();
    let remote_host = parsed_uri
        .host()
        .ok_or(anyhow!("host not found"))?
        .to_string();
    let remote_port = parsed_uri.port().ok_or(anyhow!("port not found"))?;
    let descriptive_text = fragments;



    Err(anyhow!("vless not implemented yet"))
}

pub(crate) fn parse_trojan(_sub_url: &str) -> Result<UniOutbound> {
    todo!("parse_trojan not implemented yet")
}

pub(crate) fn parse_sip008(_sub_url: &str) -> Result<UniOutbound> {
    todo!("parse_sip008 not implemented yet")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vmess_url_from_json(v: serde_json::Value) -> String {
        let j = v.to_string();
        let b64 = BASE64_STANDARD.encode(j);
        format!("vmess://{}", b64)
    }

    #[test]
    fn test_parse_vmess_ws_tls() {
        let v = serde_json::json!({
            "v": "2",
            "ps": "ws-tls node",
            "add": "example.com",
            "port": 443,
            "id": "uuid-1234",
            "aid": 0,
            "scy": "auto",
            "net": "ws",
            "type": "none",
            "host": "h1.example.com,h2.example.com",
            "path": "/ws",
            "tls": "tls",
            "sni": "sni.example.com",
            "alpn": ["h2","http/1.1"],
            "fp": "chrome"
        });
        let url = vmess_url_from_json(v);
        let out = parse_vmess(&url).expect("should parse");

        assert_eq!(out.name, "ws-tls node");
        assert_eq!(out.address, "example.com");
        assert_eq!(out.port, 443);
        assert_eq!(out.password, "uuid-1234");
        assert_eq!(out.cipher, "auto");

        // protocol
        match out.protocol {
            ObProtocol::VMess(setting) => {
                assert_eq!(setting.alter_id, 0);
            }
            _ => panic!("expected VMess protocol"),
        }

        // transport settings
        match out.transport.settings {
            TransportSetting::Ws(ws) => {
                assert_eq!(ws.path, "/ws");
                assert_eq!(
                    ws.hosts,
                    vec!["h1.example.com".to_string(), "h2.example.com".to_string()]
                );
            }
            other => panic!("expected ws, got {}", other.to_string()),
        }

        // tls
        let tls = out.transport.tls_setting.expect("tls should be set");
        assert_eq!(tls.sni, "sni.example.com");
        assert_eq!(tls.alpn, vec!["h2".to_string(), "http/1.1".to_string()]);
        assert_eq!(tls.fingerprint, "chrome");
    }

    #[test]
    fn test_parse_vmess_tcp_no_tls() {
        let v = serde_json::json!({
            "ps": "tcp node",
            "add": "1.2.3.4",
            "port": 80,
            "id": "uuid-0000",
            "aid": 1,
            "scy": "aes-128-gcm",
            "net": "tcp",
            "tls": ""
        });
        let url = vmess_url_from_json(v);
        let out = parse_vmess(&url).expect("should parse");
        assert_eq!(out.name, "tcp node");
        assert_eq!(out.address, "1.2.3.4");
        assert_eq!(out.port, 80);
        assert_eq!(out.password, "uuid-0000");
        assert_eq!(out.cipher, "aes-128-gcm");

        match out.transport.settings {
            TransportSetting::Tcp => {}
            _ => panic!("expected tcp->None transport"),
        }
        assert!(out.transport.tls_setting.is_none());

        match out.protocol {
            ObProtocol::VMess(setting) => assert_eq!(setting.alter_id, 1),
            _ => panic!("expected VMess"),
        }
    }

    #[test]
    fn test_parse_vmess_kcp() {
        let v = serde_json::json!({
            "ps": "kcp node",
            "add": "kcp.example",
            "port": 12345,
            "id": "uuid-kcp",
            "aid": 2,
            "scy": "auto",
            "net": "kcp",
            "type": "srtp",
            "path": "seed-string",
            "tls": ""
        });
        let url = vmess_url_from_json(v);
        let out = parse_vmess(&url).expect("should parse");
        match out.transport.settings {
            TransportSetting::Kcp(kcp) => {
                assert_eq!(kcp.camouflage_type, "srtp");
                assert_eq!(kcp.seed, "seed-string");
            }
            _ => panic!("expected kcp"),
        }
    }

    #[test]
    fn test_parse_vmess_quic() {
        let v = serde_json::json!({
            "ps": "quic node",
            "add": "quic.example",
            "port": 61234,
            "id": "uuid-quic",
            "aid": 3,
            "scy": "auto",
            "net": "quic",
            "type": "srtp",
            "host": "aes-128-gcm",
            "key": "mykey",
            "tls": ""
        });
        let url = vmess_url_from_json(v);
        let out = parse_vmess(&url).expect("should parse");
        match out.transport.settings {
            TransportSetting::Quic(q) => {
                assert_eq!(q.key, "mykey");
                assert_eq!(q.security, "aes-128-gcm");
                assert_eq!(q.camouflage_type, "srtp");
            }
            _ => panic!("expected quic"),
        }
    }

    #[test]
    fn test_parse_vmess_unsupported_transport() {
        let v = serde_json::json!({
            "ps": "bad",
            "add": "x",
            "port": 1,
            "id": "uuid",
            "aid": 0,
            "scy": "auto",
            "net": "grpc"
        });
        let url = vmess_url_from_json(v);
        let err = parse_vmess(&url).unwrap_err();
        let msg = format!("{}", err);
        assert!(msg.contains("unsupported transport type"));
    }

    #[test]
    fn test_uriparse() {
        let uri_str = "vless://uuid@test.com:9888?field1=value1#%E4%B8%8A%E6%B5%B7CN2";
        let uri = uriparse::URI::try_from(uri_str).unwrap();
        assert_eq!("vless", uri.scheme().to_string());
        assert_eq!("uuid", uri.username().unwrap().to_string());
        assert_eq!("test.com", uri.host().unwrap().to_string());
        assert_eq!(9888, uri.port().unwrap());
        assert_eq!("field1=value1", uri.query().unwrap());
        assert_eq!("%E4%B8%8A%E6%B5%B7CN2", uri.fragment().unwrap());
    }
}
