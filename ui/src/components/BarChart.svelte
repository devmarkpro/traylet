<script lang="ts">
  export interface ChartBarItem {
    id: string | number;
    label: string;
    primary: number;
    secondary?: number;
    highlight?: boolean;
    hitGoal?: boolean;
    errorCount?: number;
  }

  interface Props {
    items: ChartBarItem[];
    maxValue: number;
    trackHeight?: number;
    goalLineValue?: number | null;
    stacked?: boolean;
    hoveredIndex?: number | null;
    onHover?: (index: number | null) => void;
  }

  let {
    items,
    maxValue,
    trackHeight = 56,
    goalLineValue = null,
    stacked = false,
    hoveredIndex = null,
    onHover,
  }: Props = $props();

  let safeMax = $derived(Math.max(1, maxValue));
  let goalTopPct = $derived(
    goalLineValue != null
      ? Math.max(0, Math.min(100, (1 - goalLineValue / safeMax) * 100))
      : null
  );

  function barPx(val: number): number {
    if (!Number.isFinite(val) || val <= 0) return 0;
    return Math.max(3, Math.round((Math.min(val, safeMax) / safeMax) * trackHeight));
  }
</script>

<div class="chart-wrap">
  {#if goalTopPct !== null}
    <div
      class="goal-line"
      style:top={`calc(${(goalTopPct / 100) * trackHeight}px)`}
    ></div>
  {/if}

  <div class="bars" style:--track-h={`${trackHeight}px`}>
    {#each items as item, idx (item.id)}
      {@const isHov = hoveredIndex === idx}
      {@const total = stacked ? item.primary + (item.secondary ?? 0) : item.primary}
      {@const totalPx = barPx(total)}
      {@const primaryPx = stacked && total > 0 ? Math.max(item.primary > 0 ? 2 : 0, Math.round((totalPx * item.primary) / total)) : totalPx}
      {@const secondaryPx = stacked ? Math.max(0, totalPx - primaryPx) : 0}

      <button
        type="button"
        class="col"
        aria-label={`${item.label}: ${total}`}
        onmouseenter={() => onHover?.(idx)}
        onmouseleave={() => onHover?.(hoveredIndex === idx ? null : hoveredIndex)}
        onfocus={() => onHover?.(idx)}
        onblur={() => onHover?.(hoveredIndex === idx ? null : hoveredIndex)}
      >
        <div class="track" style:height={`${trackHeight}px`}>
          {#if (item.errorCount ?? 0) > 0}
            <span class="err-dot" title={`${item.errorCount} errors`}></span>
          {/if}

          {#if total > 0}
            {#if stacked}
              <div class="stack" class:hovered={isHov}>
                {#if secondaryPx > 0}
                  <div class="seg-secondary" style:height={`${secondaryPx}px`}></div>
                {/if}
                {#if primaryPx > 0}
                  <div class="seg-primary" style:height={`${primaryPx}px`}></div>
                {/if}
              </div>
            {:else}
              <div
                class="single-bar"
                class:accent={isHov || item.highlight}
                class:goal={item.hitGoal && !isHov && !item.highlight}
                style:height={`${Math.max(4, totalPx)}px`}
              ></div>
            {/if}
          {:else}
            <div class="empty-notch"></div>
          {/if}
        </div>
        <span class="day-lbl" class:active={isHov || item.highlight}>{item.label}</span>
      </button>
    {/each}
  </div>
</div>

<style>
  .chart-wrap {
    position: relative;
    width: 100%;
  }

  .goal-line {
    position: absolute;
    left: 0;
    right: 0;
    height: 1px;
    border-top: 1px dashed color-mix(in srgb, var(--accent) 45%, transparent);
    pointer-events: none;
    z-index: 1;
  }

  .bars {
    display: grid;
    grid-template-columns: repeat(7, minmax(0, 1fr));
    gap: 6px;
    align-items: end;
  }

  .col {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    padding: 0;
    border: none;
    background: transparent;
    cursor: pointer;
    border-radius: var(--radius-control);
  }

  .track {
    width: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: flex-end;
    gap: 3px;
  }

  .err-dot {
    width: 5px;
    height: 5px;
    border-radius: 999px;
    background: var(--danger);
    flex-shrink: 0;
  }

  .single-bar {
    width: 20px;
    border-radius: 3.5px;
    background: var(--bar-muted);
    transition: background-color var(--motion-duration) var(--motion-ease), height 180ms ease-out;
  }

  .single-bar.goal {
    background: color-mix(in srgb, var(--accent) 68%, transparent);
  }

  .single-bar.accent {
    background: var(--accent);
  }

  .stack {
    width: 20px;
    display: flex;
    flex-direction: column;
    border-radius: 3.5px;
    overflow: hidden;
  }

  .seg-secondary {
    width: 100%;
    background: color-mix(in srgb, var(--accent) 42%, transparent);
  }

  .seg-primary {
    width: 100%;
    background: color-mix(in srgb, var(--accent) 88%, transparent);
  }

  .stack.hovered .seg-secondary {
    background: color-mix(in srgb, var(--accent) 62%, transparent);
  }

  .stack.hovered .seg-primary {
    background: var(--accent);
  }

  .empty-notch {
    width: 20px;
    height: 2px;
    border-radius: 1px;
    background: var(--bar-empty);
  }

  .day-lbl {
    font-size: 10px;
    color: var(--text-secondary);
  }

  .day-lbl.active {
    font-weight: 600;
    color: var(--text-primary);
  }
</style>
