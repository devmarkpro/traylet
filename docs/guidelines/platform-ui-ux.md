# Cross-Platform UI and UX Design Guidelines

Every tray icon, popover, utility window, and Settings surface in `traylet` must follow this guide. The goal is simple: each operating system gets a crisp, modern, genuinely native interface instead of a uniform cross-platform card.

Frontend code expresses these rules through a root `data-platform` attribute (`"macos" | "windows" | "linux"`) paired with `data-theme` (`"light" | "dark"`), OS-provided accent color injection (`--accent`), and native window backdrop effects configured by the Rust host.

## Shared Foundations

### Theme, Accent, and Contrast

- **Automatic light and dark mode:** Follow the host OS appearance automatically at creation and on live theme changes. Never force a dark-only or light-only palette.
- **OS accent color:** Read the user's system accent color (and fall back cleanly to platform defaults: macOS `#0A84FF`, Windows `#0067C0`, Ubuntu/GNOME `#3584E4` or Ubuntu orange `#E95420` where appropriate) for active progress fills, primary indicators, and focus rings.
- **Contrast floor:** Body text must meet WCAG AA (`>= 4.5:1` against its actual layered or translucent surface). Muted labels and micro-captions must stay `>= 3.0:1` (`>= 4.5:1` whenever readable text size is under 12px).
- **Tabular numerals:** Every timer, duration, percentage, queue count, token count, and chart readout must use `font-variant-numeric: tabular-nums` so live refreshes never shift columns or jitter width.

### Typography and Hierarchy

- **Compact density:** Utility popovers are glanceable dashboards, not full web pages. Use uppercase tracked micro-headers (`10px` to `11px`, `600`/`700` weight, `0.06em` tracking) sparingly to separate sections.
- **No horizontal overflow:** Clamp container widths cleanly (`320px` to `360px` for popovers/utility windows) and truncate long names (`text-overflow: ellipsis`) rather than wrapping awkwardly or spawning horizontal scrollbars.

### Data Visualization and Micro-Interactions

- **7-day charts:** Render rounded vertical bars with a `2px` minimum baseline notch for zero/negligible days so the 7-day cadence stays legible. Hovering any bar highlights it and swaps the chart header subtitle with an exact formatted readout (`Mon 16 Dec · 7h 15m` or token breakdown).
- **Progress indicators:** Use thin (`3px` to `6px`) rounded tracks with smooth width transitions (`180ms` ease-out) and subtle container tracks.
- **Reduced motion:** Honor `@media (prefers-reduced-motion: reduce)` by disabling slide/scale entrance transforms and setting transition durations to `0ms`.
- **Keyboard and focus:** Visible `:focus-visible` outline (`2px solid var(--accent)`, `2px` offset) on every interactive button, toggle, bar/bank row, and input. `Esc` always dismisses an open popover or utility window.

### Visual Anti-Patterns (Strictly Avoid)

1. **No generic Electron boxes:** Never wrap views in heavy opaque `#1e1e1e` rectangles with fake drop-shadow cards disconnected from the OS desktop material.
2. **No fake window chrome:** Never draw custom macOS traffic lights on Windows/Linux or Windows caption glyphs on macOS. Use native window controls where windows have frames, and clean borderless surfaces where anchored.
3. **No Linux compositor blur:** Do not rely on CSS `backdrop-filter: blur()` or DWM-style translucent windows on Linux; GNOME/X11/Wayland blur support varies widely and causes ugly black artifacts. Use crisp flat layered Adwaita surfaces on Linux.
4. **No white flash on cold open:** Because WebView windows are created lazily after idle teardown, always create windows hidden and invoke reveal only after the frontend emits `ui-ready` following first paint.

---

## macOS (Liquid Glass and Native Vibrancy)

### Surface and Window Chrome

- **Material:** Native translucent popover vibrancy (`NSVisualEffectView` popover/HUD material in Rust) paired with semi-transparent inner card layers (`rgba(255,255,255,0.45)` light / `rgba(255,255,255,0.06)` dark) and crisp `0.5px` hairline separators (`rgba(0,0,0,0.08)` light / `rgba(255,255,255,0.12)` dark).
- **Concentric corner radii:** Outer popover `12px`, inner cards and chart wells `8px`, footer pills and status badges `6px`.
- **Anchoring:** Borderless floating popover (`320px` to `360px` wide, max content height `540px` before internal scroll) centered beneath the clicked menu bar status item with `6px` vertical gap from the menu bar, clamped inside the active monitor work area.
- **Motion:** Fast, crisp `120ms` opacity fade-in; instant hide on focus loss (`blur`) or `Esc`.

