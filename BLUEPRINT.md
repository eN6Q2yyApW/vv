# vv Design (Current Implementation)

## 1. Goal
`vv` is a CLI-first proxy manager. It ingests nodes from subscriptions or manual input, stores them as a unified schema, organizes them into groups, and generates runtime config for a selected client.

Current release focus is **v1 CLI** with **V2Ray runtime support**. TUI support is planned later via `ratatui`, reusing the same service and storage layers.

## 2. Scope
### Implemented in current version
- Subscription management (`subs`)
- Group management (`gp`)
- Node/current outbound management (`ob`)
- Runtime control for V2Ray (`v2`)
- Template management (`tmpl`)
- Path inspection (`path`)
- Instant config generation (`confgen`)
- Offline config generator tool (`tools config-generator`)

### Not implemented yet
- `route` command behavior
- `dns` command behavior
- `sing-box` adapter implementation (interface exists, behavior intentionally returns not implemented)

## 3. Terminology
- **Subscription**: source of share links from providers.
- **Group**: named collection of node IDs.
  - Built-in groups: `current`, `manual`
  - Source types: `reserved`, `sub`, `man`
- **Node**: unified outbound abstraction (`Node`) parsed from share links or vv schema JSON.
- **Template**: user-editable config template used for final V2Ray config rendering.

## 4. Architecture
The project is split into layers:

- `cli.rs`: command tree and argument/help definitions via `clap derive`
- `app.rs`: command handlers and business workflow
- `model.rs`: domain models (`Node`, `Group`, `Subscription`, status views)
- `store.rs`: text-based persistence and atomic writes
- `parser.rs`: share-link and subscription payload parsing
- `vv_schema.rs`: vv schema JSON parsing and normalization into `Node`
- `tools.rs`: embedded offline web page for vv schema generation
- `client.rs`: client adapter abstraction and capability checks
- `render.rs`: outbound rendering and template injection
- `config.rs`: app config and path resolution

Flow:
1. Parse CLI command
2. If no subcommand is provided, print root help text
3. Resolve config repo home path and check layout
4. If layout is missing/incomplete:
   - interactive mode: ask init confirmation, then ask basic config fields
   - `--init-config-repo` mode: skip prompts and use defaults + optional JSON overrides
5. Persist config and required state files
6. Print init summary after successful initialization
7. Load config and store
8. Resolve/update nodes/groups/subscriptions
9. Validate against current client capability matrix
10. Generate runtime config when needed
11. Start/stop/test runtime process

## 5. Storage Design
All persistent data is plain text.

## Root directory
Resolved in this order:
1. `VV_HOME` environment variable
2. platform config directory under `eN6Q2yyApW.vv`

## Files
- `config.toml`: runtime/client behavior config
- `subs.toml`: subscriptions metadata
- `groups.toml`: group definitions and memberships
- `nodes/<id>.json`: node records
- `state/v2ray.toml`: process state
- `state/subs/<name>.txt`: raw subscription payload cache
- `templates/v2ray.json.tmpl`: optional user template override

Writes use temp file + rename atomic strategy.

If the config repo is missing or incomplete, startup prompts user to initialize it (`Y/n`).
Interactive setup also asks for `client.kind`, `v2ray.binary`, `v2ray.socks_port`, and `v2ray.http_port`.
For non-interactive workflows, `--init-config-repo` initializes with defaults and optional init JSON overrides.
`--init-config-json` and `--init-config-json-file` are init-only and fail fast on unknown keys/type mismatch.
`compatibility.selection_mode` is initialized to `strict`.
Before writing `config.toml`, only absolute-path style config fields normalize a leading `~` to the current user home directory (currently `v2ray.binary`). Relative-path fields (`v2ray.runtime_config_relpath`, `v2ray.log_relpath`) are persisted as-is.

