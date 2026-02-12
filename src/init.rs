use std::env;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use serde::Deserialize;

use crate::config::{AppConfig, ClientKind, SelectionMode};

const INIT_DEFAULT_V2RAY_BINARY: &str = "v2ray";
const INIT_DEFAULT_V2RAY_SOCKS_PORT: u16 = 1088;
const INIT_DEFAULT_V2RAY_HTTP_PORT: u16 = 1080;

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InitConfigOverrides {
    #[serde(default)]
    pub client: InitClientOverrides,
    #[serde(default)]
    pub v2ray: InitV2rayOverrides,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InitClientOverrides {
    pub kind: Option<ClientKind>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InitV2rayOverrides {
    pub binary: Option<String>,
    pub socks_port: Option<u16>,
    pub http_port: Option<u16>,
}

pub fn default_init_config() -> AppConfig {
    let mut config = AppConfig::default();
    config.client.kind = ClientKind::V2ray;
    config.compatibility.selection_mode = SelectionMode::Strict;
    config.v2ray.binary = resolve_default_v2ray_binary();
    config.v2ray.socks_port = INIT_DEFAULT_V2RAY_SOCKS_PORT;
    config.v2ray.http_port = INIT_DEFAULT_V2RAY_HTTP_PORT;
    config
}

pub fn load_init_overrides(
    init_config_json: Option<&str>,
    init_config_json_file: Option<&str>,
) -> Result<Option<InitConfigOverrides>> {
    if init_config_json.is_some() && init_config_json_file.is_some() {
        bail!("--init-config-json and --init-config-json-file cannot be used together");
    }

    if let Some(content) = init_config_json {
        return Ok(Some(parse_init_overrides_json(content)?));
    }

    if let Some(path) = init_config_json_file {
        let content = if path == "-" {
            let mut stdin_content = String::new();
            io::stdin()
                .read_to_string(&mut stdin_content)
                .context("read init config JSON from stdin")?;
            stdin_content
        } else {
            fs::read_to_string(path)
                .with_context(|| format!("read init config JSON from {}", path))?
        };
        return Ok(Some(parse_init_overrides_json(&content)?));
    }

    Ok(None)
}

pub fn parse_init_overrides_json(content: &str) -> Result<InitConfigOverrides> {
    serde_json::from_str(content).context("parse init config JSON")
}

pub fn prompt_init_overrides(base: &AppConfig) -> Result<InitConfigOverrides> {
    let client_kind = loop {
        let input = prompt_with_default(
            "client.kind [v2ray/singbox]",
            client_kind_label(&base.client.kind),
        )?;
        match parse_client_kind(&input) {
            Some(kind) => break kind,
            None => {
                eprintln!("invalid client.kind, expected one of: v2ray, singbox");
            }
        }
    };

    let v2ray_binary = loop {
        let input = prompt_with_default("v2ray.binary", base.v2ray.binary.as_str())?;
        if input.trim().is_empty() {
            eprintln!("v2ray.binary cannot be empty");
            continue;
        }
        break input;
    };

    let socks_port = loop {
        let input = prompt_with_default("v2ray.socks_port", &base.v2ray.socks_port.to_string())?;
        match input.parse::<u16>() {
            Ok(port) => break port,
            Err(_) => eprintln!("invalid v2ray.socks_port, expected integer in range 0..65535"),
        }
    };

    let http_port = loop {
        let input = prompt_with_default("v2ray.http_port", &base.v2ray.http_port.to_string())?;
        match input.parse::<u16>() {
            Ok(port) => break port,
            Err(_) => eprintln!("invalid v2ray.http_port, expected integer in range 0..65535"),
        }
    };

    Ok(InitConfigOverrides {
        client: InitClientOverrides {
            kind: Some(client_kind),
        },
        v2ray: InitV2rayOverrides {
            binary: Some(v2ray_binary),
            socks_port: Some(socks_port),
            http_port: Some(http_port),
        },
    })
}

pub fn build_init_config(
    mut base: AppConfig,
    overrides: Option<&InitConfigOverrides>,
) -> Result<AppConfig> {
    if let Some(overrides) = overrides {
        apply_overrides(&mut base, overrides);
    }
    base.normalize_path_fields();
    base.compatibility.selection_mode = SelectionMode::Strict;
    validate_init_config(&base)?;
    Ok(base)
}

pub fn print_init_summary(config: &AppConfig) {
    println!("config initialized with:");
    println!("  client.kind = {}", client_kind_label(&config.client.kind));
    println!(
        "  compatibility.selection_mode = {}",
        selection_mode_label(&config.compatibility.selection_mode)
    );
    println!("  v2ray.binary = {}", config.v2ray.binary);
    println!("  v2ray.socks_port = {}", config.v2ray.socks_port);
    println!("  v2ray.http_port = {}", config.v2ray.http_port);
}

pub fn resolve_default_v2ray_binary() -> String {
    find_binary_in_path(INIT_DEFAULT_V2RAY_BINARY)
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| INIT_DEFAULT_V2RAY_BINARY.to_string())
}

fn apply_overrides(config: &mut AppConfig, overrides: &InitConfigOverrides) {
    if let Some(kind) = overrides.client.kind.clone() {
        config.client.kind = kind;
    }
    if let Some(binary) = overrides.v2ray.binary.clone() {
        config.v2ray.binary = binary;
    }
    if let Some(socks_port) = overrides.v2ray.socks_port {
        config.v2ray.socks_port = socks_port;
    }
    if let Some(http_port) = overrides.v2ray.http_port {
        config.v2ray.http_port = http_port;
    }
}

fn validate_init_config(config: &AppConfig) -> Result<()> {
    if config.v2ray.binary.trim().is_empty() {
        return Err(anyhow!("v2ray.binary cannot be empty"));
    }
    Ok(())
}

fn prompt_with_default(label: &str, default_value: &str) -> Result<String> {
    eprint!("{} [{}]: ", label, default_value);
    io::stderr().flush()?;

    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Ok(default_value.to_string());
    }
    Ok(trimmed.to_string())
}

