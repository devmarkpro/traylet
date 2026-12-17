# 0001: Traylet Product Specification

- Date: 2026-12-17

Traylet is a public, MIT-licensed desktop host for modular system-tray utilities on Windows 11, macOS, and Debian/Ubuntu Linux. It runs multiple small utilities inside one low-RAM process so personal tools share a single runtime without keeping background WebViews resident in memory.

Decision rationales for the architecture, UI stack, Settings model, and Linux interaction model live in:
- [ADR 0001: Tauri v2 Multi-Icon Host with Lazy WebView Teardown](../adr/0001-tauri-v2-multi-icon-lazy-webview-host.md)
- [ADR 0002: Svelte 5, Per-OS Token Layers, and Schema-Driven Settings](../adr/0002-svelte-5-os-tokens-and-schema-driven-settings.md)
- [ADR 0003: Idiomatic GNOME AppIndicator Model on Debian/Ubuntu Linux](../adr/0003-linux-gnome-wayland-appindicator-model.md)

## Product Scope

### In Scope (v1)

- Committed per-platform UI/UX guidelines (`docs/guidelines/platform-ui-ux.md`) for macOS, Windows 11, and Debian/Ubuntu Linux before UI implementation.
- Single multi-icon desktop host supporting compiled-in modules, single-instance locking, native Start at Login, OS wake-from-sleep refresh, and lazy WebView teardown.
- Single local TOML config file paired with a friendly, OS-native, schema-driven Settings window so users do not need to edit TOML by hand.
- Initial module parity for `workhours` (ActivityWatch) and `hindsight` (Hindsight Monitor), with modern OS-native UIs.
- Dynamic vector-rendered RGBA tray icons for Windows and Linux, plus live menu bar text on macOS.
- Automated CI checks and cross-platform GitHub Actions release binaries (Windows, macOS, Linux).

### Out of Scope (v1)

- Runtime third-party plugin or WASM loading.
- Cloud sync, user accounts, or telemetry.
- Persisting inline API tokens or secrets to disk.
- Employer-specific widgets or personal defaults committed to this repository.

## System Overview

```mermaid
flowchart LR
    subgraph Core["traylet-core (Pure Rust)"]
        Cfg["Config Store (TOML)"]
        Schema["ConfigSchema Registry"]
        WH["workhours Module"]
        HS["hindsight Module"]
        Icons["Dynamic RGBA Icon Renderer"]
    end

    subgraph Host["src-tauri (Desktop Host)"]
        CLI["Pre-Tauri Headless CLI"]
        Tray["Multi-Icon Tray Manager"]
        Life["Lazy WebView Lifecycle"]
        OS["OS Effects, Wake, Autostart, Lock"]
    end

    subgraph UI["ui (Svelte 5 + Per-OS Tokens)"]
        Pop["Module View (#/popover/:id)"]
        Set["Settings Window (#/settings)"]
    end

    Cfg --> WH
    Cfg --> HS
    WH --> Icons
    HS --> Icons
    Icons --> Tray
    Schema --> Life
    Tray --> Life
    OS --> Tray
    OS --> Life
    CLI -.->|"Exits before GUI"| OS
    Life <-->|"IPC only while window is alive"| Pop
    Life <-->|"IPC only while window is alive"| Set
```

## Host Requirements

### Pre-Tauri CLI and Single Instance

- CLI signature: `traylet [--config <path>] [--settings] [--enable-login | --disable-login | --login-status] [--help] [--version]`.
- `--enable-login`, `--disable-login`, `--login-status`, `--help`, and `--version` execute headlessly before acquiring the single-instance lock or starting the GUI loop, then exit immediately (`--login-status` prints `enabled` or `disabled` and exits `0`; enable/disable exit `0` on success or `1` on failure).
- On Windows, headless CLI flags attach to the parent console (`AttachConsole(ATTACH_PARENT_PROCESS)`) so stdout reaches PowerShell, cmd, or WSL scripts.
- GUI startup acquires a single-instance lock keyed by the canonical config file path hash. Re-launching with the same config focuses or opens the Settings window in the running instance; launching with a different `--config <path>` runs isolated.

### Configuration and Settings UX

