use std::env;
use std::path::{Path, PathBuf};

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

impl AppConfig {
    pub fn normalize_path_fields(&mut self) {
        self.v2ray.binary = expand_tilde_path(&self.v2ray.binary);
    }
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

pub fn expand_tilde_path(path: &str) -> String {
    expand_tilde_path_with_home(path, current_home_dir().as_deref())
}

fn expand_tilde_path_with_home(path: &str, home: Option<&Path>) -> String {
    if path == "~" {
        return home
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| path.to_string());
    }

    let suffix = path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\"));
    if let Some(suffix) = suffix {
        if let Some(home) = home {
            let mut expanded = home.to_path_buf();
            if !suffix.is_empty() {
                expanded.push(suffix);
            }
            return expanded.to_string_lossy().to_string();
        }
    }

    path.to_string()
}

fn current_home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Some(user_profile) = env::var_os("USERPROFILE") {
            return Some(PathBuf::from(user_profile));
        }
        let home_drive = env::var_os("HOMEDRIVE")?;
        let home_path = env::var_os("HOMEPATH")?;
        return Some(PathBuf::from(home_drive).join(home_path));
    }

    #[cfg(not(windows))]
    {
        env::var_os("HOME").map(PathBuf::from)
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expand_tilde_path_expands_root_and_nested_paths() {
        let home = Path::new("/tmp/vv-home");
        assert_eq!(expand_tilde_path_with_home("~", Some(home)), "/tmp/vv-home");
        assert_eq!(
            expand_tilde_path_with_home("~/bin/v2ray", Some(home)),
            "/tmp/vv-home/bin/v2ray"
        );
    }

    #[test]
    fn expand_tilde_path_leaves_non_tilde_and_tilde_user_unchanged() {
        let home = Path::new("/tmp/vv-home");
        assert_eq!(
            expand_tilde_path_with_home("state/generated.v2ray.json", Some(home)),
            "state/generated.v2ray.json"
        );
        assert_eq!(
            expand_tilde_path_with_home("~someone/bin/v2ray", Some(home)),
            "~someone/bin/v2ray"
        );
    }

    #[test]
    fn expand_tilde_path_leaves_input_unchanged_without_home() {
        assert_eq!(expand_tilde_path_with_home("~", None), "~");
        assert_eq!(
            expand_tilde_path_with_home("~/bin/v2ray", None),
            "~/bin/v2ray"
        );
    }

    #[test]
    fn normalize_path_fields_expands_only_absolute_path_fields() {
        let mut config = AppConfig::default();
        config.v2ray.binary = "~/.local/bin/v2ray".to_string();
        config.v2ray.runtime_config_relpath = "~/generated.json".to_string();
        config.v2ray.log_relpath = "~/logs/v2ray.log".to_string();

        // Only absolute-path style config fields should be normalized.
        let before = config.clone();
        config.normalize_path_fields();

        if let Some(home) = current_home_dir() {
            let home_s = home.to_string_lossy().to_string();
            assert!(config.v2ray.binary.starts_with(&home_s));
        } else {
            assert_eq!(config.v2ray.binary, before.v2ray.binary);
        }
        assert_eq!(
            config.v2ray.runtime_config_relpath,
            before.v2ray.runtime_config_relpath
        );
        assert_eq!(config.v2ray.log_relpath, before.v2ray.log_relpath);
    }
}
