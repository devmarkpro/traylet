# 0003: Idiomatic GNOME AppIndicator Model on Debian/Ubuntu Linux

- Status: Accepted
- Date: 2026-12-17

## Context

On Debian and Ubuntu desktops running GNOME on Wayland (the default session), the standard Linux AppIndicator tray backend does not emit left-click activation events or expose tray icon screen coordinates, GNOME opens the tray menu directly on click without hover tooltips, and Wayland prevents client applications from positioning windows at arbitrary screen coordinates.

## Decision

Adopt the idiomatic GNOME AppIndicator model on Linux instead of forcing tray-anchored popovers onto Wayland. Clicking a module tray icon on Linux opens its tray menu directly with a live status summary at the top and an open action that launches a compositor-placed libadwaita utility window sharing the same lazy WebView teardown lifecycle. Keep tray-anchored popover positioning scoped to macOS and Windows.

## Alternatives Considered

- Custom Linux StatusNotifierItem tray backend replacing Tauri's default Linux tray layer: adds direct left-click activation on KDE and some X11 panels, but GNOME's AppIndicator extension still prefers menus and Wayland still blocks client-side window positioning, adding custom DBus tray maintenance for partial benefit.

## Consequences

- Debian and Ubuntu GNOME users get predictable native tray behavior with no mispositioned off-screen popovers.
- Quick status glances on Linux rely on the dynamic tray icon and the top summary row inside the tray menu instead of hover tooltips.
- Multi-monitor tray-anchor positioning logic only needs to target macOS and Windows.