- Default config path: `%APPDATA%\traylet\config.toml` on Windows; `$XDG_CONFIG_HOME/traylet/config.toml` (falling back to `~/.config/traylet/config.toml`) on macOS and Linux. Overridable via `--config <path>` or `TRAYLET_CONFIG`.
- Single versioned TOML file (`version = 1`), `[general]` section (`idle_teardown_secs`, default `45`, range `15` to `300`), and `[modules.<id>]` sections (`enabled` plus module-specific keys).
- Start at Login is NOT stored in `config.toml`; the OS login item is the single source of truth, read and toggled directly from Settings or CLI flags.
- Saving in Settings validates all fields in Rust, writes atomically via temp file + rename in the same directory, preserves unknown keys where practical, and hot-reloads affected modules without restarting Traylet.
- First launch with no existing `config.toml` opens Settings automatically so the user can enable and configure modules.
- If all modules are disabled, Traylet keeps one minimal "Traylet" tray icon with "Open Settings..." and "Quit Traylet".
- Each module declares a typed `ConfigSchema` (sections and field types: `Bool`, `Int { min, max, unit }`, `Text`, `Url`, `FilePath`, `KeyValueMap`, `Enum`, plus optional `test_connection` action) rendered with OS-native Settings controls.

### Platform Tray and Window Behavior

```mermaid
flowchart TD
    Click["User interacts with module tray icon"] --> OS{"Operating System"}
    OS -->|"macOS / Windows (Left click)"| Anchor["Create or reuse module WebView anchored near tray"]
    OS -->|"macOS / Windows (Right click)"| Menu["Open context menu (module actions, Settings, Disable, Quit)"]
    OS -->|"Linux GNOME/Wayland (Click)"| AppInd["Open AppIndicator menu (live summary + Open Module + actions)"]
    AppInd -->|"Select Open Module"| CompWin["Create or reuse libadwaita utility window (compositor placed)"]
    Anchor -->|"Blur or Close"| Grace["Hide immediately + start 45s idle teardown timer"]
    CompWin -->|"Close, Esc, or Blur"| Grace
    Grace -->|"Timer expires while hidden"| Destroy["Destroy WebView window (return to pure-Rust RAM)"]
```

- macOS and Windows: left-click opens the module popover anchored near the tray click area (below menu bar on macOS; above taskbar bottom-right on Windows), shown only after first paint (`ui-ready`) to avoid white flashes. Right-click opens the context menu (module actions, separator, "Settings...", "Disable <Module>", separator, "Quit Traylet").
- Debian/Ubuntu Linux (GNOME + Wayland): clicking the icon opens its AppIndicator menu directly, with a disabled live status summary line at the top (for example `Today: 4h 12m (52%)` or `Hindsight: Healthy (0 queued)`), an `"Open Work Hours"` / `"Open Hindsight"` action right below it, module actions, separator, `"Settings..."`, `"Disable <Module>"`, separator, and `"Quit Traylet"`. Opening the module displays a compositor-placed libadwaita utility window dismissable via close button, `Esc`, or focus loss.
- Settings window opens from any module view's gear button, any tray menu's "Settings...", or `--settings`, and destroys its WebView immediately on close.
- OS wake-from-sleep events (Windows `WM_POWERBROADCAST`, macOS `NSWorkspaceDidWakeNotification`, Linux logind `PrepareForSleep(false)`) trigger an immediate refresh across enabled modules.

## Module Specifications

### Module A: `workhours` (ActivityWatch)

#### Configuration

- `enabled` (bool)
- `api_url` (URL, default `http://localhost:5600`)
- `daily_goal_hours` (int, 1 to 16, default `8`)
- `refresh_interval_sec` (int, 15 to 600, default `60`)
- `app_aliases` (key-value map, default empty; placeholder examples shown in Settings UI only)

#### Data and Logic Parity

- Bucket discovery: `GET /api/0/buckets/` (`{ "<bucket_id>": { hostname, last_updated, created } }`). Select the most recently updated `aw-watcher-afk_*` bucket (by `last_updated`, falling back to `created`) and the `aw-watcher-window_*` bucket with matching `hostname`. Re-discover whenever either bucket is missing or a query returns non-2xx.
- Query: `POST /api/0/query/` with 7 local-timezone ISO-8601 timeperiods (6 calendar days ago through today) and AQL:
  - `afk = query_bucket("<afk_bucket>");`
  - `not_afk = filter_keyvals(afk, "status", ["not-afk"]);`
  - Daily active total is `sum_durations(not_afk)` directly from the AFK bucket.
  - When `window_bucket` is present: intersect `win` with `not_afk`, `merge_events_by_keys(win, ["app"])`, `sort_by_duration(by_app)`, and return `limit_events(by_app, 16)`.
