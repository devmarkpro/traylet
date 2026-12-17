<script lang="ts">
  import type { Snippet } from "svelte";
  import type { PlatformKind } from "../lib/types";

  interface Props {
    platform: PlatformKind;
    title?: string;
    mode?: "popover" | "settings";
    onDismiss?: () => void;
    children: Snippet;
  }

  let { platform, title = "Traylet", mode = "popover", onDismiss, children }: Props = $props();

  function handleKeydown(ev: KeyboardEvent) {
    if (ev.key === "Escape" && onDismiss) {
      ev.preventDefault();
      onDismiss();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

<div
  class="surface"
  class:settings={mode === "settings"}
  data-platform={platform}
>
  {#if platform === "linux" && mode === "popover"}
    <header class="linux-header">
      <span class="linux-title">{title}</span>
      {#if onDismiss}
        <button class="linux-close" type="button" aria-label="Close window" onclick={onDismiss}>
          <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round">
            <path d="M4 4l8 8M12 4l-8 8" />
          </svg>
        </button>
      {/if}
    </header>
  {/if}
  <div class="surface-body">
    {@render children()}
  </div>
</div>

<style>
  .surface {
    width: 100%;
    height: 100vh;
    display: flex;
    flex-direction: column;
    background: var(--surface-window);
    border: var(--border-width) solid var(--border-subtle);
    border-top-color: color-mix(in srgb, var(--specular-top) 70%, var(--border-subtle));
    border-radius: var(--radius-outer);
    overflow: hidden;
    animation: surface-enter var(--motion-duration) var(--motion-ease) both;
  }

  .surface.settings {
    background: var(--surface-settings);
    border-radius: 0;
    border: none;
  }

  .surface-body {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .linux-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 8px 12px;
    background: var(--surface-header, var(--surface-window));
    border-bottom: 1px solid var(--border-subtle);
  }

  .linux-title {
    font-size: 13px;
    font-weight: 700;
    color: var(--text-primary);
  }

  .linux-close {
    width: 24px;
    height: 24px;
    border-radius: 999px;
    border: none;
    background: var(--surface-control);
    color: var(--text-primary);
    display: grid;
    place-items: center;
    cursor: pointer;
  }

  .linux-close:hover {
    background: var(--surface-control-hover);
  }

  @keyframes surface-enter {
    from {
      opacity: 0;
      transform: translateY(var(--enter-offset-y));
    }
    to {
      opacity: 1;
      transform: translateY(0);
    }
  }
</style>
