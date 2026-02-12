# AGENTS

`vv` is a CLI-first manager for proxy subscriptions, nodes, groups, and local V2Ray runtime control.  

It stores subscription/group/node state under a config home (`VV_HOME` or platform config dir), lets users select active outbound nodes, then generates runtime config from templates for `v2ray` start/stop/status workflows.  

## 1. Technical Stack
- Language: Rust.
- CLI: `clap`.
- Data and config: `serde`, `serde_json`, `toml`.
- Logging: `log`, `env_logger`.
- Networking: `ureq`, `url`, `urlencoding`.
- Utilities: `anyhow`, `chrono`, `uuid`, `sha2`, `base64`, `hex`, `once_cell`, `strum`, `sys-locale`.

## 2. Code of Conduct
- Prefer small, reviewable, behavior-focused changes.
- Keep code simple, explicit, and testable.
- Do not introduce dependencies when equivalent in-repo code is reasonable.
- Never rewrite history or discard others' changes without explicit agreement.
- When there is a change on blueprint or behavior, update them into BLUEPRINT.md & README.md.

## 3. Project Structure
- `src/main.rs`: entrypoint.
- `src/cli.rs`: CLI argument definitions and parsing.
- `src/app.rs`: high-level app workflow and orchestration.
- `src/config.rs`: app configuration models and path resolution.
- `src/store.rs`: local state persistence.
- `src/client.rs`: client integration layer.
- `src/parser.rs`, `src/render.rs`, `src/model.rs`, `src/common.rs`: core domain parsing, rendering, models, and shared helpers.
- `src/ob/`: OB-specific parsing/data modules.
- `locales/`: localization resources.
- `README.md`: usage guide.
- `BLUEPRINT.md`: design notes and rationale.

## Hints
- See BLUEPRINT.md in the project root path to understand the design target
