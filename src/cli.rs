use clap::{Args, Parser, Subcommand, ValueEnum};

#[derive(Parser, Debug)]
#[command(
    name = "vv",
    version,
    about = "CLI manager for proxy subscriptions, groups, and runtime control",
    long_about = "vv manages proxy nodes from subscriptions and manual input, organizes them into groups, and controls a local V2Ray runtime."
)]
pub struct Cli {
    #[arg(
        long,
        global = true,
        help = "Initialize config repository in non-interactive mode"
    )]
    pub init_config_repo: bool,

    #[arg(
        long,
        global = true,
        requires = "init_config_repo",
        conflicts_with = "init_config_json_file",
        help = "JSON overrides for init config, only valid with --init-config-repo"
    )]
    pub init_config_json: Option<String>,

    #[arg(
        long,
        global = true,
        value_name = "PATH",
        requires = "init_config_repo",
        conflicts_with = "init_config_json",
        help = "Read init config overrides JSON from file; use '-' to read from stdin"
    )]
    pub init_config_json_file: Option<String>,

    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    #[command(about = "Manage V2Ray runtime process")]
    V2(V2Args),
    #[command(about = "Manage subscriptions")]
    Subs(SubsArgs),
    #[command(about = "Manage node groups")]
    Gp(GpArgs),
    #[command(about = "Manage outbounds and current selection")]
    Ob(ObArgs),
    #[command(about = "Generate runtime client config and print to stdout")]
    Confgen,
    #[command(about = "Manage V2Ray config template")]
    Tmpl(TmplArgs),
    #[command(about = "Print important file paths")]
    Path(PathArgs),
    #[command(about = "Offline utility tools")]
    Tools(ToolsArgs),
    #[command(about = "Reserved route command (not implemented in v1)")]
    Route,
    #[command(about = "Reserved dns command (not implemented in v1)")]
    Dns,
}

#[derive(Args, Debug)]
pub struct V2Args {
    #[command(subcommand)]
    pub command: V2Command,
}

#[derive(Subcommand, Debug)]
pub enum V2Command {
    #[command(about = "Start V2Ray with generated config")]
    Up,
    #[command(about = "Stop V2Ray process")]
    Down,
    #[command(about = "Show V2Ray logs")]
    Logs {
        #[arg(
            short = 'n',
            default_value_t = 100,
            help = "Number of recent log lines to print"
        )]
        lines: usize,
        #[arg(short = 'f', long, help = "Follow log output")]
        follow: bool,
    },
    #[command(about = "Show V2Ray runtime status")]
    Status {
        #[arg(short = 'j', long, help = "Output JSON")]
        json: bool,
    },
    #[command(about = "Restart V2Ray process")]
    Restart,
    #[command(about = "Test outbound connectivity via running V2Ray")]
    Test {
        #[arg(help = "Optional URL to test, defaults to config test.default_url")]
        url: Option<String>,
    },
    #[command(about = "Print generated runtime config path")]
    ConfigPath,
}

#[derive(Args, Debug)]
pub struct SubsArgs {
    #[command(subcommand)]
    pub command: SubsCommand,
}

#[derive(Subcommand, Debug)]
pub enum SubsCommand {
    #[command(about = "Add a subscription")]
    Add {
        #[arg(help = "Subscription name")]
        name: String,
        #[arg(help = "Subscription URL")]
        url: String,
    },
    #[command(about = "Modify subscription URL")]
    Mod {
        #[arg(help = "Existing subscription name")]
        name: String,
        #[arg(help = "New subscription URL")]
        url: String,
    },
    #[command(about = "Remove a subscription")]
    Rm {
        #[arg(help = "Subscription name")]
        name: String,
    },
    #[command(about = "Rename a subscription")]
    Rename {
        #[arg(help = "Existing subscription name")]
        name: String,
        #[arg(help = "New subscription name")]
        new_name: String,
    },
    #[command(about = "List subscriptions")]
    Ls {
        #[arg(short = 'j', long, help = "Output JSON")]
        json: bool,
    },
    #[command(about = "Update subscriptions and refresh nodes")]
    Update {
        #[arg(short = 'a', long, help = "Update all subscriptions")]
        all: bool,
        #[arg(help = "Specific subscription names to update")]
        names: Vec<String>,
        #[arg(
            long,
            value_enum,
            help = "Conflict policy for non-interactive updates: keep, replace, new"
        )]
        yes: Option<ConflictPolicy>,
    },
    #[command(about = "Export raw payload of a subscription")]
    Export {
        #[arg(help = "Subscription name")]
        name: String,
    },
}

