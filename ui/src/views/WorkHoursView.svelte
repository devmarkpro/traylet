<script lang="ts">
  import { onMount } from "svelte";
  import BarChart, { type ChartBarItem } from "../components/BarChart.svelte";
  import Card from "../components/Card.svelte";
  import Surface from "../components/Surface.svelte";
  import { formatDurationFull } from "../lib/format";
  import {
    closePopover,
    getModuleSnapshot,
    invokeModuleAction,
    listenEvent,
    notifyUiReady,
    openExternalUrl,
    openSettings,
  } from "../lib/ipc";
  import type { PlatformKind, WorkHoursSnapshot } from "../lib/types";

  interface Props {
    platform: PlatformKind;
  }

  let { platform }: Props = $props();

  let snap = $state<WorkHoursSnapshot | null>(null);
  let hoveredDay = $state<number | null>(null);

  onMount(() => {
    let active = true;
    let unlisten: (() => void) | undefined;

    (async () => {
      try {
        const initial = await getModuleSnapshot<WorkHoursSnapshot>("workhours");
        if (active) snap = initial;
      } catch {
        // Wait for module-state-updated broadcast if initial snapshot fetch fails.
      } finally {
        requestAnimationFrame(() => notifyUiReady("popover"));
      }

      const un = await listenEvent<{ module_id: string; payload: WorkHoursSnapshot }>(
        "module-state-updated",
        (ev) => {
          if (ev.module_id === "workhours" && active) {
            snap = ev.payload;
          }
        }
      );
      if (!active) {
        un();
      } else {
        unlisten = un;
      }
    })();

    return () => {
      active = false;
      unlisten?.();
    };
  });

  let chartItems = $derived<ChartBarItem[]>(
    (snap?.week_days ?? []).map((d) => ({
      id: d.id,
      label: d.label,
      primary: d.seconds > 60 ? d.seconds : 0,
      highlight: d.is_today,
      hitGoal: snap ? d.seconds >= snap.daily_goal_hours * 3600 : false,
    }))
  );

  let hoveredStat = $derived(
    hoveredDay != null && snap?.week_days[hoveredDay] ? snap.week_days[hoveredDay] : null
  );

  async function handleRefresh() {
    await invokeModuleAction("workhours", "refresh");
    snap = await getModuleSnapshot<WorkHoursSnapshot>("workhours");
  }

  async function handleTogglePause() {
    await invokeModuleAction("workhours", "toggle_pause");
    snap = await getModuleSnapshot<WorkHoursSnapshot>("workhours");
  }

  async function handleOpenDashboard() {
    if (!snap?.api_url) return;
    await openExternalUrl(snap.api_url);
    await closePopover();
  }
</script>

