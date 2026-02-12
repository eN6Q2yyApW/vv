use anyhow::{Result, anyhow};
use serde_json::{Value, json};

use crate::config::ClientKind;
use crate::model::{Node, NodeProtocol, NodeTransport, TlsSetting, TransportType};

pub trait ClientAdapter {
    fn kind(&self) -> ClientKind;
    fn supported_protocols(&self) -> &'static [NodeProtocol];
    fn unsupported_reason(&self, node: &Node) -> Option<String> {
        if self.supported_protocols().contains(&node.protocol) {
            None
        } else {
            Some(format!(
                "client {:?} does not support protocol {:?}",
                self.kind(),
                node.protocol
            ))
        }
    }
    fn validate_node(&self, node: &Node) -> Result<()> {
        if let Some(reason) = self.unsupported_reason(node) {
            return Err(anyhow!(reason));
        }
        Ok(())
    }
    fn node_to_outbound(&self, node: &Node) -> Result<Value>;
}

pub struct V2rayAdapter;
pub struct SingboxAdapter;

impl V2rayAdapter {
    fn stream_settings(transport: &NodeTransport) -> Value {
        let network = match transport.transport_type {
            TransportType::Ws => "ws",
            TransportType::Grpc => "grpc",
            TransportType::Quic => "quic",
            TransportType::Udp => "udp",
            TransportType::H2 => "h2",
            TransportType::Tcp => "tcp",
        };

        let mut out = json!({
            "network": network,
        });

        if let Some(tls) = &transport.tls {
            if tls.enable {
                if let Some(obj) = out.as_object_mut() {
                    obj.insert("security".to_string(), Value::String("tls".to_string()));
                    obj.insert("tlsSettings".to_string(), tls_settings_to_value(tls));
                }
            }
        }

        match transport.transport_type {
            TransportType::Ws => {
                if let Some(obj) = out.as_object_mut() {
                    obj.insert(
                        "wsSettings".to_string(),
                        json!({
                            "path": transport.path.clone().unwrap_or_else(|| "/".to_string()),
                            "headers": {
                                "Host": transport.host.clone().unwrap_or_default()
                            }
                        }),
                    );
                }
            }
            TransportType::Grpc => {
                if let Some(obj) = out.as_object_mut() {
                    obj.insert(
                        "grpcSettings".to_string(),
                        json!({
                            "serviceName": transport.path.clone().unwrap_or_default()
                        }),
                    );
                }
            }
            _ => {}
        }

        out
    }
}

fn tls_settings_to_value(tls: &TlsSetting) -> Value {
    json!({
        "allowInsecure": tls.allow_insecure,
        "serverName": tls.sni.clone().unwrap_or_default(),
        "alpn": tls.alpn,
    })
}

impl ClientAdapter for V2rayAdapter {
    fn kind(&self) -> ClientKind {
        ClientKind::V2ray
    }

