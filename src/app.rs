use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, BufRead, BufReader, IsTerminal, Read, Seek, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};
use chrono::Utc;
use clap::{CommandFactory, Parser};
use serde_json::json;
use tabled::settings::Style;
use tabled::{Table, Tabled};
use uuid::Uuid;

use crate::cli::{
    Cli, Command as RootCommand, ConflictPolicy, GpCommand, GpModAction, ObCommand, PathCommand,
    SubsCommand, TmplCommand, ToolsCommand, V2Command,
};
use crate::client::adapter_for;
use crate::config::{AppConfig, AppPaths, SelectionMode};
use crate::init;
use crate::model::{
    Group, GroupSource, GroupsFile, Node, NodeView, SubscriptionsFile, V2StatusView,
};
use crate::parser::{parse_share_link, parse_subscription_payload};
use crate::render::{DEFAULT_V2RAY_TEMPLATE, build_outbounds, render_v2ray_template};
use crate::store::Store;
use crate::tools::CONFIG_GENERATOR_HTML;
use crate::vv_schema::parse_vv_schema_json;

pub fn run() -> Result<()> {
    let cli = Cli::parse();
    let paths = AppPaths::resolve()?;
    let store = Store::new(paths);

    if cli.command.is_none() {
        print_help()?;
    }

    if matches!(cli.command.as_ref(), Some(RootCommand::Tools(_))) {
        if let Some(RootCommand::Tools(args)) = cli.command {
            return handle_tools(args.command);
        }
    }

    ensure_config_repo(&store, &cli)?;

    let Some(command) = cli.command else {
        return Ok(());
    };

    let config = store.load_config()?;

    match command {
        RootCommand::V2(args) => handle_v2(args.command, &store, &config),
        RootCommand::Subs(args) => handle_subs(args.command, &store, &config),
        RootCommand::Gp(args) => handle_gp(args.command, &store, &config),
        RootCommand::Ob(args) => handle_ob(args.command, &store, &config),
        RootCommand::Confgen => handle_confgen(&store, &config),
        RootCommand::Tmpl(args) => handle_tmpl(args.command, &store),
        RootCommand::Path(args) => handle_path(args.command, &store),
        RootCommand::Tools(_) => unreachable!("tools command handled before config repo checks"),
        RootCommand::Route => {
            println!("route is planned for a later version");
            Ok(())
        }
        RootCommand::Dns => {
            println!("dns is planned for a later version");
            Ok(())
        }
    }
}

fn print_help() -> Result<()> {
    let mut cmd = Cli::command();
    cmd.print_help().context("print help")?;
    io::stdout().flush().context("flush help output")?;
    println!();
    Ok(())
}

fn ensure_config_repo(store: &Store, cli: &Cli) -> Result<()> {
    if store.is_layout_initialized() {
        return Ok(());
    }

    if cli.init_config_repo {
        let overrides = init::load_init_overrides(
            cli.init_config_json.as_deref(),
            cli.init_config_json_file.as_deref(),
        )?;
        let base = load_base_init_config(store)?;
        let config = init::build_init_config(base, overrides.as_ref())?;
        return initialize_config_repo(store, &config);
    }

    if !io::stdin().is_terminal() || !io::stderr().is_terminal() {
        return Err(anyhow!(
            "config repo is not initialized at {}; rerun with --init-config-repo to initialize it",
            store.paths.home.as_path().display()
        ));
    }

    eprintln!(
        "config repo does not exist or is incomplete at {}",
        store.paths.home.as_path().display()
    );
    eprint!("initialize it now? [Y/n]: ");
    io::stderr().flush()?;

    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    let answer = input.trim().to_ascii_lowercase();
    let yes = answer.is_empty() || answer == "y" || answer == "yes";

    if !yes {
        return Err(anyhow!(
            "config repo initialization declined; rerun with --init-config-repo when ready"
        ));
    }

    let base = load_base_init_config(store)?;
    let overrides = init::prompt_init_overrides(&base)?;
    let config = init::build_init_config(base, Some(&overrides))?;
    initialize_config_repo(store, &config)
}

fn load_base_init_config(store: &Store) -> Result<AppConfig> {
    if store.paths.config_path().is_file() {
        return store
            .load_config()
            .context("load existing config.toml for initialization");
    }
    Ok(init::default_init_config())
}

fn initialize_config_repo(store: &Store, config: &AppConfig) -> Result<()> {
    store.ensure_layout()?;
    store.ensure_state_files()?;
    store.save_config(config)?;
    println!(
        "config repo initialized at {}",
        store.paths.home.as_path().display()
    );
    init::print_init_summary(config);
    Ok(())
}