<Surface {platform} title="Work Hours" mode="popover" onDismiss={closePopover}>
  <div class="view-root">
    <div class="scroll-area scroll-thin">
      {#if !snap}
        <div class="hero">
          <div class="micro-label">TODAY</div>
          <div class="hero-val muted">Loading...</div>
        </div>
      {:else}
        <div class="hero">
          <div>
            <div class="hero-kicker">
              <span class="micro-label">TODAY</span>
              {#if snap.paused}
                <span class="paused-pill">PAUSED</span>
              {/if}
            </div>
            <div class="hero-val tabular" class:muted={snap.paused}>
              {snap.has_stats
                ? formatDurationFull(snap.today_sec)
                : snap.paused
                  ? "Paused"
                  : snap.loading
                    ? "Loading..."
                    : "Offline"}
            </div>
          </div>

          {#if snap.has_stats}
            <div class="goal-pill tabular" class:met={snap.goal_met}>
              {snap.today_percent}% of {snap.daily_goal_hours}h
            </div>
          {/if}
        </div>

        {#if snap.has_stats}
          {#if snap.error_text}
            <div class="warn-msg">{snap.error_text}</div>
          {/if}

          <div class="progress-wrap">
            <div class="progress-track">
              <div
                class="progress-fill"
                style:width={`${Math.max(2, Math.round(snap.today_progress * 100))}%`}
              ></div>
            </div>
            <div class="summary-strip tabular">
              <span>7d avg {formatDurationFull(snap.week_avg_sec)}</span>
              <span>·</span>
              <span>Week {formatDurationFull(snap.week_total_sec)}</span>
              <span>·</span>
              <span>Peak {formatDurationFull(snap.week_peak_sec)}</span>
            </div>
          </div>

          {#if snap.week_days.length > 0}
            <Card>
              <div class="chart-head">
                <span class="micro-label">LAST 7 DAYS</span>
                {#if hoveredStat}
                  <span class="readout tabular">
                    {hoveredStat.date_label} · {formatDurationFull(hoveredStat.seconds)}
                  </span>
                {:else}
                  <span class="goal-sub">Goal {snap.daily_goal_hours}h/day</span>
                {/if}
              </div>
              <BarChart
                items={chartItems}
                maxValue={snap.week_max_sec}
                goalLineValue={snap.daily_goal_hours * 3600}
                hoveredIndex={hoveredDay}
                onHover={(idx) => (hoveredDay = idx)}
              />
            </Card>
          {/if}

          {#if snap.top_apps.length > 0}
            <div class="apps-section">
              <div class="micro-label">TOP APPS TODAY</div>
              <div class="apps-list">
                {#each snap.top_apps as app (app.id)}
                  <div class="app-row">
                    <div class="app-top">
                      <span class="app-name">{app.name}</span>
                      <span class="app-dur tabular">{formatDurationFull(app.seconds)}</span>
                    </div>
                    <div class="app-bar-track">
                      <div
                        class="app-bar-fill"
                        style:width={`${Math.max(3, Math.round((app.seconds / snap.top_app_max_sec) * 100))}%`}
                      ></div>
                    </div>
                  </div>
                {/each}
              </div>
            </div>
          {/if}
        {:else if snap.paused}
          <p class="empty-msg">
            {snap.error_text || "ActivityWatch is stopped. Click Resume to start tracking again."}
          </p>
        {:else if !snap.loading}
          <p class="empty-msg">
            {snap.error_text || "ActivityWatch is not responding."}
          </p>
        {/if}
      {/if}
    </div>

    <footer class="footer">
      <button
        type="button"
        class="pill-btn stretch"
        disabled={!snap || snap.paused}
        onclick={handleOpenDashboard}
      >
        ActivityWatch
      </button>

      {#if snap?.can_control_activitywatch}
        <button
          type="button"
          class="pill-btn"
          class:warn={snap.primary_action_is_resume}
          disabled={snap.transition_busy}
          onclick={handleTogglePause}
          title={snap.primary_action_is_resume
            ? "Start ActivityWatch and resume tracking"
            : "Stop ActivityWatch to pause all tracking"}
        >
          {snap.transition_busy ? "..." : snap.primary_action_is_resume ? "Resume" : "Pause"}
        </button>
      {/if}

      <button
        type="button"
        class="pill-btn icon-only"
        disabled={snap?.transition_busy}
        aria-label="Refresh"
        title="Refresh"
        onclick={handleRefresh}
      >
        <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">
          <path d="M13.5 8a5.5 5.5 0 1 1-1.3-3.56" />
          <path d="M13.5 2.5v2.7h-2.7" />
        </svg>
      </button>

      <button
        type="button"
        class="pill-btn icon-only"
        aria-label="Settings"
        title="Settings"
        onclick={() => openSettings("workhours")}
      >
        <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
          <circle cx="8" cy="8" r="2.2" />
          <path d="M8 1.8v1.4M8 12.8v1.4M2.7 4.9l1.2.7M12.1 10.4l1.2.7M13.3 4.9l-1.2.7M3.9 10.4l-1.2.7" />
        </svg>
      </button>
    </footer>
  </div>
</Surface>

<style>
  .view-root {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .scroll-area {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 14px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .hero {
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: 10px;
  }

  .hero-kicker {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .paused-pill {
    font-size: 9px;
    font-weight: 700;
    letter-spacing: 0.05em;
    color: var(--warning);
    background: var(--warning-soft);
    padding: 1.5px 5px;
    border-radius: 4px;
  }

  .hero-val {
    font-size: var(--text-hero);
    font-weight: 700;
    line-height: 1.15;
    margin-top: 2px;
  }

  .hero-val.muted {
    color: var(--text-secondary);
  }

  .goal-pill {
    font-size: 11px;
    font-weight: 600;
    padding: 4px 8px;
    border-radius: var(--radius-control);
    color: var(--text-secondary);
    background: var(--surface-control);
    margin-bottom: 3px;
    white-space: nowrap;
  }

  .goal-pill.met {
    color: var(--accent);
    background: var(--accent-soft);
  }

  .warn-msg {
    font-size: 11.5px;
    color: var(--warning);
  }

  .empty-msg {
    margin: 0;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .progress-wrap {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .progress-track {
    height: 6px;
    border-radius: 999px;
    background: var(--bar-empty);
    overflow: hidden;
  }

  .progress-fill {
    height: 100%;
    border-radius: 999px;
    background: var(--accent);
    transition: width 180ms ease-out;
  }

  .summary-strip {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 11px;
    color: var(--text-secondary);
    flex-wrap: wrap;
  }

  .chart-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 8px;
  }

  .readout {
    font-size: 11px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .goal-sub {
    font-size: 11px;
    color: var(--text-secondary);
  }

  .apps-section {
    display: flex;
    flex-direction: column;
    gap: 7px;
  }

  .apps-list {
    display: flex;
    flex-direction: column;
    gap: 7px;
  }

  .app-row {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .app-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .app-name {
    font-size: 12px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .app-dur {
    font-size: 11px;
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .app-bar-track {
    height: 3px;
    border-radius: 999px;
    background: var(--bar-empty);
    overflow: hidden;
  }

  .app-bar-fill {
    height: 100%;
    border-radius: 999px;
    background: color-mix(in srgb, var(--accent) 75%, transparent);
  }

  .footer {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 10px 14px;
    border-top: var(--border-width) solid var(--border-subtle);
  }

  .stretch {
    flex: 1;
  }

  .icon-only {
    padding: 6px 8px;
  }
</style>