### Typography

- **Font stack:** `-apple-system, BlinkMacSystemFont, "SF Pro Text", "SF Pro Display", sans-serif`.
- **Scale:** Hero stat `26px` bold (`-0.02em`), section title `13px` semibold, body/row `12px` regular/medium, metadata `11px`, micro-label `10px` bold uppercase (`0.06em` tracking).

### Tray Presentation

- **Icons:** Monochrome template icons (`18px` @1x, `36px` @2x) so macOS automatically inverts them for light/dark wallpapers, switching to semantic accent or red tint only for goal-met or alarming states.
- **Live menu bar text:** Allowed and encouraged on macOS beside the icon (`4h 12m`, or compact queue count like `12`). Use monospaced-digit system font.
- **Interaction:** Left-click opens/toggles the anchored popover; right-click (or Control-click) opens the native context menu.

### Settings Window (macOS)

- Native titled window (`560px x 460px` default) using a macOS System Settings layout: translucent `180px` left sidebar listing General and installed modules, and a right pane of **grouped inset preference cards** (`10px` radius) with `1px` inner row dividers, right-aligned compact controls, and macOS-style pill switches.

---

## Windows 11 (Fluent Design System 2)

### Surface and Window Chrome

- **Material:** Native DWM Acrylic/Mica backdrop (`window-vibrancy` Acrylic for flyouts, Mica for Settings) paired with layered Fluent fill tokens:
  - Light: Flyout base `rgba(249,249,249,0.88)`, Card surface `rgba(255,255,255,0.72)`, subtle border `rgba(0,0,0,0.06)`.
  - Dark: Flyout base `rgba(32,32,32,0.88)`, Card surface `rgba(255,255,255,0.055)`, hairline border `rgba(255,255,255,0.08)` with a `1px` specular top highlight (`rgba(255,255,255,0.10)`).
- **Radii:** Outer flyout `8px`, inner cards `6px`, interactive buttons/pills/inputs `4px`.
- **Anchoring:** Bottom-right taskbar flyout (`340px` to `360px` wide) positioned above (or beside for top/left/right taskbars) the system tray icon with a `12px` margin from the screen edge and taskbar work area, matching Windows 11 Quick Settings / Notification Center geometry.
- **Motion:** `120ms cubic-bezier(0.1, 0.9, 0.2, 1)` entrance combining opacity `0 -> 1` and `translateY(6px -> 0)` (reversing direction automatically if taskbar is at top). Instant hide on focus loss (`blur`) or `Esc`.

### Typography

- **Font stack:** `"Segoe UI Variable Text", "Segoe UI Variable", "Segoe UI", sans-serif`.
- **Scale:** Hero stat `28px` semibold, section header `12px` semibold (`0.02em`), body/row `13px` regular/medium, caption `11.5px`, micro-label `11px` semibold.

### Tray Presentation

- **Dynamic RGBA icons (no live tray text):** Windows 11 taskbar tray slots are square (`16px` @100%, `24px` @150%, `32px` @200%) with no text label support. Render crisp high-contrast vector icons in Rust:
  - `workhours`: circular progress ring around a minimal clock center (accent fill when goal met, amber pause glyph when paused, dimmed gray when offline).
  - `hindsight`: clean brain/node emblem with a crisp corner status dot (red on alarming/failed/degraded/unauthorized) or compact 1-to-2-character queue badge when busy.
- **Hover tooltip:** Concise 2-to-4-line summary (`Today: 4h 12m (52% of 8h goal)\n7-day avg: 6h 40m`).
- **Interaction:** Left-click opens the anchored Fluent flyout; right-click opens the context menu.

### Settings Window (Windows 11)

- Native titled Mica window (`640px x 500px` default) following Windows 11 Settings: clean `200px` left navigation rail with `3px` vertical accent pill indicator on the active item, and right-hand Fluent **Settings Cards** (`6px` radius, `14px 16px` padding, `8px` vertical stack gap, `4px` inner border) with rounded pill toggle switches (`40px x 20px`) and explicit `On` / `Off` or helper subtexts.