fn handle_subs(cmd: SubsCommand, store: &Store, _config: &AppConfig) -> Result<()> {
    let mut subs = store.load_subscriptions()?;
    match cmd {
        SubsCommand::Add { name, url } => {
            if subs.subscriptions.iter().any(|s| s.name == name) {
                return Err(anyhow!("subscription {} already exists", name));
            }
            subs.subscriptions.push(crate::model::Subscription {
                name,
                url,
                last_updated: None,
            });
            store.save_subscriptions(&subs)?;
            println!("subscription added");
            Ok(())
        }
        SubsCommand::Mod { name, url } => {
            let sub = subs
                .subscriptions
                .iter_mut()
                .find(|s| s.name == name)
                .ok_or_else(|| anyhow!("subscription {} not found", name))?;
            sub.url = url;
            store.save_subscriptions(&subs)?;
            println!("subscription updated");
            Ok(())
        }
        SubsCommand::Rm { name } => {
            let before = subs.subscriptions.len();
            subs.subscriptions.retain(|s| s.name != name);
            if subs.subscriptions.len() == before {
                return Err(anyhow!("subscription {} not found", name));
            }
            store.save_subscriptions(&subs)?;

            let mut nodes = store.list_nodes()?;
            let source = format!("sub:{}", name);
            for n in &mut nodes {
                if n.metadata.source == source && n.metadata.deleted_at.is_none() {
                    n.metadata.deleted_at = Some(Utc::now().to_rfc3339());
                    store.save_node(n)?;
                }
            }

            let mut groups = store.load_groups()?;
            groups
                .groups
                .retain(|g| !(g.source == GroupSource::Sub && g.name == name));
            store.save_groups(&groups)?;

            println!("subscription removed");
            Ok(())
        }
        SubsCommand::Rename { name, new_name } => {
            if subs.subscriptions.iter().any(|s| s.name == new_name) {
                return Err(anyhow!("subscription {} already exists", new_name));
            }
            let sub = subs
                .subscriptions
                .iter_mut()
                .find(|s| s.name == name)
                .ok_or_else(|| anyhow!("subscription {} not found", name))?;
            sub.name = new_name.clone();
            store.save_subscriptions(&subs)?;

            let mut nodes = store.list_nodes()?;
            let old_source = format!("sub:{}", name);
            let new_source = format!("sub:{}", new_name);
            for n in &mut nodes {
                if n.metadata.source == old_source {
                    n.metadata.source = new_source.clone();
                    store.save_node(n)?;
                }
            }

            let mut groups = store.load_groups()?;
            if let Some(g) = groups
                .groups
                .iter_mut()
                .find(|g| g.source == GroupSource::Sub && g.name == name)
            {
                g.name = new_name;
            }
            store.save_groups(&groups)?;

            println!("subscription renamed");
            Ok(())
        }
        SubsCommand::Ls { json } => {
            if json {
                println!("{}", serde_json::to_string_pretty(&subs.subscriptions)?);
            } else {
                let rows = subs
                    .subscriptions
                    .into_iter()
                    .map(|s| SubscriptionRow {
                        name: s.name,
                        url: s.url,
                        last_updated: s.last_updated.unwrap_or_else(|| "never".to_string()),
                    })
                    .collect::<Vec<_>>();
                print_psql_table(rows);
            }
            Ok(())
        }
        SubsCommand::Update { all, names, yes } => {
            let targets = resolve_update_targets(&subs, all, &names)?;
            for target in targets {
                update_one_subscription(store, &mut subs, target, yes)?;
            }
            store.save_subscriptions(&subs)?;
            Ok(())
        }
        SubsCommand::Export { name } => {
            let content = store.load_raw_subscription(&name)?;
            print!("{}", content);
            Ok(())
        }
    }
}

fn resolve_update_targets<'a>(
    subs: &'a SubscriptionsFile,
    all: bool,
    names: &'a [String],
) -> Result<Vec<crate::model::Subscription>> {
    if all || names.is_empty() {
        return Ok(subs.subscriptions.clone());
    }

    let mut out = Vec::new();
    for n in names {
        let s = subs
            .subscriptions
            .iter()
            .find(|x| x.name == *n)
            .ok_or_else(|| anyhow!("subscription {} not found", n))?;
        out.push(s.clone());
    }
    Ok(out)
}

fn fetch_subscription(url: &str) -> Result<String> {
    let resp = ureq::get(url)
        .timeout(Duration::from_secs(20))
        .call()
        .map_err(|e| anyhow!("fetch {} failed: {}", url, e))?;
    Ok(resp.into_string()?)
}

fn update_one_subscription(
    store: &Store,
    subs: &mut SubscriptionsFile,
    target: crate::model::Subscription,
    yes: Option<ConflictPolicy>,
) -> Result<()> {
    let raw = fetch_subscription(&target.url)?;
    store.save_raw_subscription(&target.name, &raw)?;
    let source = format!("sub:{}", target.name);

    let parsed_nodes = parse_subscription_payload(&raw, &source)
        .with_context(|| format!("failed to parse subscription {}", target.name))?;
    let mut existing_nodes = store
        .list_nodes()?
        .into_iter()
        .filter(|n| n.metadata.source == source && n.metadata.deleted_at.is_none())
        .collect::<Vec<_>>();

    let mut matched_existing = HashSet::new();
    let mut replace_all = false;

    for mut new_node in parsed_nodes {
        if let Some(old) = existing_nodes.iter_mut().find(|o| {
            !matched_existing.contains(&o.id) && o.metadata.hash_full == new_node.metadata.hash_full
        }) {
            old.metadata.updated_at = Utc::now().to_rfc3339();
            store.save_node(old)?;
            matched_existing.insert(old.id.clone());
            continue;
        }

        let conflict = existing_nodes.iter().find(|o| {
            !matched_existing.contains(&o.id)
                && (o.metadata.hash_url == new_node.metadata.hash_url
                    || o.metadata.hash_name == new_node.metadata.hash_name)
        });

        if let Some(old) = conflict {
            let action =
                decide_conflict_policy(&target.name, old, &new_node, yes, &mut replace_all)?;
            match action {
                ConflictPolicy::Keep => {
                    matched_existing.insert(old.id.clone());
                }
                ConflictPolicy::Replace => {
                    new_node.id = old.id.clone();
                    store.save_node(&new_node)?;
                    matched_existing.insert(old.id.clone());
                }
                ConflictPolicy::New => {
                    store.save_node(&new_node)?;
                    matched_existing.insert(old.id.clone());
                }
            }
        } else {
            store.save_node(&new_node)?;
        }
    }

    for old in existing_nodes
        .iter_mut()
        .filter(|o| !matched_existing.contains(&o.id))
    {
        old.metadata.deleted_at = Some(Utc::now().to_rfc3339());
        old.metadata.updated_at = Utc::now().to_rfc3339();
        store.save_node(old)?;
    }

    let mut groups = store.load_groups()?;
    ensure_builtin_groups(&mut groups);
    let active_ids = store
        .list_nodes()?
        .into_iter()
        .filter(|n| n.metadata.source == source && n.metadata.deleted_at.is_none())
        .map(|n| n.id)
        .collect::<Vec<_>>();

    if let Some(g) = groups
        .groups
        .iter_mut()
        .find(|g| g.name == target.name && g.source == GroupSource::Sub)
    {
        g.members = active_ids;
    } else {
        groups.groups.push(Group {
            name: target.name.clone(),
            source: GroupSource::Sub,
            members: active_ids,
        });
    }
    store.save_groups(&groups)?;

    if let Some(s) = subs
        .subscriptions
        .iter_mut()
        .find(|s| s.name == target.name)
    {
        s.last_updated = Some(Utc::now().to_rfc3339());
    }

    println!("updated subscription {}", target.name);
    Ok(())
}