    fn supported_protocols(&self) -> &'static [NodeProtocol] {
        static SUPPORTED: &[NodeProtocol] = &[
            NodeProtocol::Vmess,
            NodeProtocol::Vless,
            NodeProtocol::Trojan,
            NodeProtocol::Shadowsocks,
        ];
        SUPPORTED
    }

    fn node_to_outbound(&self, node: &Node) -> Result<Value> {
        self.validate_node(node)?;
        let tag = format!("node-{}", node.id);

        let stream_settings = Self::stream_settings(&node.transport);
        let secret = node.auth.secret.clone().unwrap_or_default();

        let out = match node.protocol {
            NodeProtocol::Vmess => {
                let cipher = node
                    .auth
                    .cipher
                    .clone()
                    .unwrap_or_else(|| "auto".to_string());
                json!({
                    "tag": tag,
                    "protocol": "vmess",
                    "settings": {
                        "vnext": [{
                            "address": node.server,
                            "port": node.port,
                            "users": [{
                                "id": secret,
                                "alterId": 0,
                                "security": cipher
                            }]
                        }]
                    },
                    "streamSettings": stream_settings
                })
            }
            NodeProtocol::Vless => {
                json!({
                    "tag": tag,
                    "protocol": "vless",
                    "settings": {
                        "vnext": [{
                            "address": node.server,
                            "port": node.port,
                            "users": [{
                                "id": secret,
                                "encryption": node.auth.cipher.clone().unwrap_or_else(|| "none".to_string())
                            }]
                        }]
                    },
                    "streamSettings": stream_settings
                })
            }
            NodeProtocol::Trojan => {
                json!({
                    "tag": tag,
                    "protocol": "trojan",
                    "settings": {
                        "servers": [{
                            "address": node.server,
                            "port": node.port,
                            "password": secret
                        }]
                    },
                    "streamSettings": stream_settings
                })
            }
            NodeProtocol::Shadowsocks => {
                json!({
                    "tag": tag,
                    "protocol": "shadowsocks",
                    "settings": {
                        "servers": [{
                            "address": node.server,
                            "port": node.port,
                            "method": node.auth.cipher.clone().unwrap_or_else(|| "aes-128-gcm".to_string()),
                            "password": secret
                        }]
                    }
                })
            }
            _ => return Err(anyhow!("unsupported protocol for v2ray adapter")),
        };

        Ok(out)
    }
}

impl ClientAdapter for SingboxAdapter {
    fn kind(&self) -> ClientKind {
        ClientKind::Singbox
    }

    fn supported_protocols(&self) -> &'static [NodeProtocol] {
        &[]
    }

    fn unsupported_reason(&self, _node: &Node) -> Option<String> {
        Some("client singbox is not implemented yet".to_string())
    }

    fn validate_node(&self, _node: &Node) -> Result<()> {
        Err(anyhow!("client singbox is not implemented yet"))
    }

    fn node_to_outbound(&self, _node: &Node) -> Result<Value> {
        Err(anyhow!("client singbox is not implemented yet"))
    }
}

pub fn adapter_for(kind: &ClientKind) -> Box<dyn ClientAdapter> {
    match kind {
        ClientKind::V2ray => Box::new(V2rayAdapter),
        ClientKind::Singbox => Box::new(SingboxAdapter),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Node, NodeAuth, NodeMetadata, NodeProtocol};

    fn sample_node(protocol: NodeProtocol) -> Node {
        Node {
            id: "id-1".to_string(),
            name: "node-1".to_string(),
            protocol,
            server: "1.1.1.1".to_string(),
            port: 443,
            auth: NodeAuth {
                secret: Some("secret".to_string()),
                cipher: Some("auto".to_string()),
            },
            transport: Default::default(),
            extra: serde_json::json!({}),
            metadata: NodeMetadata::new(
                "man".to_string(),
                "h1".to_string(),
                "h2".to_string(),
                "h3".to_string(),
            ),
        }
    }

    #[test]
    fn v2ray_adapter_accepts_core_protocols() {
        let adapter = V2rayAdapter;
        assert!(
            adapter
                .validate_node(&sample_node(NodeProtocol::Vmess))
                .is_ok()
        );
        assert!(
            adapter
                .validate_node(&sample_node(NodeProtocol::Vless))
                .is_ok()
        );
        assert!(
            adapter
                .validate_node(&sample_node(NodeProtocol::Trojan))
                .is_ok()
        );
        assert!(
            adapter
                .validate_node(&sample_node(NodeProtocol::Shadowsocks))
                .is_ok()
        );
    }

    #[test]
    fn singbox_adapter_is_explicitly_unimplemented() {
        let adapter = SingboxAdapter;
        let err = adapter
            .validate_node(&sample_node(NodeProtocol::Vmess))
            .unwrap_err()
            .to_string();
        assert!(err.contains("not implemented"));
    }
}
