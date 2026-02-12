use std::collections::HashMap;
use log::info;
use anyhow::anyhow;
use serde_json::Value;
use strum_macros::EnumString;
use crate::ob::parser::PARSERS;

#[derive(Debug, EnumString, strum_macros::Display, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SubType {
    #[strum(to_string = "unknown")]
    Unknown,
    #[strum(to_string = "vmess")]
    VMess,
    #[strum(to_string = "vless")]
    VLess,
    #[strum(to_string = "trojan")]
    Trojan,
    #[strum(to_string = "shadowsocks")]
    SIP008,
}

pub fn detect_sub_type(sub_url: &str) -> SubType {
    if sub_url.starts_with("vmess://") {
        return SubType::VMess;
    }

    if sub_url.starts_with("vless://") {
        return SubType::VLess;
    }

    if sub_url.starts_with("trojan://") {
        return SubType::Trojan;
    }

    let json_content: Option<HashMap<String, Value>> =
        serde_json::from_str(sub_url).unwrap_or(None);
    if json_content.is_none() {
        return SubType::Unknown;
    }

    let json_content = json_content.unwrap();
    if json_content.contains_key("version")
        && json_content.contains_key("servers")
        && json_content["servers"].is_array()
    {
        return SubType::SIP008;
    }

    return SubType::Unknown;
}

#[derive(Debug, Default)]
pub struct VMessSetting {
    pub alter_id: u16,
    pub level: u8,
}

#[derive(Debug, Default)]
pub struct TrojanSetting {}

#[derive(Debug, Default, EnumString)]
pub enum ObProtocol {
    #[default]
    None,

    #[strum(serialize = "vmess")]
    VMess(Box<VMessSetting>),
    #[strum(serialize = "vless")]
    VLess,
    #[strum(serialize = "trojan")]
    Trojan,
    #[strum(serialize = "shadowsocks")]
    Shadowsocks,
}

#[derive(Debug, Default)]
pub struct KcpTransportSetting {
    pub camouflage_type: String,
    pub seed: String,
}

#[derive(Debug, Default)]
pub struct WsTransportSetting {
    pub hosts: Vec<String>,
    pub path: String,
    pub headers: HashMap<String, String>,
}

#[derive(Debug, Default)]
pub struct H2TransportSetting {
    pub host: Vec<String>,
    pub path: String,
    pub method: String,
    pub headers: HashMap<String, String>,
}

#[derive(Debug, Default)]
pub struct QuicTransportSetting {
    pub security: String,
    pub key: String,
    pub camouflage_type: String,
}

#[derive(Debug, Default)]
pub struct TcpTransportSetting {
    
}

#[derive(Debug, Default, strum_macros::Display)]
pub enum TransportSetting {
    #[default]
    #[strum(to_string = "tcp")]
    Tcp,
    #[strum(to_string = "ws")]
    Ws(Box<WsTransportSetting>),
    #[strum(to_string = "h2")]
    H2(Box<H2TransportSetting>),
    #[strum(to_string = "kcp")]
    Kcp(Box<KcpTransportSetting>),
    #[strum(to_string = "quic")]
    Quic(Box<QuicTransportSetting>),
}

#[derive(Debug, Default)]
pub struct TlsSetting {
    pub sni: String,
    pub alpn: Vec<String>,
    pub allow_insecure: Option<bool>,
    pub fingerprint: String,
}

#[derive(Debug, Default)]
pub struct ObTransport {
    pub settings: TransportSetting,
    pub tls_setting: Option<Box<TlsSetting>>,
}

/// UniOutbound is a middle layer data structure for outbound.
#[derive(Debug, Default)]
pub struct UniOutbound {
    pub name: String,
    pub protocol: ObProtocol,
    pub transport: ObTransport,

    pub address: String,
    pub port: u16,

    pub username: String,
    pub password: String,
    pub cipher: String,
}

impl UniOutbound {
    pub fn from(sub_url: &str) -> anyhow::Result<UniOutbound> {
        let sub_type = detect_sub_type(sub_url);
        info!("Detected sub type: {}", sub_type.to_string());

        if sub_type == SubType::Unknown {
            return Err(anyhow!(
                "Unknown subscription type, check the URL: {}",
                sub_url
            ));
        }

        PARSERS
            .get(&sub_type)
            .expect("subscription parser is missing")(sub_url)
    }
}