use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum NodeProtocol {
    Vmess,
    Vless,
    Trojan,
    Shadowsocks,
    Hysteria2,
    Tuic,
    Socks,
    Http,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct NodeAuth {
    pub secret: Option<String>,
    pub cipher: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TransportType {
    Ws,
    Tcp,
    Grpc,
    Quic,
    Udp,
    H2,
}

impl Default for TransportType {
    fn default() -> Self {
        Self::Tcp
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TlsSetting {
    pub enable: bool,
    pub allow_insecure: bool,
    pub alpn: Vec<String>,
    pub sni: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct NodeTransport {
    #[serde(rename = "type")]
    pub transport_type: TransportType,
    pub path: Option<String>,
    pub host: Option<String>,
    pub tls: Option<TlsSetting>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LatencyInfo {
    pub tcp_ms: Option<u64>,
    pub http_ms: Option<u64>,
    pub tested_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeMetadata {
    pub source: String,
    pub hash_full: String,
    pub hash_url: String,
    pub hash_name: String,
    pub updated_at: String,
    pub deleted_at: Option<String>,
    pub latency: LatencyInfo,
}

impl NodeMetadata {
    pub fn new(source: String, hash_full: String, hash_url: String, hash_name: String) -> Self {
        Self {
            source,
            hash_full,
            hash_url,
            hash_name,
            updated_at: Utc::now().to_rfc3339(),
            deleted_at: None,
            latency: LatencyInfo::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Node {
    pub id: String,
    pub name: String,
    pub protocol: NodeProtocol,
    pub server: String,
    pub port: u16,
    pub auth: NodeAuth,
    pub transport: NodeTransport,
    pub extra: Value,
    pub metadata: NodeMetadata,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum GroupSource {
    Reserved,
    Sub,
    Man,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Group {
    pub name: String,
    pub source: GroupSource,
    pub members: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Subscription {
    pub name: String,
    pub url: String,
    pub last_updated: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SubscriptionsFile {
    pub subscriptions: Vec<Subscription>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GroupsFile {
    pub groups: Vec<Group>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct V2rayState {
    pub pid: Option<u32>,
    pub started_at: Option<String>,
    pub config_path: Option<String>,
    pub log_path: Option<String>,
}

impl Default for V2rayState {
    fn default() -> Self {
        Self {
            pid: None,
            started_at: None,
            config_path: None,
            log_path: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct NodeView {
    pub id: String,
    pub name: String,
    pub protocol: NodeProtocol,
    pub source: String,
    pub deleted: bool,
    pub supported_by_current_client: bool,
    pub unsupported_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct V2StatusView {
    pub running: bool,
    pub pid: Option<u32>,
    pub config_path: Option<String>,
    pub log_path: Option<String>,
}