---

## Debian / Ubuntu Linux (GNOME HIG and libadwaita)

### Surface and Window Chrome

- **Material:** Crisp opaque flat layered surfaces (zero blur) aligned with GNOME / libadwaita:
  - Light: Window background `#FAFAFA`, Card/Boxed-list surface `#FFFFFF`, subtle border `rgba(0,0,0,0.09)`, header bar `#F2F2F2`.
  - Dark: Window background `#242424`, Card/Boxed-list surface `#303030`, subtle border `rgba(255,255,255,0.08)`, header bar `#2B2B2B`.
- **Radii:** Utility/Settings window `12px` (compositor-managed), boxed-list cards `12px`, buttons and inputs `6px`, pill badges `999px`.
- **Placement and Chrome:** Because Wayland disallows arbitrary client window coordinates and GNOME AppIndicator opens menus on click, clicking `"Open <Module>"` opens a compact compositor-placed libadwaita utility window (`360px` wide) with a clean flat header bar (module title + circular close button), dismissable via close button, `Esc`, or optional focus loss.
- **Motion:** Clean `150ms ease-out` opacity/state transitions inside the window; let the Wayland/X11 compositor handle window open/close animation.

### Typography

- **Font stack:** `"Ubuntu Sans", "Cantarell", "Inter", system-ui, sans-serif`.
- **Scale:** Hero stat `24px` bold, window title `13px` bold, body/row `13px` regular/medium, subtitle `11.5px`, section header `11px` bold uppercase (`0.05em`).

### Tray Presentation (Idiomatic GNOME AppIndicator)

- **Icons:** Clean symbolic/minimal dynamic RGBA icons (`22px` / `24px` / `32px`) with high contrast on dark GNOME top panels and subtle status accents (red dot/tint for alarming states, progress ring for `workhours`).
- **Menu-first interaction:** Clicking the tray icon opens the `libayatana-appindicator3` menu directly:
  1. Disabled live summary line at the very top (e.g., `Today: 4h 12m (52%)` or `Hindsight: Healthy · 0 queued`).
  2. `"Open Work Hours"` / `"Open Hindsight"`.
  3. Module actions (for example `"Pause Tracking"` / `"Resume Tracking"`, `"Open Dashboard"`, `"Refresh"`).
  4. Separator, `"Settings..."`, `"Disable <Module>"`, separator, `"Quit Traylet"`.

### Settings Window (Debian / Ubuntu Linux)

- Native libadwaita Preferences style (`620px x 500px` default): flat sidebar navigation (`190px`) with rounded pill selection (`6px` radius) and Adwaita **Boxed Lists** (`12px` rounded groups with `1px` row dividers, `14px` row padding, row title + optional subtitle on the left, clean flat Adwaita pill toggle switch or boxed input on the right).

---

## Cross-Platform Comparison Matrix

| Dimension | macOS | Windows 11 | Debian / Ubuntu Linux |
| --- | --- | --- | --- |
| Window material | Native Vibrancy / Liquid Glass | DWM Acrylic (flyout) / Mica (Settings) | Solid layered Adwaita surfaces (no blur) |
| Light / Dark base | Translucent vibrancy | Translucent `#F9F9F9` / `#202020` + `1px` specular | Opaque `#FAFAFA` / `#242424` |
| Font family | SF Pro (`-apple-system`) | Segoe UI Variable | Ubuntu Sans / Cantarell / Inter |
| Radii (Outer / Card / Control) | `12px` / `8px` / `6px` | `8px` / `6px` / `4px` | `12px` / `12px` / `6px` |
| Tray indicator | Template icon + live text (`4h 12m`) | Dynamic 16/24/32px RGBA icon + tooltip | Symbolic/accent RGBA icon + top menu summary |
| Primary click | Left-click anchored popover; right-click menu | Left-click anchored flyout; right-click menu | Click opens AppIndicator menu (`Open <Module>`) |
| Module window placement | Anchored under menu bar icon | Anchored near taskbar tray (`12px` margin) | Compositor-placed utility window with close button |
| Settings layout | Sidebar + grouped inset cards | Left rail w/ accent bar + Fluent cards | Flat sidebar + Adwaita boxed lists |
| Entrance motion | `120ms` fade | `120ms` `6px` slide + fade | Compositor window transition (`150ms` inner) |
