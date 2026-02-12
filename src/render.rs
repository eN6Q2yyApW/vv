use anyhow::{Result, anyhow};
use serde_json::Value;

use crate::client::ClientAdapter;
use crate::model::Node;

pub const DEFAULT_V2RAY_TEMPLATE: &str = r#"{
  "log": {
    "loglevel": "warning"
  },
  "inbounds": [
    {
      "listen": "127.0.0.1",
      "port": {{SOCKS_PORT}},
      "protocol": "socks",
      "settings": {
        "udp": true
      }
    }
  ],
  "outbounds": {{OUTBOUNDS}},
  "routing": {
    "domainStrategy": "AsIs",
    "rules": []
  }
}
"#;

pub fn build_outbounds(adapter: &dyn ClientAdapter, nodes: &[Node]) -> Result<Vec<Value>> {
    let mut out = Vec::new();
    for n in nodes {
        out.push(adapter.node_to_outbound(n)?);
    }
    out.push(serde_json::json!({"tag": "direct", "protocol": "freedom"}));
    out.push(serde_json::json!({"tag": "blocked", "protocol": "blackhole"}));
    Ok(out)
}

pub fn render_v2ray_template(
    template: &str,
    outbounds: &[Value],
    socks_port: u16,
) -> Result<String> {
    if !template.contains("{{OUTBOUNDS}}") {
        return Err(anyhow!("template missing {{OUTBOUNDS}} placeholder"));
    }
    if !template.contains("{{SOCKS_PORT}}") {
        return Err(anyhow!("template missing {{SOCKS_PORT}} placeholder"));
    }

    let outbounds_json = serde_json::to_string_pretty(outbounds)?;
    Ok(template
        .replace("{{OUTBOUNDS}}", &outbounds_json)
        .replace("{{SOCKS_PORT}}", &socks_port.to_string()))
}
