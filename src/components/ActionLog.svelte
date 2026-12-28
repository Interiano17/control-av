<script lang="ts">
  import type { LogEntry } from "../lib/bindings";
  import ReportDialog from "./ReportDialog.svelte";

  let { entries }: { entries: LogEntry[] } = $props();

  let reporting = $state(false);
</script>

<section aria-labelledby="log-title">
  <div class="title">
    <h2 id="log-title">Lo que ha hecho la app</h2>
    <button onclick={() => (reporting = true)}>Copiar informe</button>
  </div>
  {#if entries.length === 0}
    <p class="muted">Todavía nada.</p>
  {:else}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <ul tabindex="0" aria-labelledby="log-title">
      {#each entries as entry (entry.id)}
        <li class={entry.level}>
          <time>{entry.time}</time>
          <span>{entry.level === "ok" ? "✓ " : ""}{entry.text}</span>
        </li>
      {/each}
    </ul>
  {/if}
</section>

{#if reporting}
  <ReportDialog onclose={() => (reporting = false)} />
{/if}

<style>
  section {
    display: grid;
    gap: 6px;
    padding: 12px 16px;
    border: 1px solid var(--line);
    border-radius: 14px;
    background: var(--surface);
  }

  .title {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }

  .title button {
    min-height: 36px;
    padding: 4px 12px;
  }

  h2 {
    font-size: 1rem;
  }

  ul {
    height: 132px;
    padding: 0;
    overflow-y: auto;
    list-style: none;
  }

  li {
    display: flex;
    gap: 12px;
    padding: 2px 0;
  }

  time {
    flex: none;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }

  .info {
    font-weight: 600;
  }

  .ok span {
    color: var(--ok);
  }

  .error span {
    color: var(--bad);
    font-weight: 600;
  }
</style>
