import type {
  AppConfigPayload,
  ConnectionTestResult,
  HindsightSnapshot,
  ModuleActionResult,
  ModuleDescriptor,
  PlatformInfo,
  WorkHoursSnapshot,
} from "./types";

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
  }
}

function isTauri(): boolean {
  return typeof window !== "undefined" && Boolean(window.__TAURI_INTERNALS__);
}

async function tauriInvoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(cmd, args);
}

export async function listenEvent<T>(
  event: string,
  handler: (payload: T) => void
): Promise<() => void> {
  if (!isTauri()) {
    return () => {};
  }
  const { listen } = await import("@tauri-apps/api/event");
  return listen<T>(event, (ev) => handler(ev.payload));
}

export async function getPlatformInfo(): Promise<PlatformInfo> {
  if (isTauri()) return tauriInvoke<PlatformInfo>("get_platform_info");
  const dark =
    typeof window !== "undefined" &&
    window.matchMedia?.("(prefers-color-scheme: dark)").matches;
  return {
    platform: "windows",
    theme: dark ? "dark" : "light",
    accentHex: null,
    configPath: "~/.config/traylet/config.toml",
  };
}

export async function getSettingsSchema(): Promise<ModuleDescriptor[]> {
  if (isTauri()) return tauriInvoke<ModuleDescriptor[]>("get_settings_schema");
  return MOCK_SCHEMA;
}

export async function getConfig(): Promise<AppConfigPayload> {
  if (isTauri()) return tauriInvoke<AppConfigPayload>("get_config");
  return structuredClone(mockConfig);
}

export async function saveConfig(config: AppConfigPayload): Promise<void> {
  if (isTauri()) {
    await tauriInvoke<void>("save_config", { config });
    return;
  }
  mockConfig = structuredClone(config);
}

export async function reloadConfigFromDisk(): Promise<AppConfigPayload> {
  if (isTauri()) return tauriInvoke<AppConfigPayload>("reload_config");
  return structuredClone(mockConfig);
}

export async function getAutostartStatus(): Promise<boolean> {
  if (isTauri()) return tauriInvoke<boolean>("get_autostart_status");
  return mockAutostart;
}

export async function setAutostart(enabled: boolean): Promise<boolean> {
  if (isTauri()) return tauriInvoke<boolean>("set_autostart", { enabled });
  mockAutostart = enabled;
  return mockAutostart;
}

export async function testModuleConnection(
  moduleId: string,
  moduleConfig: Record<string, unknown>
): Promise<ConnectionTestResult> {
  if (isTauri()) {
    return tauriInvoke<ConnectionTestResult>("test_module_connection", {
      moduleId,
      moduleConfig,
    });
  }
  return { ok: true, message: `Preview mock: ${moduleId} reachable` };
}

export async function pickFile(title?: string): Promise<string | null> {
  if (isTauri()) return tauriInvoke<string | null>("pick_file", { title: title ?? null });
  return null;
}

export async function getModuleSnapshot<T>(moduleId: string): Promise<T> {
  if (isTauri()) {
    return tauriInvoke<T>("get_module_snapshot", { moduleId });
  }
  if (moduleId === "workhours") return MOCK_WORKHOURS as unknown as T;
  return MOCK_HINDSIGHT as unknown as T;
}

export async function invokeModuleAction(
  moduleId: string,
  actionId: string
): Promise<ModuleActionResult> {
  if (isTauri()) {
    return tauriInvoke<ModuleActionResult>("invoke_module_action", { moduleId, actionId });
  }
  return { ok: true, message: null };
}

export async function openSettings(moduleId?: string): Promise<void> {
  if (isTauri()) {
    await tauriInvoke<void>("open_settings", { moduleId: moduleId ?? null });
  } else {
    window.location.hash = moduleId ? `#/settings/${moduleId}` : "#/settings";
  }
}

export async function openExternalUrl(url: string): Promise<void> {
  if (isTauri()) {
    await tauriInvoke<void>("open_external_url", { url });
  } else {
    window.open(url, "_blank", "noopener");
  }
}

export async function closePopover(): Promise<void> {
  if (isTauri()) await tauriInvoke<void>("close_popover");
}

export async function closeSettings(): Promise<void> {
  if (isTauri()) await tauriInvoke<void>("close_settings");
}

export async function notifyUiReady(windowLabel: string): Promise<void> {
  if (isTauri()) await tauriInvoke<void>("notify_ui_ready", { windowLabel });
}

// ---------------- Dev Browser Preview Mocks ----------------