fn decide_conflict_policy(
    sub_name: &str,
    old: &Node,
    new: &Node,
    yes: Option<ConflictPolicy>,
    replace_all: &mut bool,
) -> Result<ConflictPolicy> {
    if let Some(y) = yes {
        return Ok(y);
    }
    if *replace_all {
        return Ok(ConflictPolicy::Replace);
    }

    println!(
        "[{}] conflict: old={}({}) new={}({})",
        sub_name, old.id, old.name, new.id, new.name
    );
    print!("replace existing node? [Y/n/a]: ");
    std::io::stdout().flush()?;
    let mut input = String::new();
    std::io::stdin().read_line(&mut input)?;
    let v = input.trim().to_lowercase();
    match v.as_str() {
        "" | "y" | "yes" => Ok(ConflictPolicy::Replace),
        "a" => {
            *replace_all = true;
            Ok(ConflictPolicy::Replace)
        }
        _ => Ok(ConflictPolicy::Keep),
    }
}

fn handle_gp(cmd: GpCommand, store: &Store, config: &AppConfig) -> Result<()> {
    match cmd {
        GpCommand::Ls {
            group_name,
            all,
            json,
        } => {
            let mut groups = store.load_groups()?;
            ensure_builtin_groups(&mut groups);
            store.save_groups(&groups)?;
            let nodes = store.list_nodes()?;
            let adapter = adapter_for(&config.client.kind);

            if all {
                if json {
                    let mut out = HashMap::new();
                    for g in groups.groups {
                        let views = members_to_views(&g.members, &nodes, &*adapter);
                        out.insert(g.name, views);
                    }
                    println!("{}", serde_json::to_string_pretty(&out)?);
                } else {
                    let mut rows = Vec::new();
                    for g in groups.groups {
                        let views = members_to_views(&g.members, &nodes, &*adapter);
                        rows.extend(views.into_iter().map(|v| GroupMemberRow {
                            group: g.name.clone(),
                            id: v.id,
                            name: v.name,
                            protocol: format!("{:?}", v.protocol),
                            support: support_label(v.supported_by_current_client).to_string(),
                        }));
                    }
                    print_psql_table(rows);
                }
                return Ok(());
            }

            if let Some(name) = group_name {
                let g = groups
                    .groups
                    .iter()
                    .find(|g| g.name == name)
                    .ok_or_else(|| anyhow!("group {} not found", name))?;
                let views = members_to_views(&g.members, &nodes, &*adapter);
                if json {
                    println!("{}", serde_json::to_string_pretty(&views)?);
                } else {
                    let rows = views
                        .into_iter()
                        .map(|v| NodeCompatRow {
                            id: v.id,
                            name: v.name,
                            protocol: format!("{:?}", v.protocol),
                            support: support_label(v.supported_by_current_client).to_string(),
                        })
                        .collect::<Vec<_>>();
                    print_psql_table(rows);
                }
                return Ok(());
            }

            if json {
                println!("{}", serde_json::to_string_pretty(&groups.groups)?);
            } else {
                let rows = groups
                    .groups
                    .into_iter()
                    .map(|g| GroupSummaryRow {
                        name: g.name,
                        source: format!("{:?}", g.source).to_lowercase(),
                        members: g.members.len(),
                    })
                    .collect::<Vec<_>>();
                print_psql_table(rows);
            }
            Ok(())
        }
        GpCommand::New { group_name } => {
            let mut groups = store.load_groups()?;
            ensure_builtin_groups(&mut groups);
            if groups.groups.iter().any(|g| g.name == group_name) {
                return Err(anyhow!("group {} already exists", group_name));
            }
            groups.groups.push(Group {
                name: group_name,
                source: GroupSource::Man,
                members: Vec::new(),
            });
            store.save_groups(&groups)?;
            println!("group created");
            Ok(())
        }
        GpCommand::Mod { group_name, action } => {
            let mut groups = store.load_groups()?;
            ensure_builtin_groups(&mut groups);
            let idx = groups
                .groups
                .iter()
                .position(|g| g.name == group_name)
                .ok_or_else(|| anyhow!("group {} not found", group_name))?;

            if groups.groups[idx].source != GroupSource::Man
                || groups.groups[idx].name == "manual"
                || groups.groups[idx].name == "current"
            {
                return Err(anyhow!(
                    "group {} is not mutable (subscription/manual/current are protected)",
                    group_name
                ));
            }

            let nodes = store.list_nodes()?;
            match action {
                GpModAction::Add { selectors } => {
                    let ids = resolve_selectors(&nodes, &selectors)?;
                    for id in ids {
                        if !groups.groups[idx].members.contains(&id) {
                            groups.groups[idx].members.push(id);
                        }
                    }
                }
                GpModAction::Rm { selectors } => {
                    let ids = resolve_selectors(&nodes, &selectors)?;
                    groups.groups[idx]
                        .members
                        .retain(|id| !ids.iter().any(|x| x == id));
                }
                GpModAction::Clean => {
                    let active_ids = nodes
                        .iter()
                        .filter(|n| n.metadata.deleted_at.is_none())
                        .map(|n| n.id.clone())
                        .collect::<HashSet<_>>();
                    groups.groups[idx]
                        .members
                        .retain(|id| active_ids.contains(id));
                }
            }
            store.save_groups(&groups)?;
            println!("group updated");
            Ok(())
        }
        GpCommand::Test { group_name } => {
            let groups = store.load_groups()?;
            let mut nodes = store.list_nodes()?;
            if let Some(name) = group_name {
                let g = groups
                    .groups
                    .iter()
                    .find(|g| g.name == name)
                    .ok_or_else(|| anyhow!("group {} not found", name))?;
                test_nodes_and_persist(
                    store,
                    &mut nodes,
                    &g.members,
                    Some(config.test.default_url.as_str()),
                )?;
            } else {
                let all_ids = groups
                    .groups
                    .iter()
                    .flat_map(|g| g.members.clone())
                    .collect::<HashSet<_>>()
                    .into_iter()
                    .collect::<Vec<_>>();
                test_nodes_and_persist(
                    store,
                    &mut nodes,
                    &all_ids,
                    Some(config.test.default_url.as_str()),
                )?;
            }
            Ok(())
        }
    }
}

