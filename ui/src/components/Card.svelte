<script lang="ts">
  import type { Snippet } from "svelte";

  interface Props {
    padding?: string;
    children: Snippet;
  }

  let { padding = "10px", children }: Props = $props();
</script>

<div class="card" style:padding>
  {@render children()}
</div>

<style>
  .card {
    background: var(--surface-card);
    border: var(--border-width) solid var(--border-subtle);
    border-radius: var(--radius-card);
  }
</style>
