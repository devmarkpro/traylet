<script lang="ts">
  import { onMount } from "svelte";
  import { getPlatformInfo, listenEvent } from "./lib/ipc";
  import type { PlatformKind, ThemeKind } from "./lib/types";
  import HindsightView from "./views/HindsightView.svelte";
  import SettingsView from "./views/SettingsView.svelte";
  import WorkHoursView from "./views/WorkHoursView.svelte";

  let platform = $state<PlatformKind>("windows");
  let theme = $state<ThemeKind>("dark");
  let configPath = $state("~/.config/traylet/config.toml");
  let routeHash = $state(typeof window !== "undefined" ? window.location.hash : "#/settings");

  function syncRootAttributes(p: PlatformKind, t: ThemeKind, accent?: string | null) {
    const root = document.documentElement;
    root.dataset.platform = p;
    root.dataset.theme = t;
    if (accent) {
      root.style.setProperty("--accent", accent);
    }
  }

  onMount(() => {
    const onHash = () => {
      routeHash = window.location.hash || "#/settings";
    };
    window.addEventListener("hashchange", onHash);

    let unlistenTheme: (() => void) | undefined;
    (async () => {
      const info = await getPlatformInfo();
      platform = info.platform;
      theme = info.theme;
      configPath = info.configPath;
      syncRootAttributes(platform, theme, info.accentHex);

      unlistenTheme = await listenEvent<{ theme: ThemeKind; accentHex?: string | null }>(
        "platform-theme-changed",
        (ev) => {
          theme = ev.theme;
          syncRootAttributes(platform, theme, ev.accentHex);
        }
      );
    })();

    return () => {
      window.removeEventListener("hashchange", onHash);
      unlistenTheme?.();
    };
  });

  let parsed = $derived.by(() => {
    const clean = routeHash.replace(/^#\/?/, "");
    const parts = clean.split("/").filter(Boolean);
    if (parts[0] === "popover" && parts[1]) {
      return { kind: "popover" as const, moduleId: parts[1] };
    }
    if (parts[0] === "settings") {
      return { kind: "settings" as const, tab: parts[1] ?? "general" };
    }
    return { kind: "settings" as const, tab: "general" };
  });
</script>

{#if parsed.kind === "popover" && parsed.moduleId === "workhours"}
  <WorkHoursView {platform} />
{:else if parsed.kind === "popover" && parsed.moduleId === "hindsight"}
  <HindsightView {platform} />
{:else if parsed.kind === "settings"}
  <SettingsView {platform} {configPath} initialTab={parsed.tab} />
{:else}
  <SettingsView {platform} {configPath} initialTab="general" />
{/if}
