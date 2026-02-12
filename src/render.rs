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
    },
    {
      "listen": "127.0.0.1",
      "port": {{HTTP_PORT}},
      "protocol": "http",
      "settings": {}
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
    http_port: u16,
) -> Result<String> {
    if !template.contains("{{OUTBOUNDS}}") {
        return Err(anyhow!("{}", "template missing {{OUTBOUNDS}} placeholder"));
    }
    if !template.contains("{{SOCKS_PORT}}") {
        return Err(anyhow!("{}", "template missing {{SOCKS_PORT}} placeholder"));
    }
    if !template.contains("{{HTTP_PORT}}") {
        return Err(anyhow!("{}", "template missing {{HTTP_PORT}} placeholder"));
    }

    let outbounds_json = serde_json::to_string_pretty(outbounds)?;
    Ok(template
        .replace("{{OUTBOUNDS}}", &outbounds_json)
        .replace("{{SOCKS_PORT}}", &socks_port.to_string())
        .replace("{{HTTP_PORT}}", &http_port.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_v2ray_template_replaces_http_port() {
        let outbounds = vec![serde_json::json!({"tag": "proxy", "protocol": "vmess"})];
        let rendered = render_v2ray_template(DEFAULT_V2RAY_TEMPLATE, &outbounds, 1088, 1080)
            .expect("template should render");

        assert!(rendered.contains("\"port\": 1088"));
        assert!(rendered.contains("\"port\": 1080"));
        assert!(rendered.contains("\"protocol\": \"http\""));
    }

    #[test]
    fn render_v2ray_template_requires_http_port_placeholder() {
        let template = r#"{"inbounds":[{"port":{{SOCKS_PORT}}}],"outbounds":{{OUTBOUNDS}}}"#;
        let outbounds = vec![serde_json::json!({"tag": "proxy", "protocol": "vmess"})];

        let err = render_v2ray_template(template, &outbounds, 1088, 1080)
            .expect_err("missing placeholder should fail");
        assert!(
            err.to_string()
                .contains("template missing {{HTTP_PORT}} placeholder")
        );
    }
}