let mockAutostart = false;
let mockConfig: AppConfigPayload = {
  version: 1,
  general: { idle_teardown_secs: 45 },
  modules: {
    workhours: {
      enabled: true,
      api_url: "http://localhost:5600",
      daily_goal_hours: 8,
      refresh_interval_sec: 60,
      app_aliases: {},
    },
    hindsight: {
      enabled: true,
      api_url: "http://127.0.0.1:8888",
      dashboard_url: "http://127.0.0.1:9999",
      token_file: "",
      refresh_interval_sec: 30,
      show_queue_count: true,
      check_for_updates: true,
    },
  },
};

const MOCK_SCHEMA: ModuleDescriptor[] = [
  {
    id: "workhours",
    display_name: "Work Hours",
    description: "Track daily active time and top apps from ActivityWatch.",
    supports_connection_test: true,
    schema: {
      sections: [
        {
          id: "connection",
          title: "ActivityWatch Server",
          fields: [
            {
              key: "api_url",
              label: "API URL",
              kind: { type: "url", allow_empty: false },
              default: { type: "string", value: "http://localhost:5600" },
              required: true,
              placeholder: "http://localhost:5600",
            },
          ],
        },
        {
          id: "tracking",
          title: "Goals & Polling",
          fields: [
            {
              key: "daily_goal_hours",
              label: "Daily Goal",
              kind: { type: "int", min: 1, max: 16, unit: "hours" },
              default: { type: "int", value: 8 },
              required: true,
            },
            {
              key: "refresh_interval_sec",
              label: "Refresh Interval",
              kind: { type: "int", min: 15, max: 600, unit: "seconds" },
              default: { type: "int", value: 60 },
              required: true,
            },
          ],
        },
        {
          id: "aliases",
          title: "App Name Aliases",
          fields: [
            {
              key: "app_aliases",
              label: "Aliases",
              kind: {
                type: "key_value_map",
                key_label: "Raw App",
                value_label: "Display Name",
                example_pairs: [
                  ["Code", "VS Code"],
                  ["Google Chrome", "Chrome"],
                ],
              },
              default: { type: "map", value: {} },
              required: false,
            },
          ],
        },
      ],
    },
  },
  {
    id: "hindsight",
    display_name: "Hindsight Monitor",
    description: "Monitor Hindsight banks, operations, LLM token usage, and server health.",
    supports_connection_test: true,
    schema: {
      sections: [
        {
          id: "endpoints",
          title: "Server Endpoints",
          fields: [
            {
              key: "api_url",
              label: "API URL",
              kind: { type: "url", allow_empty: false },
              default: { type: "string", value: "http://127.0.0.1:8888" },
              required: true,
            },
            {
              key: "dashboard_url",
              label: "Control Plane URL",
              kind: { type: "url", allow_empty: true },
              default: { type: "string", value: "http://127.0.0.1:9999" },
              required: false,
            },
            {
              key: "token_file",
              label: "Bearer Token File",
              kind: { type: "file_path", hint: "Select token file" },
              default: { type: "string", value: "" },
              required: false,
            },
          ],
        },
        {
          id: "behavior",
          title: "Polling & Display",
          fields: [
            {
              key: "refresh_interval_sec",
              label: "Background Refresh",
              kind: { type: "int", min: 10, max: 3600, unit: "seconds" },
              default: { type: "int", value: 30 },
              required: true,
            },
            {
              key: "show_queue_count",
              label: "Show Queue Badge",
              kind: { type: "bool" },
              default: { type: "bool", value: true },
              required: false,
            },
            {
              key: "check_for_updates",
              label: "Check for Updates",
              kind: { type: "bool" },
              default: { type: "bool", value: true },
              required: false,
            },
          ],
        },
      ],
    },
  },
];

const MOCK_WORKHOURS: WorkHoursSnapshot = {
  online: true,
  loading: false,
  paused: false,
  transition_busy: false,
  has_stats: true,
  error_text: "",
  today_sec: 15120,
  daily_goal_hours: 8,
  today_progress: 0.525,
  today_percent: 53,
  goal_met: false,
  week_total_sec: 138600,
  week_avg_sec: 23100,
  week_peak_sec: 30600,
  week_max_sec: 30600,
  top_app_max_sec: 6480,
  week_days: [
    { id: 0, label: "Fri", date_label: "Fri 11 Dec", seconds: 25200, is_today: false },
    { id: 1, label: "Sat", date_label: "Sat 12 Dec", seconds: 0, is_today: false },
    { id: 2, label: "Sun", date_label: "Sun 13 Dec", seconds: 5400, is_today: false },
    { id: 3, label: "Mon", date_label: "Mon 14 Dec", seconds: 30600, is_today: false },
    { id: 4, label: "Tue", date_label: "Tue 15 Dec", seconds: 27900, is_today: false },
    { id: 5, label: "Wed", date_label: "Wed 16 Dec", seconds: 29880, is_today: false },
    { id: 6, label: "Thu", date_label: "Thu 17 Dec", seconds: 15120, is_today: true },
  ],
  top_apps: [
    { id: "VS Code", name: "VS Code", raw_app: "Code.exe", seconds: 6480 },
    { id: "Ghostty", name: "Ghostty", raw_app: "ghostty", seconds: 4320 },
    { id: "Chrome", name: "Chrome", raw_app: "chrome.exe", seconds: 2880 },
    { id: "Slack", name: "Slack", raw_app: "Slack", seconds: 900 },
    { id: "Obsidian", name: "Obsidian", raw_app: "Obsidian", seconds: 540 },
  ],
  updated_at_iso: new Date().toISOString(),
  is_local_instance: true,
  can_control_activitywatch: true,
  primary_action_is_resume: false,
  api_url: "http://localhost:5600",
};

