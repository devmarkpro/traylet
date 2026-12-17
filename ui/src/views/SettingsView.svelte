<script lang="ts">
  import { onMount } from "svelte";
  import AliasTable from "../components/AliasTable.svelte";
  import PreferenceGroup from "../components/PreferenceGroup.svelte";
  import PreferenceRow from "../components/PreferenceRow.svelte";
  import Surface from "../components/Surface.svelte";
  import ToggleSwitch from "../components/ToggleSwitch.svelte";
  import {
    closeSettings,
    getAutostartStatus,
    getConfig,
    getSettingsSchema,
    notifyUiReady,
    pickFile,
    reloadConfigFromDisk,
    saveConfig,
    setAutostart,
    testModuleConnection,
  } from "../lib/ipc";
  import type {
    AppConfigPayload,
    ConfigField,
    ConnectionTestResult,
    FieldValue,
    ModuleDescriptor,
    PlatformKind,
  } from "../lib/types";

  interface Props {
    platform: PlatformKind;
    configPath: string;
    initialTab?: string | null;
  }

  let { platform, configPath, initialTab = null }: Props = $props();

  let loading = $state(true);
  let saving = $state(false);
  let activeTab = $state<string>("general");
  let schemaList = $state<ModuleDescriptor[]>([]);
  let draft = $state<AppConfigPayload>({
    version: 1,
    general: { idle_teardown_secs: 45 },
    modules: {},
  });
  let autostartEnabled = $state(false);
  let autostartBusy = $state(false);
  let fieldErrors = $state<Record<string, string>>({});
  let statusBanner = $state<{ ok: boolean; text: string } | null>(null);
  let testResult = $state<Record<string, ConnectionTestResult | undefined>>({});
  let testingModule = $state<string | null>(null);

  $effect(() => {
    if (initialTab && (initialTab === "general" || schemaList.some((m) => m.id === initialTab))) {
      activeTab = initialTab;
    }
  });

  function formatError(err: unknown, fallback: string): string {
    if (err instanceof Error && err.message.trim()) return err.message;
    if (typeof err === "string" && err.trim()) return err;
    return fallback;
  }

  function selectTab(tab: string) {
    activeTab = tab;
    if (typeof window !== "undefined") {
      window.location.hash = tab === "general" ? "#/settings" : `#/settings/${tab}`;
    }
  }

  $effect(() => {
    if (initialTab && (initialTab === "general" || schemaList.some((m) => m.id === initialTab))) {
      activeTab = initialTab;
    }
  });

  onMount(async () => {
    try {
      const [schemas, cfg, auto] = await Promise.all([
        getSettingsSchema(),
        getConfig(),
        getAutostartStatus(),
      ]);
      schemaList = schemas;
      draft = seedDefaults(cfg, schemas);
      autostartEnabled = auto;
      if (initialTab && (initialTab === "general" || schemas.some((m) => m.id === initialTab))) {
        activeTab = initialTab;
      }
    } catch (err) {
      statusBanner = {
        ok: false,
        text: formatError(err, "Failed to load settings"),
      };
    } finally {
      loading = false;
      requestAnimationFrame(() => notifyUiReady("settings"));
    }
  });

  function unwrapDefault(val: FieldValue): unknown {
    return val.value;
  }

  function seedDefaults(cfg: AppConfigPayload, schemas: ModuleDescriptor[]): AppConfigPayload {
    const next = structuredClone(cfg);
    next.general.idle_teardown_secs = Math.max(
      15,
      Math.min(300, Number(next.general?.idle_teardown_secs ?? 45))
    );
    next.modules = next.modules ?? {};
    for (const mod of schemas) {
      const existing = { ...(next.modules[mod.id] ?? {}) };
      if (typeof existing.enabled !== "boolean") {
        existing.enabled = true;
      }
      for (const sec of mod.schema.sections) {
        for (const f of sec.fields) {
          if (existing[f.key] === undefined) {
            existing[f.key] = structuredClone(unwrapDefault(f.default));
          }
        }
      }
      next.modules[mod.id] = existing;
    }
    return next;
  }

  function getModVal(modId: string, key: string, fallback: unknown = ""): unknown {
    return draft.modules[modId]?.[key] ?? fallback;
  }

  function setModVal(modId: string, key: string, value: unknown) {
    const current = draft.modules[modId] ?? {};
    draft.modules = {
      ...draft.modules,
      [modId]: {
        ...current,
        [key]: value,
      },
    };
    const errKey = `${modId}.${key}`;
    if (fieldErrors[errKey]) {
      const copy = { ...fieldErrors };
      delete copy[errKey];
      fieldErrors = copy;
    }
    statusBanner = null;
  }

  function validateAll(): boolean {
    const errs: Record<string, string> = {};
    const idle = Number(draft.general.idle_teardown_secs);
    if (!Number.isFinite(idle) || idle < 15 || idle > 300) {
      errs["general.idle_teardown_secs"] = "Must be between 15 and 300 seconds";
    }

    for (const mod of schemaList) {
      const table = draft.modules[mod.id] ?? {};
      for (const sec of mod.schema.sections) {
        for (const f of sec.fields) {
          const val = table[f.key];
          const errKey = `${mod.id}.${f.key}`;
          if (f.kind.type === "int") {
            const n = Number(val);
            if (!Number.isInteger(n) || n < f.kind.min || n > f.kind.max) {
              errs[errKey] = `Must be an integer from ${f.kind.min} to ${f.kind.max}`;
            }
          } else if (f.kind.type === "url") {
            const s = String(val ?? "").trim();
            if (!s && !f.kind.allow_empty) {
              errs[errKey] = `${f.label} cannot be empty`;
            } else if (s && !/^https?:\/\/[^/\s?#]+/i.test(s)) {
              errs[errKey] = "Must be a valid http:// or https:// URL";
            }
          } else if (f.kind.type === "text" && f.required) {
            if (!String(val ?? "").trim()) {
              errs[errKey] = `${f.label} cannot be empty`;
            }
          }
        }
      }
    }

    fieldErrors = errs;
    return Object.keys(errs).length === 0;
  }

  async function handleSave() {
    if (!validateAll()) {
      statusBanner = { ok: false, text: "Please fix highlighted fields before saving." };
      return;
    }
    saving = true;
    statusBanner = null;
    try {
      await saveConfig(draft);
      statusBanner = { ok: true, text: "Saved and applied." };
    } catch (err) {
      statusBanner = {
        ok: false,
        text: formatError(err, "Failed to save settings"),
      };
    } finally {
      saving = false;
    }
  }

  async function handleReload() {
    try {
      const reloaded = await reloadConfigFromDisk();
      draft = seedDefaults(reloaded, schemaList);
      fieldErrors = {};
      statusBanner = { ok: true, text: "Reloaded configuration from disk." };
    } catch (err) {
      statusBanner = {
        ok: false,
        text: formatError(err, "Failed to reload configuration"),
      };
    }
  }

  async function handleToggleAutostart(next: boolean) {
    autostartBusy = true;
    try {
      autostartEnabled = await setAutostart(next);
    } catch (err) {
      statusBanner = {
        ok: false,
        text: formatError(err, "Could not update Start at Login"),
      };
    } finally {
      autostartBusy = false;
    }
  }

  async function handleTestConnection(modId: string) {
    testingModule = modId;
    try {
      const res = await testModuleConnection(modId, draft.modules[modId] ?? {});
      testResult = { ...testResult, [modId]: res };
    } catch (err) {
      testResult = {
        ...testResult,
        [modId]: {
          ok: false,
          message: formatError(err, "Test failed"),
        },
      };
    } finally {
      testingModule = null;
    }
  }

  async function handleBrowseFile(modId: string, field: ConfigField) {
    const hint = field.kind.type === "file_path" ? field.kind.hint ?? undefined : undefined;
    const picked = await pickFile(hint);
    if (picked) {
      setModVal(modId, field.key, picked);
    }
  }

  let activeModule = $derived(schemaList.find((m) => m.id === activeTab) ?? null);
</script>

<Surface {platform} mode="settings" title="Traylet Settings" onDismiss={closeSettings}>
  <div class="settings-shell">
    <aside class="sidebar">
      <div class="brand">
        <span class="brand-name">Traylet</span>
        <span class="brand-sub">Settings</span>
      </div>

      <nav class="nav-list" aria-label="Settings sections">
        <button
          type="button"
          class="nav-item"
          class:active={activeTab === "general"}
          onclick={() => selectTab("general")}
        >
          <span>General</span>
        </button>

        <div class="nav-section micro-label">Modules</div>

        {#each schemaList as mod (mod.id)}
          {@const enabled = Boolean(draft.modules[mod.id]?.enabled ?? true)}
          <button
            type="button"
            class="nav-item"
            class:active={activeTab === mod.id}
            onclick={() => selectTab(mod.id)}
          >
            <span class="nav-label">{mod.display_name}</span>
            <span class="dot" class:on={enabled} title={enabled ? "Enabled" : "Disabled"}></span>
          </button>
        {/each}
      </nav>
    </aside>

    <main class="content">
      {#if loading}
        <div class="loading-box">Loading settings...</div>
      {:else if activeTab === "general"}
        <div class="pane scroll-thin">
          <div class="pane-head">
            <h2>General</h2>
            <p>Host lifecycle, startup, and local configuration file.</p>
          </div>

          <PreferenceGroup title="Startup & Memory">
            <PreferenceRow
              label="Start at Login"
              description="Launch Traylet automatically when you sign in (managed via OS login item)."
            >
              {#snippet control()}
                <ToggleSwitch
                  checked={autostartEnabled}
                  disabled={autostartBusy}
                  label="Start at Login"
                  onchange={handleToggleAutostart}
                />
              {/snippet}
            </PreferenceRow>

            <PreferenceRow
              label="Idle WebView Teardown"
              description="Destroy closed popover WebViews after idle to stay near 10 MB RAM."
              error={fieldErrors["general.idle_teardown_secs"]}
            >
              {#snippet control()}
                <div class="num-unit">
                  <input
                    class="text-input short tabular"
                    type="number"
                    min="15"
                    max="300"
                    bind:value={draft.general.idle_teardown_secs}
                    aria-label="Idle WebView Teardown seconds"
                  />
                  <span class="unit">sec</span>
                </div>
              {/snippet}
            </PreferenceRow>
          </PreferenceGroup>

          <PreferenceGroup title="Configuration File">
            <PreferenceRow
              label="Local Config Path"
              description="External scripts or dotfiles can edit this TOML file directly."
              stacked
            >
              {#snippet control()}
                <div class="path-row">
                  <code class="path-box">{configPath}</code>
                  <button type="button" class="pill-btn" onclick={handleReload}>
                    Reload
                  </button>
                </div>
              {/snippet}
            </PreferenceRow>
          </PreferenceGroup>
        </div>
      {:else if activeModule}
        {@const mod = activeModule}
        {@const modEnabled = Boolean(getModVal(mod.id, "enabled", true))}
        <div class="pane scroll-thin">
          <div class="pane-head row-head">
            <div>
              <h2>{mod.display_name}</h2>
              <p>{mod.description}</p>
            </div>
            {#if mod.supports_connection_test}
              <button
                type="button"
                class="pill-btn"
                disabled={testingModule === mod.id}
                onclick={() => handleTestConnection(mod.id)}
              >
                {testingModule === mod.id ? "Testing..." : "Test Connection"}
              </button>
            {/if}
          </div>

          {#if testResult[mod.id]}
            {@const res = testResult[mod.id]!}
            <div class="test-banner" class:ok={res.ok} class:err={!res.ok}>
              {res.message}
            </div>
          {/if}

          <PreferenceGroup title="Module Status">
            <PreferenceRow
              label={`Enable ${mod.display_name}`}
              description="Show tray icon and run background polling for this module."
            >
              {#snippet control()}
                <ToggleSwitch
                  checked={modEnabled}
                  label={`Enable ${mod.display_name}`}
                  onchange={(next) => setModVal(mod.id, "enabled", next)}
                />
              {/snippet}
            </PreferenceRow>
          </PreferenceGroup>

          {#each mod.schema.sections as sec (sec.id)}
            <PreferenceGroup title={sec.title} description={sec.description}>
              {#each sec.fields as field (field.key)}
                {@const errMsg = fieldErrors[`${mod.id}.${field.key}`]}
                {@const isStacked = field.kind.type === "key_value_map"}
                <PreferenceRow
                  label={field.label}
                  description={field.description}
                  error={errMsg}
                  stacked={isStacked}
                >
                  {#snippet control()}
                    {#if field.kind.type === "bool"}
                      <ToggleSwitch
                        checked={Boolean(getModVal(mod.id, field.key, unwrapDefault(field.default)))}
                        label={field.label}
                        onchange={(next) => setModVal(mod.id, field.key, next)}
                      />
                    {:else if field.kind.type === "int"}
                      <div class="num-unit">
                        <input
                          class="text-input short tabular"
                          type="number"
                          min={field.kind.min}
                          max={field.kind.max}
                          value={Number(getModVal(mod.id, field.key, unwrapDefault(field.default)))}
                          aria-label={field.label}
                          oninput={(e) =>
                            setModVal(mod.id, field.key, Number((e.currentTarget as HTMLInputElement).value))}
                        />
                        {#if field.kind.unit}
                          <span class="unit">{field.kind.unit}</span>
                        {/if}
                      </div>
                    {:else if field.kind.type === "url" || field.kind.type === "text"}
                      <input
                        class="text-input wide"
                        type={field.kind.type === "url" ? "url" : "text"}
                        value={String(getModVal(mod.id, field.key, unwrapDefault(field.default)) ?? "")}
                        placeholder={field.placeholder ?? ""}
                        aria-label={field.label}
                        oninput={(e) =>
                          setModVal(mod.id, field.key, (e.currentTarget as HTMLInputElement).value)}
                      />
                    {:else if field.kind.type === "file_path"}
                      <div class="file-ctrl">
                        <input
                          class="text-input med"
                          type="text"
                          value={String(getModVal(mod.id, field.key, unwrapDefault(field.default)) ?? "")}
                          placeholder={field.placeholder ?? ""}
                          aria-label={field.label}
                          oninput={(e) =>
                            setModVal(mod.id, field.key, (e.currentTarget as HTMLInputElement).value)}
                        />
                        <button
                          type="button"
                          class="pill-btn"
                          onclick={() => handleBrowseFile(mod.id, field)}
                        >
                          Browse
                        </button>
                      </div>
                    {:else if field.kind.type === "enum"}
                      <select
                        class="text-input"
                        value={String(getModVal(mod.id, field.key, unwrapDefault(field.default)) ?? "")}
                        aria-label={field.label}
                        onchange={(e) =>
                          setModVal(mod.id, field.key, (e.currentTarget as HTMLSelectElement).value)}
                      >
                        {#each field.kind.options as opt (opt.value)}
                          <option value={opt.value}>{opt.label}</option>
                        {/each}
                      </select>
                    {:else if field.kind.type === "key_value_map"}
                      <AliasTable
                        value={(getModVal(mod.id, field.key, {}) as Record<string, string>) ?? {}}
                        keyLabel={field.kind.key_label}
                        valueLabel={field.kind.value_label}
                        examplePairs={field.kind.example_pairs}
                        onchange={(next) => setModVal(mod.id, field.key, next)}
                      />
                    {/if}
                  {/snippet}
                </PreferenceRow>
              {/each}
            </PreferenceGroup>
          {/each}
        </div>
      {/if}

      <footer class="settings-footer">
        <div class="status-text" class:ok={statusBanner?.ok} class:err={statusBanner && !statusBanner.ok}>
          {statusBanner?.text ?? ""}
        </div>
        <div class="footer-actions">
          <button type="button" class="pill-btn primary" disabled={saving || loading} onclick={handleSave}>
            {saving ? "Saving..." : "Save Changes"}
          </button>
        </div>
      </footer>
    </main>
  </div>
</Surface>

<style>
  .settings-shell {
    display: grid;
    grid-template-columns: 188px 1fr;
    height: 100%;
    min-height: 0;
  }

  .sidebar {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 14px 10px;
    background: var(--surface-sidebar);
    border-right: var(--border-width) solid var(--border-subtle);
  }

  .brand {
    display: flex;
    align-items: baseline;
    gap: 6px;
    padding: 0 8px;
  }

  .brand-name {
    font-size: 14px;
    font-weight: 700;
  }

  .brand-sub {
    font-size: 11px;
    color: var(--text-secondary);
  }

  .nav-list {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .nav-section {
    padding: 10px 8px 4px;
  }

  .nav-item {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    width: 100%;
    padding: 7px 10px;
    border: none;
    border-radius: var(--radius-control);
    background: transparent;
    font-size: 12.5px;
    font-weight: 500;
    text-align: left;
    cursor: pointer;
    color: var(--text-primary);
  }

  .nav-item:hover {
    background: var(--surface-control);
  }

  .nav-item.active {
    background: var(--surface-control-hover);
    font-weight: 600;
  }

  :global([data-platform="windows"]) .nav-item.active::before {
    content: "";
    position: absolute;
    left: 2px;
    top: 7px;
    bottom: 7px;
    width: 3px;
    border-radius: 999px;
    background: var(--accent);
  }

  :global([data-platform="macos"]) .nav-item.active {
    background: var(--accent-soft);
    color: var(--accent);
  }

  .nav-label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .dot {
    width: 7px;
    height: 7px;
    border-radius: 999px;
    background: var(--bar-muted);
    flex-shrink: 0;
  }

  .dot.on {
    background: var(--success);
  }

  .content {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }

  .loading-box {
    flex: 1;
    display: grid;
    place-items: center;
    color: var(--text-secondary);
  }

  .pane {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 18px 20px;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .pane-head h2 {
    margin: 0;
    font-size: 17px;
    font-weight: 600;
  }

  .pane-head p {
    margin: 3px 0 0;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .row-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
  }

  .text-input {
    padding: 5px 8px;
    font-size: 12px;
    border-radius: var(--radius-control);
    border: var(--border-width) solid var(--border-subtle);
    background: var(--surface-input);
  }

  .text-input.short {
    width: 72px;
    text-align: right;
  }

  .text-input.med {
    width: 175px;
  }

  .text-input.wide {
    width: 225px;
  }

  .num-unit,
  .file-ctrl {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .unit {
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .path-row {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
  }

  .path-box {
    flex: 1;
    min-width: 0;
    padding: 6px 8px;
    font-size: 11.5px;
    border-radius: var(--radius-control);
    background: var(--surface-control);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .test-banner {
    padding: 8px 10px;
    border-radius: var(--radius-control);
    font-size: 12px;
    font-weight: 500;
  }

  .test-banner.ok {
    background: var(--success-soft);
    color: var(--success);
  }

  .test-banner.err {
    background: var(--danger-soft);
    color: var(--danger);
  }

  .settings-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 10px 20px;
    border-top: var(--border-width) solid var(--border-subtle);
  }

  .status-text {
    font-size: 12px;
    min-height: 16px;
  }

  .status-text.ok {
    color: var(--success);
  }

  .status-text.err {
    color: var(--danger);
  }

  .footer-actions {
    display: flex;
    align-items: center;
    gap: 8px;
  }
</style>