fn parse_client_kind(input: &str) -> Option<ClientKind> {
    match input.trim().to_ascii_lowercase().as_str() {
        "v2ray" => Some(ClientKind::V2ray),
        "singbox" | "sing-box" => Some(ClientKind::Singbox),
        _ => None,
    }
}

fn client_kind_label(kind: &ClientKind) -> &'static str {
    match kind {
        ClientKind::V2ray => "v2ray",
        ClientKind::Singbox => "singbox",
    }
}

fn selection_mode_label(mode: &SelectionMode) -> &'static str {
    match mode {
        SelectionMode::Strict => "strict",
        SelectionMode::Defer => "defer",
    }
}

fn find_binary_in_path(binary_name: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH")?;
    for dir in env::split_paths(&path) {
        for candidate_name in candidate_binary_names(binary_name) {
            let candidate = dir.join(&candidate_name);
            if is_executable_file(&candidate) {
                return Some(canonical_or_original(&candidate));
            }
        }
    }
    None
}

#[cfg(windows)]
fn candidate_binary_names(binary_name: &str) -> Vec<String> {
    let mut names = vec![binary_name.to_string()];
    let ext = Path::new(binary_name)
        .extension()
        .and_then(|x| x.to_str())
        .map(|x| x.to_ascii_lowercase());
    if ext.is_none() {
        let pathext = env::var("PATHEXT").unwrap_or_else(|_| ".EXE;.CMD;.BAT;.COM".to_string());
        for suffix in pathext.split(';') {
            let suffix = suffix.trim();
            if suffix.is_empty() {
                continue;
            }
            names.push(format!("{}{}", binary_name, suffix));
        }
    }
    names
}

#[cfg(not(windows))]
fn candidate_binary_names(binary_name: &str) -> Vec<String> {
    vec![binary_name.to_string()]
}

fn is_executable_file(path: &Path) -> bool {
    path.is_file()
}

fn canonical_or_original(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_init_overrides_rejects_unknown_keys() {
        let raw = r#"{"client":{"kind":"v2ray"},"extra":1}"#;
        let err = parse_init_overrides_json(raw).expect_err("expected parse error");
        let details = format!("{:#}", err);
        assert!(details.contains("unknown field") || details.contains("extra"));
    }

    #[test]
    fn build_init_config_applies_overrides_and_forces_strict() {
        let base = AppConfig::default();
        let overrides = parse_init_overrides_json(
            r#"{"client":{"kind":"singbox"},"v2ray":{"binary":"x","socks_port":1088,"http_port":1080}}"#,
        )
        .expect("valid overrides");
        let config = build_init_config(base, Some(&overrides)).expect("build config");
        assert_eq!(config.client.kind, ClientKind::Singbox);
        assert_eq!(config.v2ray.binary, "x");
        assert_eq!(config.v2ray.socks_port, 1088);
        assert_eq!(config.v2ray.http_port, 1080);
        assert_eq!(config.compatibility.selection_mode, SelectionMode::Strict);
    }

    #[test]
    fn build_init_config_expands_tilde_binary_path() {
        let mut base = AppConfig::default();
        base.v2ray.binary = "~/.local/bin/v2ray".to_string();

        let config = build_init_config(base, None).expect("build config");
        let expected = crate::config::expand_tilde_path("~/.local/bin/v2ray");
        assert_eq!(config.v2ray.binary, expected);
    }

    #[test]
    fn build_init_config_rejects_empty_binary() {
        let base = AppConfig::default();
        let overrides = parse_init_overrides_json(r#"{"v2ray":{"binary":"   "}}"#)
            .expect("valid override shape");
        let err = build_init_config(base, Some(&overrides)).expect_err("expected binary error");
        assert!(err.to_string().contains("v2ray.binary cannot be empty"));
    }
}