- Rolling 7-day summary: `Week` is the sum of all 7 days; `7d avg` is the mean of active days (`seconds > 60`); `Peak` is the maximum single day.
- App alias pipeline: look up `app_aliases` by exact raw app name first, then case-insensitive match, then case-insensitive match after stripping a trailing `.exe` suffix on Windows. Merge durations for raw apps mapping to the same display name before filtering `duration >= 30s` and taking Top 5.
- Local Pause/Resume security boundary and state rules:
  - `is_local_instance`: `api_url` is strict canonical loopback (`localhost`, `::1`, or canonical decimal `127.0.0.0/8`) AND (`afk_hostname` is empty OR matches local hostname case-insensitively with optional `.local` stripped).
  - `can_control_activitywatch`: `is_local_instance` AND (installed ActivityWatch binary/app exists OR running ActivityWatch process exists).
  - `primary_action_is_resume`: no running ActivityWatch process AND (`paused` OR `!online`). No separate persistent paused-state file is required.
  - Pause: send `POST /api/0/buckets/<encoded_afk_bucket>/heartbeat?pulsetime=1` (`{ timestamp, duration: 0, data: { status: "afk" } }`), terminate local ActivityWatch (`aw-qt.exe` process tree on Windows, `ActivityWatch.app` on macOS, `aw-qt` on Linux), verify exit before marking `paused = true`, and surface an error if exit timed out or the AFK heartbeat failed.
  - Resume: launch ActivityWatch from standard OS paths (`%LOCALAPPDATA%\Programs\ActivityWatch\aw-qt.exe`, `%ProgramFiles%\ActivityWatch\aw-qt.exe`, `/Applications/ActivityWatch.app`, `~/Applications/ActivityWatch.app`, or `aw-qt` on Linux `PATH`) and poll briefly until online. If ActivityWatch is launched externally while paused, the next refresh clears `paused` automatically.

#### Tray and View Requirements

- macOS tray: clock/pause icon plus live short duration (`4h 12m`, or `--` when offline).
- Windows/Linux tray: dynamic RGBA icon with daily goal progress ring, goal-met accent, paused badge, or dimmed offline state.
- Tooltip (macOS/Windows) and menu summary (Linux): today total, `% of goal`, and 7-day average (or paused/offline state).
- View: Today hero duration with `% of goal` badge, progress bar, `7d avg` / `Week` / `Peak` summary, interactive 7-day bar chart with goal line and hover readout, Top 5 apps today, and footer actions (Open ActivityWatch, Pause/Resume when controllable, Refresh, Settings).

### Module B: `hindsight` (Hindsight Monitor)

#### Configuration

- `enabled` (bool)
- `api_url` (URL, default `http://127.0.0.1:8888`)
- `dashboard_url` (URL, default `http://127.0.0.1:9999`; empty hides dashboard links)
- `token_file` (file path, default empty; runtime env fallback `HINDSIGHT_API_TOKEN_FILE`, then in-memory-only `HINDSIGHT_API_TOKEN`)
- `refresh_interval_sec` (int, 10 to 3600, default `30`)
- `show_queue_count` (bool, default `true`)
- `check_for_updates` (bool, default `true`)

#### Security Boundaries

- Bearer tokens may only be sent to `https://` URLs or strict canonical loopback hosts (`localhost`, `::1`, canonical decimal `127.0.0.0/8`). Otherwise fail with `error_code = "insecure-url"`.
- Off-origin HTTP redirects (different scheme, host, or effective port) are refused so `Authorization` headers cannot leak.
- Token cleaning: first line, trimmed, strip optional `Bearer ` prefix, printable ASCII (`0x21..=0x7E`), max 4096 chars.
- Response body cap: 2 MiB; saturating/clamped integer math on all server counts and durations.

#### Data and Logic Parity