const MOCK_HINDSIGHT: HindsightSnapshot = {
  loaded: true,
  loading: false,
  reachable: true,
  status: "idle",
  status_label: "Healthy",
  is_online: true,
  is_alarming: false,
  meta_text: "All caught up",
  error_code: "",
  health: {
    healthy: true,
    database_ok: true,
    pool_in_use: 2,
    pool_max: 10,
    pool_waiting: 0,
  },
  api_version: "0.9.5",
  llm_trace_enabled: true,
  banks: [
    {
      id: "traylet",
      name: "traylet",
      memories: 1420,
      observations: 215,
      documents: 42,
      pending: 0,
      processing: 0,
      failed: 0,
      pending_consolidation: 0,
      failed_consolidation: 0,
      last_write_at_iso: new Date(Date.now() - 180_000).toISOString(),
      stats_ok: true,
      has_failures: false,
    },
  ],
  totals: {
    banks: 1,
    banks_listed: 1,
    memories: 1420,
    observations: 215,
    documents: 42,
    pending: 0,
    processing: 0,
    failed: 0,
    pending_consolidation: 0,
    failed_consolidation: 0,
    stats_complete: true,
    last_write_at_iso: new Date(Date.now() - 180_000).toISOString(),
  },
  metrics: {
    available: true,
    llm_calls: 120,
    llm_failures: 0,
    input_tokens: 45000,
    output_tokens: 12000,
    rss_bytes: 142 * 1024 * 1024,
    started_at_iso: new Date(Date.now() - 14_400_000).toISOString(),
  },
  history: {
    days: [
      { id: "1", short_label: "Fri", full_label: "Fri 11 Dec", facts: 40, observations: 10, memories: 50, tokens: 12000, input_tokens: 9000, output_tokens: 3000, calls: 15, errors: 0 },
      { id: "2", short_label: "Sat", full_label: "Sat 12 Dec", facts: 12, observations: 4, memories: 16, tokens: 4000, input_tokens: 3000, output_tokens: 1000, calls: 5, errors: 0 },
      { id: "3", short_label: "Sun", full_label: "Sun 13 Dec", facts: 24, observations: 6, memories: 30, tokens: 8000, input_tokens: 6000, output_tokens: 2000, calls: 9, errors: 0 },
      { id: "4", short_label: "Mon", full_label: "Mon 14 Dec", facts: 88, observations: 20, memories: 108, tokens: 29000, input_tokens: 22000, output_tokens: 7000, calls: 32, errors: 1 },
      { id: "5", short_label: "Tue", full_label: "Tue 15 Dec", facts: 64, observations: 18, memories: 82, tokens: 19500, input_tokens: 15000, output_tokens: 4500, calls: 21, errors: 0 },
      { id: "6", short_label: "Wed", full_label: "Wed 16 Dec", facts: 72, observations: 14, memories: 86, tokens: 22000, input_tokens: 17000, output_tokens: 5000, calls: 24, errors: 0 },
      { id: "7", short_label: "Thu", full_label: "Thu 17 Dec", facts: 36, observations: 9, memories: 45, tokens: 11000, input_tokens: 8500, output_tokens: 2500, calls: 12, errors: 0 },
    ],
    facts: 336,
    observations: 81,
    memories: 417,
    tokens: 105500,
    input_tokens: 80500,
    output_tokens: 25000,
    calls: 118,
    errors: 1,
    max_memories: 108,
    max_tokens: 29000,
    memory_available: true,
    llm_available: true,
    partial: false,
  },
  running: [],
  latest_release: null,
  update_available: false,
  updated_at_iso: new Date().toISOString(),
  dashboard_url: "http://127.0.0.1:9999",
  show_queue_count: true,
};
