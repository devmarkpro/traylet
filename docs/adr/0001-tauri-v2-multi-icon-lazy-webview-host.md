# 0001: Tauri v2 Multi-Icon Host with Lazy WebView Teardown

- Status: Accepted
- Date: 2026-12-17

## Context

Existing macOS menu bar utilities for ActivityWatch and Hindsight need to run natively on Windows 11, macOS, and Linux alongside future small personal tray tools. Running each utility as a separate resident-WebView app multiplies idle RAM (70 to 130 MB per WebView2 tree), maintaining three native UI codebases triples work for every new tool, and fresh Windows machines should not need Rust and MSVC Build Tools just to install prebuilt utilities.

## Decision

Build `traylet` as a single multi-icon Tauri v2 host binary in a public MIT repository with pure-Rust background polling and lazy WebView windows that are created on demand and destroyed after closing. Publish prebuilt cross-platform release binaries via public GitHub Actions, and keep all personal configuration and secrets outside the repository in the user's local config directory.

```mermaid
stateDiagram-v2
    [*] --> IdlePureRust: Startup (low RAM)
    IdlePureRust --> WebViewActive: User opens popover or Settings
    WebViewActive --> HiddenGrace: Popover closes (idle grace timer)
    HiddenGrace --> WebViewActive: User reopens before timeout
    HiddenGrace --> IdlePureRust: Grace timer expires (destroy WebView)
    WebViewActive --> IdlePureRust: Settings closes (destroy immediately)
```

## Alternatives Considered

- Separate Tauri binary per utility: simpler isolation, but multiplies idle memory and host boilerplate for every new utility.
- Three native UI frontends (SwiftUI, WinUI 3, GTK4) over a Rust core: lowest memory while open, but triples UI implementation and maintenance effort for every module.
- Always-resident hidden WebView window: removes cold-open latency, but keeps 70 to 130 MB of WebView memory resident indefinitely.

## Consequences

- Idle memory stays near pure-Rust levels (~8 to 15 MB) while hosting multiple tray icons in one process.
- Reopening a popover after teardown incurs a brief cold-open, mitigated by keeping the frontend lightweight and revealing the window only after first paint.
- Separating pure-Rust core logic from the desktop shell allows full unit testing on headless Linux and WSL2 without GUI development headers.
