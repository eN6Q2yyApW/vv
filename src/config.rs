use std::path::PathBuf;

use anyhow::{Context, Result};
use log::debug;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ClientKind {
    V2ray,
    Singbox,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SelectionMode {
    Strict,
    Defer,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClientConfig {
    pub kind: ClientKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompatibilityConfig {
    pub selection_mode: SelectionMode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct V2rayConfig {
    pub binary: String,
    pub runtime_config_relpath: String,
    pub log_relpath: String,
    pub socks_port: u16,
    #[serde(default = "default_v2ray_http_port")]
    pub http_port: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TestConfig {
    pub default_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub client: ClientConfig,
    pub compatibility: CompatibilityConfig,
    pub v2ray: V2rayConfig,
    pub test: TestConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            client: ClientConfig {
                kind: ClientKind::V2ray,
            },
            compatibility: CompatibilityConfig {
                selection_mode: SelectionMode::Strict,
            },
            v2ray: V2rayConfig {
                binary: "v2ray".to_string(),
                runtime_config_relpath: "state/generated.v2ray.json".to_string(),
                log_relpath: "state/v2ray.log".to_string(),
                socks_port: 1088,
                http_port: default_v2ray_http_port(),
            },
            test: TestConfig {
                default_url: "https://www.google.com/generate_204".to_string(),
            },
        }
    }
}

fn default_v2ray_http_port() -> u16 {
    1080
}

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub home: PathBuf,
}

impl AppPaths {
    pub fn resolve() -> Result<Self> {
        log::debug!("resolving path...");

        if let Ok(vv_home) = std::env::var("VV_HOME") {
            if !vv_home.trim().is_empty() {
                debug!(
                    "VV_HOME is set to {:?}, will use it as configuration repo",
                    &vv_home
                );
                return Ok(Self {
                    home: PathBuf::from(vv_home),
                });
            } else {
                debug!("VV_HOME is set but empty, will use default value");
            }
        }

        Ok(Self {
            home: default_home_dir()?,
        })
    }

    pub fn config_path(&self) -> PathBuf {
        self.home.join("config.toml")
    }

    pub fn subs_path(&self) -> PathBuf {
        self.home.join("subs.toml")
    }

    pub fn groups_path(&self) -> PathBuf {
        self.home.join("groups.toml")
    }

    pub fn nodes_dir(&self) -> PathBuf {
        self.home.join("nodes")
    }

    pub fn state_dir(&self) -> PathBuf {
        self.home.join("state")
    }

    pub fn templates_dir(&self) -> PathBuf {
        self.home.join("templates")
    }

    pub fn template_path(&self) -> PathBuf {
        self.templates_dir().join("v2ray.json.tmpl")
    }

    pub fn sub_raw_dir(&self) -> PathBuf {
        self.state_dir().join("subs")
    }

    pub fn v2_state_path(&self) -> PathBuf {
        self.state_dir().join("v2ray.toml")
    }
}

fn default_home_dir() -> Result<PathBuf> {
    const APP_NAME: &str = "eN6Q2yyApW.vv";

    #[cfg(target_os = "windows")]
    {
        let appdata = std::env::var_os("APPDATA")
            .context("failed to resolve platform config directory: APPDATA is not set")?;
        return Ok(PathBuf::from(appdata).join(APP_NAME));
    }

    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME")
            .context("failed to resolve platform config directory: HOME is not set")?;
        return Ok(PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join(APP_NAME));
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        if let Some(xdg_config_home) = std::env::var_os("XDG_CONFIG_HOME") {
            return Ok(PathBuf::from(xdg_config_home).join(APP_NAME));
        }

        let home = std::env::var_os("HOME")
            .context("failed to resolve platform config directory: HOME is not set")?;
        return Ok(PathBuf::from(home).join(".config").join(APP_NAME));
    }
}
