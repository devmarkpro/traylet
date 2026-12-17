# 0002: Svelte 5, Per-OS Token Layers, and Schema-Driven Settings

- Status: Accepted
- Date: 2026-12-17

## Context

Each `traylet` module can have completely different configuration fields (URLs, goals, intervals, token-file paths, app-name aliases), and users should not have to edit a config file by hand. External dotfiles or provisioning scripts still need one predictable config file plus headless Start at Login wiring without fighting saved settings, and every module's UI should feel modern and native on macOS, Windows 11, and Debian/Ubuntu rather than forcing one OS aesthetic everywhere.

## Decision

Use a single Svelte 5 and TypeScript frontend with shared semantic UI primitives styled by per-OS design token layers, backed by native OS window effects and governed by committed platform UI/UX guidelines. Manage one local TOML config file through a schema-driven Settings window where each module declares its typed sections and fields, while never writing inline API tokens to disk. Keep Start at Login out of the config file so the OS login item is the single source of truth, controllable both from Settings and via headless pre-GUI CLI flags.

## Alternatives Considered

- Config file and CLI only (no Settings UI): simpler to build and fits scripted provisioning, but forces users to hand-edit TOML whenever they adjust module settings.
- React with platform UI kits and custom per-module Settings forms: familiar ecosystem and bespoke layouts, but increases bundle size (slower lazy WebView cold-open) and duplicates Settings UI and validation work for every new module.
- Vanilla TypeScript without a framework: smallest possible bundle, but interactive charts, live progress indicators, and dynamic key-value editors become verbose and brittle to maintain.

## Consequences

- Lazy WebView cold-starts stay snappy because Svelte 5 compiles to a minimal runtime.
- Adding future modules requires declaring a typed config schema and module view instead of building a bespoke Settings screen.
- Upfront care is required to build accurate OS-native token and primitive layers for macOS, Windows 11, and Debian/Ubuntu.
- Keeping Start at Login out of the config file eliminates sync conflicts between scripted provisioning and the Settings UI.
