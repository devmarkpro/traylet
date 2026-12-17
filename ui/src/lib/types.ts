export type PlatformKind = "macos" | "windows" | "linux";
export type ThemeKind = "light" | "dark";

export interface PlatformInfo {
  platform: PlatformKind;
  theme: ThemeKind;
  accentHex?: string | null;
  configPath: string;
}

export interface EnumOption {
  value: string;
  label: string;
}

export type FieldKind =
  | { type: "bool" }
  | { type: "int"; min: number; max: number; unit?: string | null }
  | { type: "text" }
  | { type: "url"; allow_empty: boolean }
  | { type: "file_path"; hint?: string | null }
  | {
      type: "key_value_map";
      key_label: string;
      value_label: string;
      example_pairs: [string, string][];
    }
  | { type: "enum"; options: EnumOption[] };

export type FieldValue =
  | { type: "bool"; value: boolean }
  | { type: "int"; value: number }
  | { type: "string"; value: string }
  | { type: "map"; value: Record<string, string> };

export interface ConfigField {
  key: string;
  label: string;
  description?: string | null;
  kind: FieldKind;
  default: FieldValue;
  required: boolean;
  placeholder?: string | null;
}

export interface ConfigSection {
  id: string;
  title: string;
  description?: string | null;
  fields: ConfigField[];
}

export interface ConfigSchema {
  sections: ConfigSection[];
}

export interface ModuleDescriptor {
  id: string;
  display_name: string;
  description: string;
  supports_connection_test: boolean;
  schema: ConfigSchema;
}

export interface AppConfigPayload {
  version: number;
  general: {
    idle_teardown_secs: number;
  };
  modules: Record<string, Record<string, unknown>>;
}

export interface ValidationError {
  key: string;
  message: string;
}

export interface ConnectionTestResult {
  ok: boolean;
  message: string;
}

export interface ModuleActionResult {
  ok: boolean;
  message?: string | null;
}

export interface DayStat {
  id: number;
  label: string;
  date_label: string;
  seconds: number;
  is_today: boolean;
}

export interface AppStat {
  id: string;
  name: string;
  raw_app: string;
  seconds: number;
}

export interface WorkHoursSnapshot {
  online: boolean;
  loading: boolean;
  paused: boolean;
  transition_busy: boolean;
  has_stats: boolean;
  error_text: string;
  today_sec: number;
  daily_goal_hours: number;
  today_progress: number;
  today_percent: number;
  goal_met: boolean;
  week_total_sec: number;
  week_avg_sec: number;
  week_peak_sec: number;
  week_max_sec: number;
  top_app_max_sec: number;
  week_days: DayStat[];
  top_apps: AppStat[];
  updated_at_iso?: string | null;
  is_local_instance: boolean;
  can_control_activitywatch: boolean;
  primary_action_is_resume: boolean;
  api_url: string;
}

export type ServerStatus =
  | "loading"
  | "offline"
  | "unauthorized"
  | "degraded"
  | "failed"
  | "busy"
  | "idle";

export interface HealthState {
  healthy: boolean;
  database_ok: boolean;
  pool_in_use: number;
  pool_max: number;
  pool_waiting: number;
}

export interface BankRowModel {
  id: string;
  name: string;
  memories: number;
  observations: number;
  documents: number;
  pending: number;
  processing: number;
  failed: number;
  pending_consolidation: number;
  failed_consolidation: number;
  last_write_at_iso?: string | null;
  stats_ok: boolean;
  has_failures: boolean;
}

export interface TotalsModel {
  banks: number;
  banks_listed: number;
  memories: number;
  observations: number;
  documents: number;
  pending: number;
  processing: number;
  failed: number;
  pending_consolidation: number;
  failed_consolidation: number;
  stats_complete: boolean;
  last_write_at_iso?: string | null;
}

export interface MetricsModel {
  available: boolean;
  llm_calls: number;
  llm_failures: number;
  input_tokens: number;
  output_tokens: number;
  rss_bytes: number;
  started_at_iso?: string | null;
}

export interface HistoryDay {
  id: string;
  short_label: string;
  full_label: string;
  facts: number;
  observations: number;
  memories: number;
  tokens: number;
  input_tokens: number;
  output_tokens: number;
  calls: number;
  errors: number;
}

export interface HistoryModel {
  days: HistoryDay[];
  facts: number;
  observations: number;
  memories: number;
  tokens: number;
  input_tokens: number;
  output_tokens: number;
  calls: number;
  errors: number;
  max_memories: number;
  max_tokens: number;
  memory_available: boolean;
  llm_available: boolean;
  partial: boolean;
}

export interface RunningOperation {
  id: string;
  bank: string;
  label: string;
  stage: string;
  processed: number;
  total: number;
  started_at_iso?: string | null;
}

export interface ReleaseInfo {
  version: string;
  url: string;
}

export interface HindsightSnapshot {
  loaded: boolean;
  loading: boolean;
  reachable: boolean;
  status: ServerStatus;
  status_label: string;
  is_online: boolean;
  is_alarming: boolean;
  meta_text: string;
  error_code: string;
  health: HealthState;
  api_version: string;
  llm_trace_enabled: boolean;
  banks: BankRowModel[];
  totals: TotalsModel;
  metrics: MetricsModel;
  history: HistoryModel;
  running: RunningOperation[];
  latest_release?: ReleaseInfo | null;
  update_available: boolean;
  updated_at_iso?: string | null;
  dashboard_url: string;
  show_queue_count: boolean;
}