- Core poll:
  - `GET /health`: `{ status, database, db_pool_in_use, db_pool_max, db_pool_waiting }` (`healthy = status == "healthy"`, `database_ok = database == "connected"`). HTTP 503 marks reachable with `error_code = "unhealthy"`; HTTP 401/403 marks reachable with `error_code = "unauthorized"`.
  - `GET /version`: `{ api_version, features: { llm_trace } }`.
  - `GET /v1/default/banks`: `{ banks: [{ bank_id, name }] }`. Ignore empty or `> 200`-char `bank_id`, cap stats fan-out at 50 banks, and track `banks_listed` vs shown `banks` for partial-totals warnings.
  - Parallel `GET /v1/default/banks/{encoded_id}/stats`: `{ total_nodes, total_observations, total_documents, pending_operations, failed_operations, pending_consolidation, failed_consolidation, operations_by_status: { processing }, last_memory_write_at }`. Sort banks busiest first (`pending + failed` desc), then `last_memory_write_at` desc, then name asc. Aggregate totals with saturating addition; set `stats_complete = false` if any bank stats request fails.
  - `GET /metrics` (only while module view is open): parse Prometheus lines for `hindsight_llm_calls_total` (total calls, plus failures when labels contain `success="false"`), `hindsight_llm_tokens_input_tokens_total`, `hindsight_llm_tokens_output_tokens_total`, `process_resident_memory_bytes`, and `process_start_time_seconds` (bounded `< 4_102_444_800.0`).
- Status precedence: `loading` -> `offline` -> `unauthorized` -> `degraded` (other error, unhealthy/DB down, or `!stats_complete`) -> `failed` (`failed > 0 || failed_consolidation > 0`) -> `busy` (`pending > 0 || processing > 0`) -> `idle`.
  - `is_online`: `degraded | failed | busy | idle`.
  - `is_alarming` (red tray icon and alert styling): `failed | degraded | unauthorized`.
- Open-view active polling and insights:
  - Switch poll cadence to 5 seconds while the module view is open; return to `refresh_interval_sec` on close.
  - Running operations: for up to 5 busy banks (`pending > 0 || processing > 0`), fetch `GET /v1/default/banks/{encoded_id}/operations?status=processing&exclude_parents=true&limit=10`, filter `status == "processing"`, sort by `started_at` asc, display top 5 with progress bars when `total > 0`.
  - 7-day history (60-second cache with per-bank partial-retry caching): fetch `/v1/default/banks/{encoded_id}/stats/memories-timeseries?period=7d` (`facts = world + experience`, `observations = observation`) and, when `features.llm_trace == true`, `/v1/default/banks/{encoded_id}/llm-requests/stats?period=7d` (`errors = sum(statuses where key != "success")`, `tokens = total > 0 ? total : input + output`). Aggregate into 7 UTC days (`yyyy-MM-dd`). Mark history partial if any bank fetch failed.
- Optional daily GitHub release check: `https://api.github.com/repos/hindsightai/hindsight/releases/latest` (skip drafts/prereleases; compare `major.minor.patch`).

#### Tray and View Requirements

- macOS tray: brain icon (alarming red on `failed`/`degraded`/`unauthorized`, dimmed on `offline`) plus optional queue count text.
- Windows/Linux tray: dynamic RGBA brain icon with colored status dot and compact queue count badge.
- Tooltip (macOS/Windows) and menu summary (Linux): server status, queued/failed counts, processing count, and total memories across bank count.
- View: Hero status header with version badge, optional update banner, 3x2 totals grid (Queue, Failed, Consolidation, Memories, Observations, Documents) with partial-totals footnote when applicable, two interactive 7-day charts (stacked Facts + Observations; LLM tokens with red error dots and hover readouts), Running Now operations with progress bars, clickable Banks list opening `<dashboard_url>/banks/<encoded_id>`, Server details (version, uptime, DB pool, RSS memory, and fallback `/metrics` LLM calls/tokens shown only when `!history.llm_available`), footer actions (Open Dashboard, Refresh, Settings), and last-updated timestamp.

## Non-Functional Requirements

- Idle memory target: ~8 to 15 MB with no open WebView windows.
- Cold-open polish: no white flash on popover or Settings creation; show only after `ui-ready`.
- Cross-platform native look: every view and Settings control must conform to `docs/guidelines/platform-ui-ux.md`.
- Public repo hygiene: zero secrets, personal defaults, or employer-specific code in version control.
- CI and Release: `.github/workflows/ci.yml` verifies Rust tests, clippy, and frontend build; `.github/workflows/release.yml` builds and publishes Windows, macOS, and Linux artifacts on `v*` tags.