#[derive(Args, Debug)]
pub struct GpArgs {
    #[command(subcommand)]
    pub command: GpCommand,
}

#[derive(Subcommand, Debug)]
pub enum GpCommand {
    #[command(about = "List groups or group members")]
    Ls {
        #[arg(help = "Optional group name")]
        group_name: Option<String>,
        #[arg(short = 'a', long, help = "List all groups with all members")]
        all: bool,
        #[arg(short = 'j', long, help = "Output JSON")]
        json: bool,
    },
    #[command(about = "Create a manual group")]
    New {
        #[arg(help = "Group name")]
        group_name: String,
    },
    #[command(about = "Modify a mutable manual group")]
    Mod {
        #[arg(help = "Group name")]
        group_name: String,
        #[command(subcommand)]
        action: GpModAction,
    },
    #[command(about = "Run latency tests for one group or all groups")]
    Test {
        #[arg(help = "Optional group name")]
        group_name: Option<String>,
    },
}

#[derive(Subcommand, Debug)]
pub enum GpModAction {
    #[command(about = "Add nodes selected by selectors")]
    Add {
        #[arg(
            value_delimiter = ',',
            help = "Node selectors, comma-separated (<uuid-prefix>, id:<id>, name:<exact>, name^:<prefix>, ~:<keyword>)"
        )]
        selectors: Vec<String>,
    },
    #[command(about = "Remove nodes selected by selectors")]
    Rm {
        #[arg(
            value_delimiter = ',',
            help = "Node selectors, comma-separated (<uuid-prefix>, id:<id>, name:<exact>, name^:<prefix>, ~:<keyword>)"
        )]
        selectors: Vec<String>,
    },
    #[command(about = "Remove missing/deleted members from the group")]
    Clean,
}

#[derive(Args, Debug)]
pub struct ObArgs {
    #[command(subcommand)]
    pub command: ObCommand,
}

#[derive(Subcommand, Debug)]
pub enum ObCommand {
    #[command(about = "Add a manual node")]
    Add {
        #[arg(long, help = "Share link URL to parse and add")]
        from_url: Option<String>,
        #[arg(long, help = "VV schema JSON string to parse and add")]
        from_vv: Option<String>,
        #[arg(short = 'e', long, help = "Open editor to input one share link")]
        edit: bool,
    },
    #[command(about = "Set, append, delete, or list current outbound selection")]
    Use {
        #[arg(
            value_delimiter = ',',
            help = "Node selectors, comma-separated (<uuid-prefix>, id:<id>, name:<exact>, name^:<prefix>, ~:<keyword>)"
        )]
        selectors: Vec<String>,
        #[arg(
            short = 'a',
            long,
            visible_alias = "all",
            help = "Append selected nodes to current group"
        )]
        append: bool,
        #[arg(short = 'd', long, help = "Delete selected nodes from current group")]
        delete: bool,
        #[arg(short = 'l', long, help = "List current nodes")]
        list: bool,
        #[arg(short = 'j', long, help = "Output JSON")]
        json: bool,
    },
    #[command(about = "Show current selected nodes")]
    Current {
        #[arg(short = 'j', long, help = "Output JSON")]
        json: bool,
    },
    #[command(about = "Test current nodes latency")]
    Test {
        #[arg(help = "Optional URL for HTTP latency test")]
        url: Option<String>,
    },
}

#[derive(Args, Debug)]
pub struct TmplArgs {
    #[command(subcommand)]
    pub command: TmplCommand,
}

#[derive(Subcommand, Debug)]
pub enum TmplCommand {
    #[command(about = "Edit template file with $EDITOR")]
    Edit,
    #[command(about = "Reset template file and use built-in default")]
    Reset,
}

#[derive(Args, Debug)]
pub struct PathArgs {
    #[command(subcommand)]
    pub command: PathCommand,
}

#[derive(Subcommand, Debug)]
pub enum PathCommand {
    #[command(about = "Print config.toml path")]
    Conf,
    #[command(about = "Print template path")]
    Tmpl,
}

#[derive(Args, Debug)]
pub struct ToolsArgs {
    #[command(subcommand)]
    pub command: ToolsCommand,
}

#[derive(Subcommand, Debug)]
pub enum ToolsCommand {
    #[command(about = "Generate an offline local config-generator web page")]
    ConfigGenerator {
        #[arg(long, help = "Try opening the generated page in your default browser")]
        open: bool,
        #[arg(
            long,
            value_name = "PATH",
            help = "Write page to explicit path instead of temp location"
        )]
        output: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum ConflictPolicy {
    Keep,
    Replace,
    New,
}
