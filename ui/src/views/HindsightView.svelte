<script lang="ts">
  import { onMount } from "svelte";
  import BarChart, { type ChartBarItem } from "../components/BarChart.svelte";
  import Card from "../components/Card.svelte";
  import StatTile from "../components/StatTile.svelte";
  import Surface from "../components/Surface.svelte";
  import {
    encodePathSegment,
    formatAgo,
    formatBytes,
    formatCompact,
    formatElapsed,
  } from "../lib/format";
  import {
    closePopover,
    getModuleSnapshot,
    invokeModuleAction,
    listenEvent,
    notifyUiReady,
    openExternalUrl,
    openSettings,
  } from "../lib/ipc";
  import type { BankRowModel, HindsightSnapshot, PlatformKind } from "../lib/types";

  interface Props {
    platform: PlatformKind;
  }

  let { platform }: Props = $props();

  let snap = $state<HindsightSnapshot | null>(null);
  let hoveredMemDay = $state<number | null>(null);
  let hoveredTokDay = $state<number | null>(null);
  let nowMs = $state(Date.now());

  onMount(() => {
    let active = true;
    let unlisten: (() => void) | undefined;
    const ticker = setInterval(() => {
      nowMs = Date.now();
    }, 15_000);

    (async () => {
      try {
        const initial = await getModuleSnapshot<HindsightSnapshot>("hindsight");
        if (active) snap = initial;
      } catch {
        // Wait for module-state-updated broadcast if initial snapshot fetch fails.
      } finally {
        requestAnimationFrame(() => notifyUiReady("popover"));
      }

      const un = await listenEvent<{ module_id: string; payload: HindsightSnapshot }>(
        "module-state-updated",
        (ev) => {
          if (ev.module_id === "hindsight" && active) {
            snap = ev.payload;
            nowMs = Date.now();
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
      clearInterval(ticker);
      unlisten?.();
    };
  });

  let memChartItems = $derived<ChartBarItem[]>(
    (snap?.history.days ?? []).map((d) => ({
      id: d.id,
      label: d.short_label,
      primary: d.facts,
      secondary: d.observations,
    }))
  );

  let tokChartItems = $derived<ChartBarItem[]>(
    (snap?.history.days ?? []).map((d) => ({
      id: d.id,
      label: d.short_label,
      primary: d.tokens,
      errorCount: d.errors,
    }))
  );

  let hoveredMem = $derived(
    hoveredMemDay != null && snap?.history.days[hoveredMemDay]
      ? snap.history.days[hoveredMemDay]
      : null
  );

  let hoveredTok = $derived(
    hoveredTokDay != null && snap?.history.days[hoveredTokDay]
      ? snap.history.days[hoveredTokDay]
      : null
  );

  let totalsFootnote = $derived.by(() => {
    if (!snap) return "";
    const notes: string[] = [];
    if (snap.totals.banks_listed > snap.totals.banks) {
      notes.push(
        `Showing ${snap.totals.banks} of ${snap.totals.banks_listed} banks; totals cover shown banks only`
      );
    }
    if (!snap.totals.stats_complete) {
      notes.push("Some bank stats unavailable; totals are partial");
    }
    return notes.join(" · ");
  });

  function bankSubtitle(b: BankRowModel): string {
    if (!b.stats_ok) return "Stats unavailable";
    const parts: string[] = [];
    if (b.pending > 0) parts.push(`${b.pending} queued`);
    if (b.failed > 0) parts.push(`${b.failed} failed`);
    if (b.failed_consolidation > 0) parts.push(`${b.failed_consolidation} consolidation failed`);
    if (b.last_write_at_iso) {
      parts.push(`Last write ${formatAgo(b.last_write_at_iso, nowMs)}`);
    } else {
      parts.push("No writes yet");
    }
    return parts.join(" · ");
  }

  async function handleRefresh() {
    await invokeModuleAction("hindsight", "refresh");
    snap = await getModuleSnapshot<HindsightSnapshot>("hindsight");
  }

  async function openUrlAndDismiss(url: string) {
    if (!url) return;
    await openExternalUrl(url);
    await closePopover();
  }
</script>

<Surface {platform} title="Hindsight Monitor" mode="popover" onDismiss={closePopover}>
  <div class="view-root">
    <div class="scroll-area scroll-thin">
      {#if !snap}
        <div class="hero-row">
          <div class="hero-badge"><span class="brain-dot"></span></div>
          <div>
            <div class="hero-title">Hindsight · Checking...</div>
            <div class="hero-meta">Connecting to Hindsight API...</div>
          </div>
        </div>
      {:else}
        <div class="hero-row">
          <div
            class="hero-badge"
            class:alarming={snap.is_alarming}
            class:online={snap.is_online && !snap.is_alarming}
          >
            <svg viewBox="0 0 20 20" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round">
              <path d="M8.5 4.2a3.3 3.3 0 0 0-3.2 3.3 2.7 2.7 0 0 0-.8 5 3 3 0 0 0 4 2.8V4.2Z" />
              <path d="M11.5 4.2a3.3 3.3 0 0 1 3.2 3.3 2.7 2.7 0 0 1 .8 5 3 3 0 0 1-4 2.8V4.2Z" />
            </svg>
          </div>
          <div class="hero-text">
            <div class="hero-top">
              <span class="hero-title">Hindsight · {snap.status_label}</span>
              {#if snap.api_version}
                <span class="ver-pill tabular">v{snap.api_version}</span>
              {/if}
            </div>
            <div class="hero-meta" class:alarm={snap.is_alarming}>
              {snap.meta_text}
            </div>
          </div>
        </div>

        {#if snap.update_available && snap.latest_release}
          <button
            type="button"
            class="update-banner"
            onclick={() => openUrlAndDismiss(snap!.latest_release!.url)}
          >
            <span>What's new in Hindsight v{snap.latest_release.version}</span>
            <span class="arrow">-></span>
          </button>
        {/if}

        {#if snap.is_online}
          <div class="divider"></div>

          <div>
            <div class="totals-grid">
              <StatTile
                label="Queue"
                value={formatCompact(snap.totals.pending)}
                highlight={snap.totals.pending > 0}
              />
              <StatTile
                label="Failed"
                value={formatCompact(snap.totals.failed)}
                warn={snap.totals.failed > 0}
              />
              <StatTile
                label="Consolidation"
                value={formatCompact(snap.totals.pending_consolidation)}
                note={snap.totals.failed_consolidation > 0
                  ? `${formatCompact(snap.totals.failed_consolidation)} failed`
                  : null}
              />
              <StatTile label="Memories" value={formatCompact(snap.totals.memories)} />
              <StatTile label="Observations" value={formatCompact(snap.totals.observations)} />
              <StatTile label="Documents" value={formatCompact(snap.totals.documents)} />
            </div>
            {#if totalsFootnote}
              <div class="partial-note">{totalsFootnote}</div>
            {/if}
          </div>

          {#if snap.history.memory_available}
            <div class="divider"></div>
            <div class="section-block">
              <div class="section-head">
                <span class="micro-label">LAST 7 DAYS</span>
                {#if snap.history.partial}
                  <span class="partial-tag">Partial</span>
                {/if}
              </div>

              <Card>
                <div class="chart-head">
                  <span class="chart-title">Memories</span>
                  {#if hoveredMem}
                    <span class="chart-sub strong tabular">
                      {hoveredMem.full_label} · {formatCompact(hoveredMem.facts)} facts, {formatCompact(hoveredMem.observations)} obs
                    </span>
                  {:else}
                    <span class="chart-sub tabular">{formatCompact(snap.history.memories)} added</span>
                  {/if}
                </div>
                <BarChart
                  items={memChartItems}
                  maxValue={snap.history.max_memories}
                  trackHeight={44}
                  stacked
                  hoveredIndex={hoveredMemDay}
                  onHover={(i) => (hoveredMemDay = i)}
                />
                <div class="legend">
                  <span class="leg-item tabular">
                    <span class="dot primary"></span>
                    Facts {formatCompact(snap.history.facts)}
                  </span>
                  <span class="leg-item tabular">
                    <span class="dot secondary"></span>
                    Observations {formatCompact(snap.history.observations)}
                  </span>
                </div>
              </Card>

              {#if snap.history.llm_available}
                <Card>
                  <div class="chart-head">
                    <span class="chart-title">LLM tokens</span>
                    {#if hoveredTok}
                      <span class="chart-sub strong tabular">
                        {hoveredTok.full_label} · {formatCompact(hoveredTok.input_tokens)} in / {formatCompact(hoveredTok.output_tokens)} out ({hoveredTok.calls}){hoveredTok.errors > 0 ? ` · ${hoveredTok.errors} err` : ""}
                      </span>
                    {:else}
                      <span class="chart-sub tabular" class:danger={snap.history.errors > 0}>
                        {formatCompact(snap.history.tokens)} · {formatCompact(snap.history.calls)} calls{snap.history.errors > 0 ? ` · ${formatCompact(snap.history.errors)} failed` : ""}
                      </span>
                    {/if}
                  </div>
                  <BarChart
                    items={tokChartItems}
                    maxValue={snap.history.max_tokens}
                    trackHeight={40}
                    hoveredIndex={hoveredTokDay}
                    onHover={(i) => (hoveredTokDay = i)}
                  />
                </Card>
              {/if}
            </div>
          {/if}

          {#if snap.running.length > 0}
            <div class="divider"></div>
            <div class="section-block">
              <div class="micro-label">RUNNING NOW</div>
              {#each snap.running as op (op.id)}
                <div class="op-row">
                  <div class="op-top">
                    <span class="op-title">{op.label} · {op.bank}</span>
                    {#if op.total > 0}
                      <span class="op-sub tabular">{op.processed}/{op.total}</span>
                    {:else if op.stage}
                      <span class="op-sub">{op.stage}</span>
                    {/if}
                  </div>
                  {#if op.total > 0}
                    <div class="op-track">
                      <div
                        class="op-fill"
                        style:width={`${Math.max(4, Math.round((op.processed / op.total) * 100))}%`}
                      ></div>
                    </div>
                  {/if}
                </div>
              {/each}
            </div>
          {/if}

          <div class="divider"></div>
          <div class="section-block">
            <div class="micro-label">BANKS</div>
            {#if snap.banks.length === 0}
              <div class="empty-banks">No memory banks yet</div>
            {:else}
              <div class="banks-list">
                {#each snap.banks as bank (bank.id)}
                  {@const canOpen = Boolean(snap.dashboard_url)}
                  {#if canOpen}
                    <button
                      type="button"
                      class="bank-row clickable"
                      onclick={() =>
                        openUrlAndDismiss(
                          `${snap!.dashboard_url}/banks/${encodePathSegment(bank.id)}`
                        )}
                    >
                      <div class="bank-top">
                        <span class="bank-name">{bank.name}</span>
                        <span class="bank-mem tabular">{formatCompact(bank.memories)} mem</span>
                      </div>
                      <div class="bank-sub" class:danger={bank.has_failures}>
                        {bankSubtitle(bank)}
                      </div>
                    </button>
                  {:else}
                    <div class="bank-row">
                      <div class="bank-top">
                        <span class="bank-name">{bank.name}</span>
                        <span class="bank-mem tabular">{formatCompact(bank.memories)} mem</span>
                      </div>
                      <div class="bank-sub" class:danger={bank.has_failures}>
                        {bankSubtitle(bank)}
                      </div>
                    </div>
                  {/if}
                {/each}
              </div>
            {/if}
          </div>

          <div class="divider"></div>
          <div class="section-block">
            <div class="micro-label">SERVER</div>
            {#if snap.api_version}
              <div class="info-row">
                <span class="info-lbl">Version</span>
                <span class="info-val tabular">
                  {snap.api_version}
                  {#if snap.update_available && snap.latest_release}
                    (v{snap.latest_release.version} available)
                  {:else if snap.latest_release}
                    (up to date)
                  {/if}
                </span>
              </div>
            {/if}
            {#if snap.metrics.started_at_iso}
              <div class="info-row">
                <span class="info-lbl">Uptime</span>
                <span class="info-val tabular">{formatElapsed(snap.metrics.started_at_iso, nowMs)}</span>
              </div>
            {/if}
            <div class="info-row">
              <span class="info-lbl">Database pool</span>
              <span class="info-val tabular" class:danger={snap.health.pool_waiting > 0}>
                {snap.health.pool_in_use} / {snap.health.pool_max}{snap.health.pool_waiting > 0 ? ` (${snap.health.pool_waiting} waiting)` : ""}
              </span>
            </div>
            {#if snap.metrics.available}
              <div class="info-row">
                <span class="info-lbl">Memory</span>
                <span class="info-val tabular">{formatBytes(snap.metrics.rss_bytes)}</span>
              </div>
              {#if !snap.history.llm_available}
                <div class="info-row">
                  <span class="info-lbl">LLM calls</span>
                  <span class="info-val tabular" class:danger={snap.metrics.llm_failures > 0}>
                    {formatCompact(snap.metrics.llm_calls)}{snap.metrics.llm_failures > 0 ? ` (${formatCompact(snap.metrics.llm_failures)} failed)` : ""}
                  </span>
                </div>
                <div class="info-row">
                  <span class="info-lbl">Tokens (in / out)</span>
                  <span class="info-val tabular">
                    {formatCompact(snap.metrics.input_tokens)} / {formatCompact(snap.metrics.output_tokens)}
                  </span>
                </div>
              {/if}
            {/if}
          </div>
        {/if}
      {/if}
    </div>

    <footer class="footer-col">
      <div class="footer-btns">
        {#if snap?.dashboard_url}
          <button
            type="button"
            class="pill-btn stretch"
            onclick={() => openUrlAndDismiss(snap!.dashboard_url)}
          >
            Open Dashboard
          </button>
        {/if}
        <button
          type="button"
          class="pill-btn icon-only"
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
          onclick={() => openSettings("hindsight")}
        >
          <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
            <circle cx="8" cy="8" r="2.2" />
            <path d="M8 1.8v1.4M8 12.8v1.4M2.7 4.9l1.2.7M12.1 10.4l1.2.7M13.3 4.9l-1.2.7M3.9 10.4l-1.2.7" />
          </svg>
        </button>
      </div>
      {#if snap?.updated_at_iso}
        <div class="updated-at">
          {snap.loading && !snap.loaded ? "Refreshing..." : `Updated ${formatAgo(snap.updated_at_iso, nowMs)}`}
        </div>
      {/if}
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
    gap: 11px;
  }

  .hero-row {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .hero-badge {
    width: 34px;
    height: 34px;
    border-radius: var(--radius-card);
    display: grid;
    place-items: center;
    background: var(--surface-control);
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .hero-badge.online {
    background: var(--accent-soft);
    color: var(--accent);
  }

  .hero-badge.alarming {
    background: var(--danger-soft);
    color: var(--danger);
  }

  .brain-dot {
    width: 8px;
    height: 8px;
    border-radius: 999px;
    background: currentColor;
  }

  .hero-text {
    flex: 1;
    min-width: 0;
  }

  .hero-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
  }

  .hero-title {
    font-size: 14px;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .ver-pill {
    font-size: 10.5px;
    font-weight: 500;
    padding: 2px 6px;
    border-radius: var(--radius-control);
    background: var(--surface-control);
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .hero-meta {
    font-size: 11.5px;
    color: var(--text-secondary);
    margin-top: 2px;
  }

  .hero-meta.alarm {
    color: var(--danger);
  }

  .update-banner {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 7px 10px;
    border-radius: var(--radius-card);
    border: var(--border-width) solid color-mix(in srgb, var(--accent) 30%, transparent);
    background: var(--accent-soft);
    color: var(--text-primary);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
  }

  .divider {
    height: var(--border-width);
    background: var(--border-subtle);
  }

  .totals-grid {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 8px;
  }

  .partial-note {
    margin-top: 6px;
    font-size: 10.5px;
    color: var(--warning);
  }

  .section-block {
    display: flex;
    flex-direction: column;
    gap: 7px;
  }

  .section-head {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .partial-tag {
    font-size: 10px;
    font-weight: 600;
    color: var(--warning);
  }

  .chart-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    margin-bottom: 6px;
  }

  .chart-title {
    font-size: 12px;
    font-weight: 500;
  }

  .chart-sub {
    font-size: 10.5px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .chart-sub.strong {
    color: var(--text-primary);
    font-weight: 600;
  }

  .danger {
    color: var(--danger) !important;
  }

  .legend {
    display: flex;
    align-items: center;
    gap: 12px;
    margin-top: 6px;
  }

  .leg-item {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 10.5px;
    color: var(--text-secondary);
  }

  .dot {
    width: 6px;
    height: 6px;
    border-radius: 999px;
  }

  .dot.primary {
    background: var(--accent);
  }

  .dot.secondary {
    background: color-mix(in srgb, var(--accent) 42%, transparent);
  }

  .op-row {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .op-top {
    display: flex;
    justify-content: space-between;
    gap: 6px;
    font-size: 11.5px;
  }

  .op-title {
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .op-sub {
    font-size: 10.5px;
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .op-track {
    height: 3px;
    border-radius: 999px;
    background: var(--bar-empty);
    overflow: hidden;
  }

  .op-fill {
    height: 100%;
    border-radius: 999px;
    background: var(--accent);
  }

  .banks-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .empty-banks {
    font-size: 12px;
    color: var(--text-secondary);
  }

  .bank-row {
    display: flex;
    flex-direction: column;
    gap: 2px;
    width: 100%;
    text-align: left;
    padding: 6px 8px;
    border-radius: var(--radius-control);
    border: none;
    background: transparent;
  }

  .bank-row.clickable {
    cursor: pointer;
  }

  .bank-row.clickable:hover {
    background: var(--surface-control);
  }

  .bank-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .bank-name {
    font-size: 12px;
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .bank-mem {
    font-size: 11px;
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .bank-sub {
    font-size: 10.5px;
    color: var(--text-secondary);
  }

  .info-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    font-size: 11.5px;
  }

  .info-lbl {
    color: var(--text-secondary);
  }

  .info-val {
    color: var(--text-primary);
    white-space: nowrap;
  }

  .footer-col {
    display: flex;
    flex-direction: column;
    gap: 5px;
    padding: 10px 14px;
    border-top: var(--border-width) solid var(--border-subtle);
  }

  .footer-btns {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .stretch {
    flex: 1;
  }

  .icon-only {
    padding: 6px 8px;
  }

  .updated-at {
    text-align: center;
    font-size: 10px;
    color: var(--text-secondary);
  }
</style>