fn handle_ob(cmd: ObCommand, store: &Store, config: &AppConfig) -> Result<()> {
    match cmd {
        ObCommand::Add {
            from_url,
            from_vv,
            edit,
        } => {
            let provided_count = usize::from(from_url.is_some())
                + usize::from(from_vv.is_some())
                + usize::from(edit);
            if provided_count != 1 {
                return Err(anyhow!(
                    "please provide exactly one input method: --from-url, --from-vv, or -e"
                ));
            }

            let node = if let Some(u) = from_url {
                parse_share_link(&u, "man")?
            } else if let Some(vv) = from_vv {
                parse_vv_schema_json(&vv, "man")?
            } else {
                let link = open_editor_for_ob_add()?;
                parse_share_link(&link, "man")?
            };

            save_manual_node(store, &node)?;

            let adapter = adapter_for(&config.client.kind);
            if let Err(err) = adapter.validate_node(&node) {
                eprintln!(
                    "warning: node saved but incompatible with current client {:?}: {:#}",
                    config.client.kind, err
                );
            }

            println!("node added: {} ({})", node.name, node.id);
            Ok(())
        }
        ObCommand::Use {
            selectors,
            append,
            delete,
            list,
            json,
        } => {
            let mut groups = store.load_groups()?;
            ensure_builtin_groups(&mut groups);
            let nodes = store.list_nodes()?;
            let adapter = adapter_for(&config.client.kind);
            let current = groups
                .groups
                .iter_mut()
                .find(|g| g.name == "current")
                .ok_or_else(|| anyhow!("current group missing"))?;

            if list {
                let views = members_to_views(&current.members, &nodes, &*adapter);
                if json {
                    println!("{}", serde_json::to_string_pretty(&views)?);
                } else {
                    let rows = views
                        .into_iter()
                        .map(|v| NodeRow {
                            id: v.id,
                            name: v.name,
                            protocol: format!("{:?}", v.protocol),
                        })
                        .collect::<Vec<_>>();
                    print_psql_table(rows);
                }
                return Ok(());
            }

            let selected = resolve_selectors(&nodes, &selectors)?;

            if config.compatibility.selection_mode == SelectionMode::Strict {
                for id in &selected {
                    if let Some(node) = nodes.iter().find(|n| &n.id == id) {
                        if let Some(reason) = adapter.unsupported_reason(node) {
                            return Err(anyhow!(
                                "node {} ({}) is unsupported by current client: {}",
                                node.id,
                                node.name,
                                reason
                            ));
                        }
                    }
                }
            }

            if delete {
                current.members.retain(|id| !selected.contains(id));
            } else if append {
                for id in selected {
                    if !current.members.contains(&id) {
                        current.members.push(id);
                    }
                }
            } else {
                current.members = selected;
            }

            store.save_groups(&groups)?;
            println!("current group updated");
            Ok(())
        }
        ObCommand::Current { json } => {
            let groups = store.load_groups()?;
            let nodes = store.list_nodes()?;
            let adapter = adapter_for(&config.client.kind);
            let current = groups
                .groups
                .iter()
                .find(|g| g.name == "current")
                .ok_or_else(|| anyhow!("current group missing"))?;
            let views = members_to_views(&current.members, &nodes, &*adapter);
            if json {
                println!("{}", serde_json::to_string_pretty(&views)?);
            } else {
                let rows = views
                    .into_iter()
                    .map(|v| NodeRow {
                        id: v.id,
                        name: v.name,
                        protocol: format!("{:?}", v.protocol),
                    })
                    .collect::<Vec<_>>();
                print_psql_table(rows);
            }
            Ok(())
        }
        ObCommand::Test { url } => {
            let groups = store.load_groups()?;
            let mut nodes = store.list_nodes()?;
            let current = groups
                .groups
                .iter()
                .find(|g| g.name == "current")
                .ok_or_else(|| anyhow!("current group missing"))?;
            let test_url = url.unwrap_or_else(|| config.test.default_url.clone());
            test_nodes_and_persist(store, &mut nodes, &current.members, Some(&test_url))
        }
    }
}

