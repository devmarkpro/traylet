# Agent Guidelines for `traylet`

Read this file before planning, writing docs, editing code, or committing changes in this repository.

## Repository Rules and Privacy Boundary

- `traylet` is a public MIT repository.
- Never commit secrets, API tokens, personal URLs, personal app-alias lists, or employer-specific widgets.
- All personal user configuration belongs outside the repository (`%APPDATA%\traylet\config.toml` on Windows; `$XDG_CONFIG_HOME/traylet/config.toml` or `~/.config/traylet/config.toml` on macOS and Linux).

## Documentation Structure (Strict)

| Path | Purpose | Git tracked |
| --- | --- | --- |
| `docs/specs/` | Product requirements and functional specs for features or tasks | Yes |
| `docs/adr/` | Short Architecture Decision Records (decision rationale ONLY) | Yes |
| `docs/guidelines/` | Generic reusable engineering and design guidelines | Yes |
| `docs/plans/` | Session implementation plans | No (gitignored) |

### Spec vs. ADR Separation

- **Specs (`docs/specs/`)** describe product requirements, user flows, functional contracts, and non-functional requirements. Use zero-padded sequential numbers (`NNNN-short-kebab-title.md`, indexed in [docs/specs/README.md](docs/specs/README.md)) and link to ADRs rather than duplicating decision rationale.
- **ADRs (`docs/adr/`)** MUST ONLY record the reasoning behind architectural or product decisions discussed in a session. Keep every ADR short, simple, and free of implementation details or code snippets. Every ADR must strictly follow the template in [docs/adr/README.md](docs/adr/README.md) (`Status`, `Date`, `Context`, `Decision`, `Alternatives Considered`, `Consequences`).
- **Immutability after merge**: Specs (`docs/specs/NNNN-*.md`) and ADRs (`docs/adr/NNNN-*.md`) are immutable once merged to `main`. Never modify or delete a merged spec or ADR. When requirements or decisions change, create a new spec or ADR that explicitly references and supersedes the earlier one (and update the index in `docs/specs/README.md` or `docs/adr/README.md` when adding a new spec or ADR).
- **Diagrams**: Every diagram in `docs/specs/` and `docs/adr/` MUST be written in Mermaid (` ```mermaid ` fenced blocks). Never use ASCII box diagrams.
- **Plans (`docs/plans/`)**: Keep implementation plans inside `docs/plans/` only. Never commit plans to git.

## UI and UX Consistency

- All frontend, tray icon, popover, utility window, and Settings work MUST follow [docs/guidelines/platform-ui-ux.md](docs/guidelines/platform-ui-ux.md) for macOS, Windows 11, and Debian/Ubuntu Linux.

## Mandatory Review Before Finalizing Specs, ADRs, or Major Changes

- Use **Gemini 4 Carbon** (when available in your harness; otherwise the highest-capability frontier reviewer model) to review specs, ADRs, and major architectural changes.
- Run the repository reviewer agent at `.claude/agents/repo-standards-reviewer.md` (symlinked at `.agents/agents/repo-standards-reviewer.md`) before committing specs, ADRs, guidelines, or cross-cutting PR changes so directory placement, ADR template compliance, immutability of merged specs/ADRs, Mermaid diagrams, platform UI guidelines, and privacy rules are always verified.

## Workspace Layout and Verification

- `crates/traylet-core`: pure-Rust config, schema, modules, and RGBA icon renderer (no GUI/Tauri dependencies; runs `cargo test` in any Linux/WSL2/macOS/Windows environment).
- `src-tauri`: thin Tauri v2 desktop host (tray icons, lazy WebView lifecycle, OS effects, wake events, autostart).
- `ui`: Svelte 5 + TypeScript + Vite frontend with per-OS token layers (`data-platform="macos" | "windows" | "linux"`).
