use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::config::{AppConfig, AppPaths};
use crate::model::{Group, GroupSource, GroupsFile, Node, SubscriptionsFile, V2rayState};

fn atomic_write(path: &Path, content: &[u8]) -> Result<()> {
    let tmp = path.with_extension("tmp");
    {
        let mut f =
            fs::File::create(&tmp).with_context(|| format!("create temp file {:?}", tmp))?;
        f.write_all(content)
            .with_context(|| format!("write temp file {:?}", tmp))?;
        f.sync_all()
            .with_context(|| format!("sync temp file {:?}", tmp))?;
    }
    fs::rename(&tmp, path).with_context(|| format!("rename {:?} -> {:?}", tmp, path))?;
    Ok(())
}

#[derive(Debug, Clone)]
pub struct Store {
    pub paths: AppPaths,
}

impl Store {
    pub fn new(paths: AppPaths) -> Self {
        Self { paths }
    }

    pub fn is_layout_initialized(&self) -> bool {
        self.paths.home.is_dir()
            && self.paths.config_path().is_file()
            && self.paths.subs_path().is_file()
            && self.paths.groups_path().is_file()
            && self.paths.nodes_dir().is_dir()
            && self.paths.state_dir().is_dir()
            && self.paths.v2_state_path().is_file()
            && self.paths.templates_dir().is_dir()
            && self.paths.sub_raw_dir().is_dir()
    }

    pub fn ensure_layout(&self) -> Result<()> {
        fs::create_dir_all(&self.paths.home)?;
        fs::create_dir_all(self.paths.nodes_dir())?;
        fs::create_dir_all(self.paths.state_dir())?;
        fs::create_dir_all(self.paths.templates_dir())?;
        fs::create_dir_all(self.paths.sub_raw_dir())?;
        Ok(())
    }

    pub fn ensure_state_files(&self) -> Result<()> {
        if !self.paths.subs_path().exists() {
            self.save_subscriptions(&SubscriptionsFile::default())?;
        }
        if !self.paths.groups_path().exists() {
            let mut groups = GroupsFile::default();
            groups.groups.push(Group {
                name: "current".to_string(),
                source: GroupSource::Reserved,
                members: Vec::new(),
            });
            groups.groups.push(Group {
                name: "manual".to_string(),
                source: GroupSource::Reserved,
                members: Vec::new(),
            });
            self.save_groups(&groups)?;
        }
        if !self.paths.v2_state_path().exists() {
            self.save_v2_state(&V2rayState::default())?;
        }
        Ok(())
    }

    pub fn load_config(&self) -> Result<AppConfig> {
        let content = fs::read_to_string(self.paths.config_path())
            .with_context(|| format!("read config file {:?}", self.paths.config_path()))?;
        Ok(toml::from_str(&content).context("parse config.toml")?)
    }

    pub fn save_config(&self, c: &AppConfig) -> Result<()> {
        let mut normalized = c.clone();
        normalized.normalize_path_fields();
        let s = toml::to_string_pretty(&normalized)?;
        atomic_write(&self.paths.config_path(), s.as_bytes())
    }

    pub fn load_subscriptions(&self) -> Result<SubscriptionsFile> {
        let content = fs::read_to_string(self.paths.subs_path())
            .with_context(|| format!("read subs file {:?}", self.paths.subs_path()))?;
        Ok(toml::from_str(&content).context("parse subs.toml")?)
    }

    pub fn save_subscriptions(&self, f: &SubscriptionsFile) -> Result<()> {
        let s = toml::to_string_pretty(f)?;
        atomic_write(&self.paths.subs_path(), s.as_bytes())
    }

    pub fn load_groups(&self) -> Result<GroupsFile> {
        let content = fs::read_to_string(self.paths.groups_path())
            .with_context(|| format!("read groups file {:?}", self.paths.groups_path()))?;
        Ok(toml::from_str(&content).context("parse groups.toml")?)
    }

    pub fn save_groups(&self, g: &GroupsFile) -> Result<()> {
        let s = toml::to_string_pretty(g)?;
        atomic_write(&self.paths.groups_path(), s.as_bytes())
    }

    pub fn list_nodes(&self) -> Result<Vec<Node>> {
        let mut nodes = Vec::new();
        let dir = self.paths.nodes_dir();
        if !dir.exists() {
            return Ok(nodes);
        }
        for ent in fs::read_dir(dir)? {
            let ent = ent?;
            let p = ent.path();
            if p.extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            let content = fs::read_to_string(&p)?;
            let n: Node = serde_json::from_str(&content)
                .with_context(|| format!("parse node file {:?}", p.display()))?;
            nodes.push(n);
        }
        Ok(nodes)
    }

    pub fn save_node(&self, node: &Node) -> Result<()> {
        let path = self.paths.nodes_dir().join(format!("{}.json", node.id));
        let s = serde_json::to_string_pretty(node)?;
        atomic_write(&path, s.as_bytes())
    }

    pub fn save_raw_subscription(&self, name: &str, raw: &str) -> Result<()> {
        let safe = sanitize_file_name(name);
        let path = self.paths.sub_raw_dir().join(format!("{}.txt", safe));
        atomic_write(&path, raw.as_bytes())
    }

    pub fn load_raw_subscription(&self, name: &str) -> Result<String> {
        let safe = sanitize_file_name(name);
        let path = self.paths.sub_raw_dir().join(format!("{}.txt", safe));
        Ok(fs::read_to_string(path)?)
    }

    pub fn load_v2_state(&self) -> Result<V2rayState> {
        let content = fs::read_to_string(self.paths.v2_state_path())
            .with_context(|| format!("read state file {:?}", self.paths.v2_state_path()))?;
        Ok(toml::from_str(&content).context("parse v2ray.toml")?)
    }

    pub fn save_v2_state(&self, s: &V2rayState) -> Result<()> {
        let content = toml::to_string_pretty(s)?;
        atomic_write(&self.paths.v2_state_path(), content.as_bytes())
    }

    pub fn load_template(&self, default_template: &str) -> Result<String> {
        let p = self.paths.template_path();
        if p.exists() {
            return Ok(fs::read_to_string(p)?);
        }
        Ok(default_template.to_string())
    }

    pub fn write_template(&self, content: &str) -> Result<PathBuf> {
        let path = self.paths.template_path();
        atomic_write(&path, content.as_bytes())?;
        Ok(path)
    }
}

fn sanitize_file_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}