fn handle_v2(cmd: V2Command, store: &Store, config: &AppConfig) -> Result<()> {
    match cmd {
        V2Command::Up => v2_up(store, config),
        V2Command::Down => v2_down(store),
        V2Command::Logs { lines, follow } => v2_logs(store, config, lines, follow),
        V2Command::Status { json } => v2_status(store, json),
        V2Command::Restart => {
            let _ = v2_down(store);
            v2_up(store, config)
        }
        V2Command::Test { url } => v2_test(store, config, url),
        V2Command::ConfigPath => {
            let p = store.paths.home.join(&config.v2ray.runtime_config_relpath);
            println!("{}", p.display());
            Ok(())
        }
    }
}

fn handle_confgen(store: &Store, config: &AppConfig) -> Result<()> {
    let content = generate_client_config(store, config)?;
    print!("{}", content);
    Ok(())
}

fn handle_tmpl(cmd: TmplCommand, store: &Store) -> Result<()> {
    match cmd {
        TmplCommand::Edit => {
            if !store.paths.template_path().exists() {
                store.write_template(DEFAULT_V2RAY_TEMPLATE)?;
            }
            let editor = std::env::var("EDITOR").unwrap_or_else(|_| "vi".to_string());
            let status = Command::new(editor)
                .arg(store.paths.template_path())
                .status()
                .context("open editor")?;
            if !status.success() {
                return Err(anyhow!("editor exited with non-zero status"));
            }
            Ok(())
        }
        TmplCommand::Reset => {
            let p = store.paths.template_path();
            if p.exists() {
                fs::remove_file(&p)?;
            }
            println!("template reset to built-in default");
            Ok(())
        }
    }
}

fn handle_path(cmd: PathCommand, store: &Store) -> Result<()> {
    match cmd {
        PathCommand::Conf => {
            println!("{}", store.paths.config_path().display());
            Ok(())
        }
        PathCommand::Tmpl => {
            println!("{}", store.paths.template_path().display());
            Ok(())
        }
    }
}

fn handle_tools(cmd: ToolsCommand) -> Result<()> {
    match cmd {
        ToolsCommand::ConfigGenerator { open, output } => {
            let out_path = write_config_generator_html(output.as_deref())?;
            println!("config generator page written to {}", out_path.display());
            println!("open this file in your browser and copy the generated command");
            if open {
                if let Err(err) = open_in_browser(&out_path) {
                    eprintln!("warning: failed to open browser automatically: {:#}", err);
                }
            }
            Ok(())
        }
    }
}

fn write_config_generator_html(output: Option<&str>) -> Result<PathBuf> {
    let path = if let Some(p) = output {
        PathBuf::from(p)
    } else {
        std::env::temp_dir().join(format!("vv-config-generator-{}.html", Uuid::new_v4()))
    };

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    fs::write(&path, CONFIG_GENERATOR_HTML)
        .with_context(|| format!("write config generator page {}", path.display()))?;
    Ok(path)
}

fn open_in_browser(path: &Path) -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        let status = Command::new("open")
            .arg(path)
            .status()
            .context("invoke open")?;
        if !status.success() {
            return Err(anyhow!("open returned non-zero status"));
        }
        return Ok(());
    }

    #[cfg(target_os = "windows")]
    {
        let status = Command::new("cmd")
            .arg("/C")
            .arg("start")
            .arg("")
            .arg(path)
            .status()
            .context("invoke start")?;
        if !status.success() {
            return Err(anyhow!("start returned non-zero status"));
        }
        return Ok(());
    }

    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        let status = Command::new("xdg-open")
            .arg(path)
            .status()
            .context("invoke xdg-open")?;
        if !status.success() {
            return Err(anyhow!("xdg-open returned non-zero status"));
        }
        Ok(())
    }
}

fn save_manual_node(store: &Store, node: &Node) -> Result<()> {
    store.save_node(node)?;

    let mut groups = store.load_groups()?;
    ensure_builtin_groups(&mut groups);
    let manual = groups
        .groups
        .iter_mut()
        .find(|g| g.name == "manual")
        .ok_or_else(|| anyhow!("manual group missing"))?;
    if !manual.members.contains(&node.id) {
        manual.members.push(node.id.clone());
    }
    store.save_groups(&groups)?;
    Ok(())
}

fn ensure_builtin_groups(groups: &mut GroupsFile) {
    if !groups.groups.iter().any(|g| g.name == "current") {
        groups.groups.push(Group {
            name: "current".to_string(),
            source: GroupSource::Reserved,
            members: Vec::new(),
        });
    }
    if !groups.groups.iter().any(|g| g.name == "manual") {
        groups.groups.push(Group {
            name: "manual".to_string(),
            source: GroupSource::Reserved,
            members: Vec::new(),
        });
    }
}

#[derive(Tabled)]
struct SubscriptionRow {
    name: String,
    url: String,
    last_updated: String,
}

#[derive(Tabled)]
struct GroupMemberRow {
    group: String,
    id: String,
    name: String,
    protocol: String,
    support: String,
}

#[derive(Tabled)]
struct NodeCompatRow {
    id: String,
    name: String,
    protocol: String,
    support: String,
}

#[derive(Tabled)]
struct GroupSummaryRow {
    name: String,
    source: String,
    members: usize,
}

#[derive(Tabled)]
struct NodeRow {
    id: String,
    name: String,
    protocol: String,
}

fn print_psql_table<T>(rows: Vec<T>)
where
    T: Tabled,
{
    let mut table = Table::new(rows);
    table.with(Style::psql());
    println!("{table}");
}

fn support_label(supported: bool) -> &'static str {
    if supported { "ok" } else { "unsupported" }
}