## 6. Unified Node Schema
Each node stores:
- identity: `id`, `name`, `protocol`, `server`, `port`
- auth/transport details
- extensible `extra` fields
- metadata:
  - `source` (`man` or `sub:<name>`)
  - `hash_full`, `hash_url`, `hash_name`
  - `updated_at`
  - `deleted_at` (soft delete tombstone)
  - latency info (`tcp_ms`, `http_ms`, `tested_at`)

Manual `ob add --from-vv` stores the original vv schema payload under `extra.vv_schema` and keeps adapter extension payload under `extra.extensions`.

## 7. Subscription Update and Conflict Policy
On update:
- Exact content match (`hash_full`) updates timestamp only.
- URL/name-related collision (`hash_url` or `hash_name`) is treated as conflict.
- Conflict decision:
  - interactive: `Y/n/a`
  - non-interactive: `--yes keep|replace|new`
- Nodes missing in the latest subscription are soft-deleted (`deleted_at` set).

Group references are retained; missing/deleted members can be cleaned by `gp mod <group> clean`.

## 8. Client Abstraction and Compatibility
Client abstraction is introduced for future multi-client support.

## Interface
`ClientAdapter` defines:
- supported protocol list
- compatibility validation
- node -> outbound conversion

## Current adapters
- `V2rayAdapter`: implemented for VMess/VLESS/Trojan/Shadowsocks
- `SingboxAdapter`: placeholder, returns explicit "not implemented"

## Compatibility behavior
- List/show commands include:
  - `supported_by_current_client`
  - `unsupported_reason`
- Selection behavior is configurable:
  - `strict` (default): reject unsupported nodes at `ob use`
  - `defer`: allow selection, fail at startup (`v2 up`)

For `ob add --from-vv`:
- schema-valid nodes are persisted first
- add command prints warning if current client adapter cannot validate the node
- runtime render/start (`confgen`, `v2 up`) remains strict and fails on unsupported nodes

## 9. Runtime and Template Rendering
`confgen` and `v2 up` share generation pipeline:
1. collect active nodes from `current`
2. validate node compatibility with current client adapter
3. map nodes to client outbounds
4. load template (user file or built-in)
5. inject placeholders:
   - `{{OUTBOUNDS}}`
   - `{{SOCKS_PORT}}`
   - `{{HTTP_PORT}}`

`v2ray.http_port` is consumed by config rendering to generate local HTTP inbound configuration.

`v2 up` writes generated config to runtime path and spawns V2Ray process.
Process state is tracked in `state/v2ray.toml`.

## 10. Selector Syntax
Used by `ob use` and `gp mod add/rm`:
- `id:<node-id>` exact ID
- `name:<exact>` exact name
- `name^:<prefix>` name prefix
- `~:<keyword>` name substring
- unprefixed selector defaults to `<uuid-prefix>` match

Comma-separated values are supported.
If an unprefixed UUID prefix matches multiple nodes, selection fails and candidates are shown.

## 11. Offline Tools
- `tools config-generator` emits a self-contained HTML page (no external assets/network).
- The page builds vv schema JSON and copy-ready CLI command for `ob add --from-vv`.
- Command runs without requiring config-repo initialization.

## 12. Output Contract
`ls/status/current` style commands support `-j/--json`.
Without `-j`, list-style commands render as PostgreSQL-style tables.

JSON output is intended to be script-friendly:
- core fields are stable
- additive fields may be introduced in future versions

## 13. Current Limitations
- Route and DNS policy systems are not implemented.
- HTTP latency in node testing is direct HTTP timing, not per-node proxied timing yet.
- V2Ray runtime integration assumes local binary availability (`PATH` or configured binary).
- `sing-box` runtime/config generation is not implemented yet.
- `tools config-generator` import is currently best-effort for V2Ray outbound JSON.

## 14. Near-Term Extension Path
- Implement per-node proxied HTTP latency probing.
- Add complete `sing-box` adapter.
- Implement `route` and `dns` features.
- Add ratatui frontend on top of existing app/service/store layers.
