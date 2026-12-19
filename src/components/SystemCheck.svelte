<script lang="ts">
  import { errorText } from "../lib/app-state.svelte";
  import { commands, type CheckItem } from "../lib/bindings";
  import Modal from "./Modal.svelte";

  let { onclose }: { onclose: () => void } = $props();

  let items = $state.raw<CheckItem[] | null>(null);
  let problem = $state<string | null>(null);
  const failed = $derived(items?.filter((item) => !item.ok).length ?? 0);

  async function check() {
    items = null;
    problem = null;
    try {
      items = await commands.checkSystem();
    } catch (error) {
      problem = errorText(error);
    }
  }

  void check();
</script>

<Modal title="Revisar sistema" {onclose}>
  <div aria-live="polite">
    {#if problem}
      <p class="summary bad">{problem}</p>
    {:else if !items}
      <p class="summary">Revisando…</p>
    {:else}
      <p class={["summary", failed > 0 ? "bad" : "good"]}>
        {failed === 0 ? "Todo está listo." : failed === 1 ? "Hay 1 cosa por resolver." : `Hay ${failed} cosas por resolver.`}
      </p>
      <ul>
        {#each items as item (item.label)}
          <li class={item.ok ? "good" : "bad"}>
            <span aria-label={item.ok ? "Listo" : "Problema"}>{item.ok ? "✓" : "✕"}</span>
            <div>
              <strong>{item.label}</strong>
              <p>{item.detail}</p>
            </div>
          </li>
        {/each}
      </ul>
    {/if}
  </div>
  {#snippet actions()}
    <button disabled={!items && !problem} onclick={check}>Revisar otra vez</button>
    <button class="primary" onclick={onclose}>Cerrar</button>
  {/snippet}
</Modal>

<style>
  .summary {
    margin-bottom: 10px;
    font-size: 1.15rem;
    font-weight: 600;
  }

  .summary.good {
    color: var(--ok);
  }

  .summary.bad {
    color: var(--bad);
  }

  ul {
    display: grid;
    gap: 6px;
    padding: 0;
    list-style: none;
  }

  li {
    display: flex;
    gap: 10px;
    padding: 8px 12px;
    border-radius: var(--radius);
  }

  li > span {
    font-weight: 700;
  }

  li.good {
    background: var(--ok-bg);
  }

  li.bad {
    background: var(--bad-bg);
  }

  li.good > span {
    color: var(--ok);
  }

  li.bad > span {
    color: var(--bad);
  }
</style>