fn members_to_views(
    members: &[String],
    nodes: &[Node],
    adapter: &dyn crate::client::ClientAdapter,
) -> Vec<NodeView> {
    let by_id = nodes
        .iter()
        .map(|n| (n.id.clone(), n.clone()))
        .collect::<HashMap<_, _>>();
    let mut out = Vec::new();
    for id in members {
        if let Some(n) = by_id.get(id) {
            let unsupported_reason = adapter.unsupported_reason(n);
            out.push(NodeView {
                id: n.id.clone(),
                name: n.name.clone(),
                protocol: n.protocol.clone(),
                source: n.metadata.source.clone(),
                deleted: n.metadata.deleted_at.is_some(),
                supported_by_current_client: unsupported_reason.is_none(),
                unsupported_reason,
            });
        } else {
            out.push(NodeView {
                id: id.clone(),
                name: "<missing>".to_string(),
                protocol: crate::model::NodeProtocol::Http,
                source: "unknown".to_string(),
                deleted: true,
                supported_by_current_client: false,
                unsupported_reason: Some("node file missing".to_string()),
            });
        }
    }
    out
}

fn resolve_selectors(nodes: &[Node], selectors: &[String]) -> Result<Vec<String>> {
    if selectors.is_empty() {
        return Err(anyhow!("selector is required"));
    }

    let active_nodes = nodes
        .iter()
        .filter(|n| n.metadata.deleted_at.is_none())
        .collect::<Vec<_>>();

    let mut out = Vec::new();
    for s in selectors {
        let mut local = Vec::new();
        if let Some(id) = s.strip_prefix("id:") {
            local.extend(
                active_nodes
                    .iter()
                    .filter(|n| n.id == id)
                    .map(|n| n.id.clone()),
            );
        } else if let Some(name) = s.strip_prefix("name:") {
            local.extend(
                active_nodes
                    .iter()
                    .filter(|n| n.name == name)
                    .map(|n| n.id.clone()),
            );
        } else if let Some(prefix) = s.strip_prefix("name^:") {
            local.extend(
                active_nodes
                    .iter()
                    .filter(|n| n.name.starts_with(prefix))
                    .map(|n| n.id.clone()),
            );
        } else if let Some(keyword) = s.strip_prefix("~:") {
            local.extend(
                active_nodes
                    .iter()
                    .filter(|n| n.name.contains(keyword))
                    .map(|n| n.id.clone()),
            );
        } else {
            local.extend(
                active_nodes
                    .iter()
                    .filter(|n| n.id.starts_with(s))
                    .map(|n| n.id.clone()),
            );
            if local.len() > 1 {
                let mut candidates = active_nodes
                    .iter()
                    .filter(|n| n.id.starts_with(s))
                    .map(|n| format!("{} {}", n.id, n.name))
                    .collect::<Vec<_>>();
                candidates.sort();
                let candidates_block = candidates
                    .iter()
                    .map(|line| format!("    {}", line))
                    .collect::<Vec<_>>()
                    .join("\n");
                return Err(anyhow!(
                    "selector {} is ambiguous ({} matches):\n{}",
                    s,
                    candidates.len(),
                    candidates_block
                ));
            }
        }

        if local.is_empty() {
            return Err(anyhow!("selector {} matched no node", s));
        }
        for id in local {
            if !out.contains(&id) {
                out.push(id);
            }
        }
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::resolve_selectors;
    use crate::model::{Node, NodeAuth, NodeMetadata, NodeProtocol, NodeTransport, TransportType};
    use serde_json::json;

    fn mk_node(id: &str, name: &str) -> Node {
        Node {
            id: id.to_string(),
            name: name.to_string(),
            protocol: NodeProtocol::Vmess,
            server: "127.0.0.1".to_string(),
            port: 443,
            auth: NodeAuth::default(),
            transport: NodeTransport {
                transport_type: TransportType::Tcp,
                path: None,
                host: None,
                tls: None,
            },
            extra: json!({}),
            metadata: NodeMetadata::new(
                "sub:test".to_string(),
                format!("full-{}", id),
                format!("url-{}", id),
                format!("name-{}", name),
            ),
        }
    }

    #[test]
    fn selector_id_exact_match() {
        let nodes = vec![mk_node("abc-111", "HK"), mk_node("def-222", "JP")];
        let selected = resolve_selectors(&nodes, &["id:abc-111".to_string()]).unwrap();
        assert_eq!(selected, vec!["abc-111".to_string()]);
    }

    #[test]
    fn selector_name_exact_match() {
        let nodes = vec![mk_node("abc-111", "上海"), mk_node("def-222", "东京")];
        let selected = resolve_selectors(&nodes, &["name:上海".to_string()]).unwrap();
        assert_eq!(selected, vec!["abc-111".to_string()]);
    }

    #[test]
    fn selector_name_prefix_match() {
        let nodes = vec![
            mk_node("abc-111", "HK-A"),
            mk_node("def-222", "HK-B"),
            mk_node("ghi-333", "JP-A"),
        ];
        let selected = resolve_selectors(&nodes, &["name^:HK".to_string()]).unwrap();
        assert_eq!(selected, vec!["abc-111".to_string(), "def-222".to_string()]);
    }

    #[test]
    fn selector_name_keyword_match() {
        let nodes = vec![
            mk_node("abc-111", "CN2-HK"),
            mk_node("def-222", "CN2-JP"),
            mk_node("ghi-333", "US"),
        ];
        let selected = resolve_selectors(&nodes, &["~:CN2".to_string()]).unwrap();
        assert_eq!(selected, vec!["abc-111".to_string(), "def-222".to_string()]);
    }

    #[test]
    fn selector_uuid_prefix_single_match() {
        let nodes = vec![
            mk_node("a1b2c3d4-1111", "上海"),
            mk_node("f9e8d7c6-2222", "东京"),
        ];
        let selected = resolve_selectors(&nodes, &["a1b2".to_string()]).unwrap();
        assert_eq!(selected, vec!["a1b2c3d4-1111".to_string()]);
    }

    #[test]
    fn selector_uuid_prefix_full_id_match() {
        let nodes = vec![
            mk_node("a1b2c3d4-1111", "上海"),
            mk_node("f9e8d7c6-2222", "东京"),
        ];
        let selected = resolve_selectors(&nodes, &["a1b2c3d4-1111".to_string()]).unwrap();
        assert_eq!(selected, vec!["a1b2c3d4-1111".to_string()]);
    }

    #[test]
    fn selector_uuid_prefix_not_found() {
        let nodes = vec![
            mk_node("a1b2c3d4-1111", "上海"),
            mk_node("f9e8d7c6-2222", "东京"),
        ];
        let err = resolve_selectors(&nodes, &["zzz".to_string()]).unwrap_err();
        assert!(err.to_string().contains("selector zzz matched no node"));
    }

    #[test]
    fn selector_uuid_prefix_ambiguous() {
        let nodes = vec![mk_node("abc-111", "上海"), mk_node("abd-222", "东京")];
        let err = resolve_selectors(&nodes, &["ab".to_string()]).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("selector ab is ambiguous"));
        assert!(msg.contains("matches):\n    "));
        assert!(msg.contains("abc-111 上海"));
        assert!(msg.contains("abd-222 东京"));
    }

    #[test]
    fn selector_excludes_deleted_nodes() {
        let mut active = mk_node("abc-111", "HK");
        let mut deleted = mk_node("def-222", "HK-deleted");
        active.metadata.deleted_at = None;
        deleted.metadata.deleted_at = Some("2026-01-01T00:00:00Z".to_string());
        let nodes = vec![active, deleted];

        let selected = resolve_selectors(&nodes, &["def".to_string()]);
        assert!(selected.is_err());
        assert!(
            selected
                .unwrap_err()
                .to_string()
                .contains("selector def matched no node")
        );
    }

    #[test]
    fn selector_mixed_modes_union_and_dedup() {
        let nodes = vec![
            mk_node("abc-111", "HK-1"),
            mk_node("abd-222", "HK-2"),
            mk_node("zzz-333", "JP"),
        ];
        let selected = resolve_selectors(
            &nodes,
            &[
                "name^:HK".to_string(),
                "abc".to_string(),
                "id:zzz-333".to_string(),
            ],
        )
        .unwrap();
        assert_eq!(
            selected,
            vec![
                "abc-111".to_string(),
                "abd-222".to_string(),
                "zzz-333".to_string()
            ]
        );
    }
}

