# vv

`vv` is a CLI manager for proxy subscriptions, nodes, groups, and local V2Ray runtime control.

It is designed as a CLI-first project now, with architecture prepared for future multi-client support (for example `sing-box`) and a future TUI.

## Status

Current implementation includes:
- Subscription management (`subs`)
- Group management (`gp`)
- Node/current outbound management (`ob`)
- Runtime control (`v2`)
- Template management (`tmpl`)
- Config generation preview (`confgen`)
- Offline config generator tool (`tools config-generator`)

Not implemented yet:
- Route policy (`route`)
- DNS management (`dns`)
- `sing-box` adapter runtime generation

## Build

```bash
cargo build --release
```

Binary path:

```bash
./target/release/vv
```

You can also run directly with Cargo:

```bash
cargo run -- <command>
```

## Configuration Home

`vv` stores all state under a config home directory.

Resolution order:
1. `VV_HOME` environment variable
2. Platform config directory with app folder `eN6Q2yyApW.vv`

Examples:

```bash
# Temporary isolated environment
VV_HOME=/tmp/vv-dev ./target/release/vv path conf
```

On first run (or if the repo layout is incomplete), `vv` prompts before creating the config repo.

When running `vv` without a subcommand, `vv` prints help first, then checks repo initialization and prompts if needed.

Interactive initialization asks for:
- `client.kind` (`v2ray` or `singbox`)
- `v2ray.binary` (default resolved from `PATH`, fallback `v2ray`)
- `v2ray.socks_port` (default `1088`)
- `v2ray.http_port` (default `1080`)

Absolute path values saved into `config.toml` currently normalize a leading `~` for `v2ray.binary` before persistence. Relative-path fields (`v2ray.runtime_config_relpath`, `v2ray.log_relpath`) are not normalized.

`compatibility.selection_mode` is initialized as `strict` automatically.

To initialize non-interactively, use `--init-config-repo`. In this mode no prompt is shown; values come from defaults or init JSON overrides.

```bash
vv --init-config-repo path conf
```

You can pass init JSON directly:

```bash
vv --init-config-repo \
  --init-config-json '{"client":{"kind":"v2ray"},"v2ray":{"binary":"v2ray","socks_port":1088,"http_port":1080}}' \
  path conf
```

Or from a file:

```bash
vv --init-config-repo --init-config-json-file /path/to/init.json path conf
```

Or read JSON from stdin:

```bash
cat /path/to/init.json | vv --init-config-repo --init-config-json-file - path conf
```

Init JSON accepts only:
- `client.kind`
- `v2ray.binary`
- `v2ray.socks_port`
- `v2ray.http_port`

Unknown keys or invalid types cause initialization to fail fast.
After a successful initialization, `vv` prints a summary of values written into `config.toml`.

## File Layout

Inside the config home:

- `config.toml` - global settings
- `subs.toml` - subscriptions
- `groups.toml` - groups and memberships
- `nodes/<id>.json` - node objects
- `state/v2ray.toml` - runtime state
- `state/subs/<name>.txt` - raw subscription cache
- `templates/v2ray.json.tmpl` - optional custom template

## Quick Start

### 1. Add a manual node

```bash
vv ob add --from-url 'ss://aes-128-gcm:pass@1.1.1.1:8388#demo-ss'
```

Or add from vv schema JSON:

```bash
vv ob add --from-vv '{"schema_version":1,"name":"demo-vmess","protocol":"vmess","server":"example.com","port":443,"auth":{"secret":"uuid","cipher":"auto"},"transport":{"type":"ws","path":"/ws","host":"cdn.example.com","tls":{"enable":true,"allow_insecure":false}},"extensions":{}}'
```

Or use editor mode:

```bash
vv ob add -e
```

### 2. Select current node(s)

```bash
vv ob use '~:demo'
vv ob current
vv ob current -j
```

### 3. Generate config preview

```bash
vv confgen
```

### 4. Start/inspect/stop runtime

```bash
vv v2 up
vv v2 status
vv v2 logs -n 100
vv v2 down
```

### 5. Generate vv schema with local web UI

```bash
vv tools config-generator
```

Optional:

```bash
vv tools config-generator --open
vv tools config-generator --output /tmp/vv-config-generator.html
```

The generated page is local and offline (no network access). It outputs a vv schema JSON and a copy-ready `vv ob add --from-vv '...'` command.

## Subscription Workflow

Add and update:

```bash
vv subs add mysub 'https://example.com/sub'
vv subs update mysub
vv subs ls
```

Update all:

```bash
vv subs update --all
```

Conflict handling (non-interactive):

```bash
vv subs update --all --yes keep
vv subs update --all --yes replace
vv subs update --all --yes new
```

Export raw payload:

```bash
vv subs export mysub
```

## Group Workflow

List groups and members:

```bash
vv gp ls
vv gp ls mygroup
vv gp ls -a
vv gp ls -a -j
```

Create and modify manual groups:

```bash
vv gp new mygroup
vv gp mod mygroup add 'name^:HK,~:JP'
vv gp mod mygroup rm 'id:node-id'
vv gp mod mygroup clean
```

Latency test:

```bash
vv gp test
vv gp test mygroup
```

## Node Selector Syntax

Selectors used by `ob use` and `gp mod add/rm`:

- `id:<node-id>` exact ID
- `name:<exact>` exact name
- `name^:<prefix>` name prefix
- `~:<keyword>` name contains keyword
- `<uuid-prefix>` default selector for node ID prefix

Multiple selectors can be comma-separated.
If a UUID prefix matches multiple nodes, the command fails and shows candidates.

Example:

```bash
vv ob use 'name^:HK,~:fallback'
vv ob use 'a1b2c3d4'
vv ob use 'name:上海CN2'
```

## JSON Output

List/status/current style commands support `-j` / `--json`.
Without `-j`, list-style commands are rendered as PostgreSQL-style tables.

Examples:

```bash
vv subs ls -j
vv gp ls -a -j
vv ob use -l -j
vv v2 status -j
```

## Compatibility Model

`config.toml` controls current client and compatibility behavior.

Example:

```toml
[client]
kind = "v2ray"

[compatibility]
selection_mode = "strict"

[v2ray]
socks_port = 1088
http_port = 1080
```

- `selection_mode = "strict"`:
  - unsupported nodes are rejected at `ob use`
- `selection_mode = "defer"`:
  - unsupported nodes can be selected
  - startup fails at `vv v2 up`

`vv ob add --from-vv` is permissive for schema-valid nodes:
- node is saved first
- if current client cannot use it, a warning is printed at add time
- hard failure remains at `vv confgen` / `vv v2 up` when rendering runtime config

Current status:
- `v2ray` is implemented
- `singbox` exists as a placeholder and returns "not implemented yet"

## Template

Edit/reset template:

```bash
vv tmpl edit
vv tmpl reset
vv path tmpl
```

Template placeholders required by current renderer:
- `{{OUTBOUNDS}}`
- `{{SOCKS_PORT}}`
- `{{HTTP_PORT}}`

## Runtime Config

Print runtime config path:

```bash
vv v2 config-path
```

Default V2 test URL comes from `config.toml` (`test.default_url`).

## Full Command Help

```bash
vv --help
vv subs --help
vv gp --help
vv ob --help
vv v2 --help
vv tools --help
```

## Notes and Limitations

- `route` and `dns` are reserved and not implemented in v1.
- HTTP latency in `ob test`/`gp test` is direct HTTP timing, not per-node proxied timing yet.
- V2Ray binary must be available in `PATH` or configured in `config.toml`.

## Design Reference

See `design.md` for current architecture and design decisions.
