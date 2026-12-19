<script lang="ts">
  import type { App } from "../lib/app-state.svelte";

  let { app, task }: { app: App; task: string } = $props();
</script>

<section aria-label="Falta en Zoom">
  <p role="status"><strong>Falta en Zoom:</strong> {task}</p>
  <button onclick={app.confirmZoomTask}>Listo, ya lo hice</button>
</section>

<style>
  section {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px 16px;
    padding: 14px 16px;
    border: 2px solid var(--warn-ink);
    border-radius: 14px;
    background: var(--warn-bg);
    color: var(--warn-ink);
  }

  p {
    flex: 1 1 320px;
    font-size: 1.3rem;
  }

  button {
    color: var(--ink);
  }
</style>