fn test_nodes_and_persist(
    store: &Store,
    nodes: &mut [Node],
    node_ids: &[String],
    http_url: Option<&str>,
) -> Result<()> {
    let id_set = node_ids.iter().collect::<HashSet<_>>();
    for node in nodes.iter_mut().filter(|n| id_set.contains(&n.id)) {
        if node.metadata.deleted_at.is_some() {
            continue;
        }
        let addr = format!("{}:{}", node.server, node.port);
        let tcp_ms = measure_tcp(&addr, Duration::from_secs(4));
        node.metadata.latency.tcp_ms = tcp_ms;
        node.metadata.latency.http_ms =
            http_url.and_then(|url| measure_http(url, Duration::from_secs(10)));
        node.metadata.latency.tested_at = Some(Utc::now().to_rfc3339());
        store.save_node(node)?;

        let tcp_disp = tcp_ms
            .map(|v| format!("{} ms", v))
            .unwrap_or_else(|| "timeout".to_string());
        let http_disp = node
            .metadata
            .latency
            .http_ms
            .map_or_else(|| "n/a".to_string(), |v| format!("{} ms", v));
        println!(
            "{}\t{}\ttcp={}\thttp={}",
            node.id, node.name, tcp_disp, http_disp
        );
    }
    Ok(())
}

fn measure_tcp(addr: &str, timeout: Duration) -> Option<u64> {
    let start = Instant::now();
    let mut iter = addr.to_socket_addrs().ok()?;
    let target = iter.next()?;
    if TcpStream::connect_timeout(&target, timeout).is_ok() {
        Some(start.elapsed().as_millis() as u64)
    } else {
        None
    }
}

fn measure_http(url: &str, timeout: Duration) -> Option<u64> {
    let start = Instant::now();
    let resp = ureq::get(url).timeout(timeout).call();
    match resp {
        Ok(r) => {
            let _ = r.into_string();
            Some(start.elapsed().as_millis() as u64)
        }
        Err(_) => None,
    }
}

fn generate_client_config(store: &Store, config: &AppConfig) -> Result<String> {
    let groups = store.load_groups()?;
    let nodes = store.list_nodes()?;
    let current = groups
        .groups
        .iter()
        .find(|g| g.name == "current")
        .ok_or_else(|| anyhow!("current group missing"))?;

    let selected_nodes = current
        .members
        .iter()
        .filter_map(|id| {
            nodes
                .iter()
                .find(|n| &n.id == id && n.metadata.deleted_at.is_none())
                .cloned()
        })
        .collect::<Vec<_>>();

    if selected_nodes.is_empty() {
        return Err(anyhow!("current group has no active node"));
    }

    let adapter = adapter_for(&config.client.kind);
    for n in &selected_nodes {
        adapter.validate_node(n)?;
    }

    let outbounds = build_outbounds(&*adapter, &selected_nodes)?;
    let template = store.load_template(DEFAULT_V2RAY_TEMPLATE)?;
    render_v2ray_template(
        &template,
        &outbounds,
        config.v2ray.socks_port,
        config.v2ray.http_port,
    )
}

