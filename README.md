# traylet

Traylet is a modular system-tray host built with Tauri v2, Rust, and Svelte 5 for Windows 11, macOS, and Debian/Ubuntu Linux. It runs multiple small utilities inside one low-RAM process instead of keeping a separate WebView process alive for each tool.

## How It Works

- Background HTTP polling and tray icon updates run in pure Rust (`crates/traylet-core`).
- Popover and Settings WebViews are created on demand and torn down after an idle timeout (45 seconds by default for popovers, immediate on Settings close) so idle memory stays near pure-Rust levels.
- Each OS gets its own native surface, typography, layout, and tray interaction model as defined in [docs/guidelines/platform-ui-ux.md](docs/guidelines/platform-ui-ux.md).

## Built-in Modules

- `workhours`: Polls ActivityWatch (`/api/0/buckets/` and `/api/0/query/`) for today's active time against a daily goal, 7-day rolling chart, top 5 apps with configurable aliases, and local Pause/Resume control.
- `hindsight`: Monitors a Hindsight server (`/health`, `/version`, `/v1/default/banks`, bank stats, running operations, 7-day memory/LLM token charts, and Prometheus `/metrics`) with loopback/HTTPS token boundaries and same-origin redirect protection.

## Installation

Download the latest release bundle for your OS from GitHub Releases:

- Windows 11: NSIS installer (`.exe`) or MSI bundle
- macOS: `.dmg` / `.app` bundle (Apple Silicon and Intel)
- Debian / Ubuntu Linux: `.deb` package or `.AppImage`

## Configuration and CLI

Traylet reads and writes a single TOML file outside the repository:

- Windows: `%APPDATA%\traylet\config.toml`
- macOS and Linux: `$XDG_CONFIG_HOME/traylet/config.toml` (defaults to `~/.config/traylet/config.toml`)

You do not need to edit the file by hand. Traylet opens its native Settings window on first launch (and from any tray menu) to toggle modules, test connections, edit aliases, and pick token files. Inline API tokens are never saved to disk.

Supported CLI flags:

```text
traylet [--config <path>] [--settings]
traylet [--enable-login | --disable-login | --login-status]
traylet [--help | --version]
```

Start at Login is stored directly in the OS login item (not in `config.toml`), so provisioning scripts can manage `--enable-login` independently from configuration files.

## Local Development

```bash
# Pure-Rust core tests and clippy (runs without GTK headers on headless Linux/WSL2)
cargo test -p traylet-core
cargo clippy -p traylet-core --all-targets -- -D warnings

# Frontend typecheck and production build
cd ui
bun install
bun run check
bun run build
```

Full desktop bundling requires platform WebView dependencies (on Debian/Ubuntu: `libwebkit2gtk-4.1-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`, `patchelf`).

## Privacy and License

Traylet is public and MIT-licensed ([LICENSE](LICENSE)). Personal URLs, app aliases, and API token files belong strictly in your local user config outside this repository.