fn v2_up(store: &Store, config: &AppConfig) -> Result<()> {
    let mut state = store.load_v2_state()?;
    if let Some(pid) = state.pid {
        if process_running(pid) {
            return Err(anyhow!("v2ray already running with pid {}", pid));
        }
    }

    let generated = generate_client_config(store, config)?;
    let conf_path = store.paths.home.join(&config.v2ray.runtime_config_relpath);
    if let Some(parent) = conf_path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&conf_path, generated)?;

    let log_path = store.paths.home.join(&config.v2ray.log_relpath);
    if let Some(parent) = log_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let log_file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)?;
    let log_file_err = log_file.try_clone()?;

    let child = Command::new(&config.v2ray.binary)
        .arg("run")
        .arg("-config")
        .arg(&conf_path)
        .stdin(Stdio::null())
        .stdout(Stdio::from(log_file))
        .stderr(Stdio::from(log_file_err))
        .spawn()
        .with_context(|| format!("failed to spawn {}", config.v2ray.binary))?;

    state.pid = Some(child.id());
    state.started_at = Some(Utc::now().to_rfc3339());
    state.config_path = Some(conf_path.display().to_string());
    state.log_path = Some(log_path.display().to_string());
    store.save_v2_state(&state)?;

    println!("v2ray started pid={}", child.id());
    Ok(())
}

fn v2_down(store: &Store) -> Result<()> {
    let mut state = store.load_v2_state()?;
    if let Some(pid) = state.pid {
        if process_running(pid) {
            kill_process(pid)?;
            println!("v2ray stopped pid={}", pid);
        } else {
            println!("v2ray not running");
        }
    } else {
        println!("v2ray not running");
    }

    state.pid = None;
    state.started_at = None;
    store.save_v2_state(&state)?;
    Ok(())
}

fn v2_status(store: &Store, json_output: bool) -> Result<()> {
    let state = store.load_v2_state()?;
    let running = state.pid.map(process_running).unwrap_or(false);

    let view = V2StatusView {
        running,
        pid: state.pid,
        config_path: state.config_path,
        log_path: state.log_path,
    };

    if json_output {
        println!("{}", serde_json::to_string_pretty(&view)?);
    } else if running {
        println!("running pid={}", view.pid.unwrap_or_default());
    } else {
        println!("stopped");
    }
    Ok(())
}

fn v2_logs(store: &Store, config: &AppConfig, lines: usize, follow: bool) -> Result<()> {
    let state = store.load_v2_state()?;
    let path = state
        .log_path
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| store.paths.home.join(&config.v2ray.log_relpath));

    if !path.exists() {
        return Err(anyhow!("log file not found: {}", path.display()));
    }

    print_tail(&path, lines)?;
    if follow {
        follow_file(&path)?;
    }
    Ok(())
}

fn print_tail(path: &Path, lines: usize) -> Result<()> {
    let file = fs::File::open(path)?;
    let reader = BufReader::new(file);
    let all = reader.lines().collect::<std::io::Result<Vec<_>>>()?;
    let start = all.len().saturating_sub(lines);
    for l in &all[start..] {
        println!("{}", l);
    }
    Ok(())
}

fn follow_file(path: &Path) -> Result<()> {
    let mut offset = fs::metadata(path)?.len();
    loop {
        std::thread::sleep(Duration::from_millis(600));
        let current_len = fs::metadata(path)?.len();
        if current_len < offset {
            offset = current_len;
        }
        if current_len == offset {
            continue;
        }
        let mut f = fs::File::open(path)?;
        f.seek(std::io::SeekFrom::Start(offset))?;
        let mut buf = String::new();
        f.read_to_string(&mut buf)?;
        print!("{}", buf);
        std::io::stdout().flush()?;
        offset = current_len;
    }
}

fn v2_test(store: &Store, config: &AppConfig, url: Option<String>) -> Result<()> {
    let state = store.load_v2_state()?;
    let running = state.pid.map(process_running).unwrap_or(false);
    if !running {
        return Err(anyhow!("v2ray is not running"));
    }

    let url = url.unwrap_or_else(|| config.test.default_url.clone());
    let proxy = format!("socks5h://127.0.0.1:{}", config.v2ray.socks_port);

    let output = Command::new("curl")
        .arg("--silent")
        .arg("--show-error")
        .arg("--output")
        .arg("/dev/null")
        .arg("--write-out")
        .arg("%{time_total}")
        .arg("--proxy")
        .arg(proxy)
        .arg(&url)
        .output();

    match output {
        Ok(out) if out.status.success() => {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            println!("{}", json!({"url": url, "seconds": s}));
            Ok(())
        }
        _ => {
            let start = Instant::now();
            let resp = ureq::get(&url).timeout(Duration::from_secs(15)).call()?;
            let _ = resp.into_string();
            println!(
                "{}",
                json!({"url": url, "seconds": start.elapsed().as_secs_f64(), "note": "fallback direct test"})
            );
            Ok(())
        }
    }
}

fn process_running(pid: u32) -> bool {
    Command::new("kill")
        .arg("-0")
        .arg(pid.to_string())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn kill_process(pid: u32) -> Result<()> {
    let status = Command::new("kill")
        .arg(pid.to_string())
        .status()
        .context("failed to invoke kill")?;
    if status.success() {
        Ok(())
    } else {
        Err(anyhow!("failed to stop process {}", pid))
    }
}

fn open_editor_for_ob_add() -> Result<String> {
    let temp_path = std::env::temp_dir().join("vv-ob-add.txt");
    if !temp_path.exists() {
        fs::write(
            &temp_path,
            "# put one share link below, then save\n# e.g. vmess://...\n",
        )?;
    }
    let editor = std::env::var("EDITOR").unwrap_or_else(|_| "vi".to_string());
    let status = Command::new(editor).arg(&temp_path).status()?;
    if !status.success() {
        return Err(anyhow!("editor exited with non-zero status"));
    }
    let content = fs::read_to_string(&temp_path)?;
    for line in content.lines() {
        let v = line.trim();
        if !v.is_empty() && !v.starts_with('#') {
            return Ok(v.to_string());
        }
    }
    Err(anyhow!("no share link found in editor content"))
}
