<script lang="ts">
  import { errorText } from "../lib/app-state.svelte";
  import { commands, type CheckItem } from "../lib/bindings";
  import { sourceNotes } from "../lib/texts";
  import Modal from "./Modal.svelte";

  let { onclose }: { onclose: () => void } = $props();

  let items = $state.raw<CheckItem[] | null>(null);
  let problem = $state<string | null>(null);
  let fixing = $state(false);
  const failed = $derived(items?.filter((item) => item.status === "problem").length ?? 0);
  const byHand = $derived(items?.some((item) => item.status === "byHand") ?? false);

  const looks = {
    ok: { mark: "✓", label: "Listo", tone: "good" },
    problem: { mark: "✕", label: "Problema", tone: "bad" },
    byHand: { mark: "?", label: "Revísalo tú", tone: "ask" },
  } as const;

  async function check() {
    items = null;
    problem = null;
    try {
      items = await commands.checkSystem();
    } catch (error) {
      problem = errorText(error);
    }
  }

  /** Only reads OBS and the windows, except this button, which the volunteer presses. */
  async function openProjector() {
    fixing = true;
    problem = null;
    try {
      await commands.openProjector();
      await check();
    } catch (error) {
      problem = errorText(error);
    } finally {
      fixing = false;
    }
  }

  void check();
</script>

<Modal title="Revisar sistema" {onclose}>
  <div aria-live="polite">
    {#if problem}
      <p class="summary bad" role="alert">{problem}</p>
    {/if}
    {#if !items && !problem}
      <p class="summary">Revisando…</p>
    {:else if items}
      <p class={["summary", failed > 0 ? "bad" : "good"]}>
        {failed === 0
          ? byHand
            ? "Lo que la app puede revisar está listo. Falta que revises lo marcado con «?»."
            : "Todo está listo."
          : failed === 1 ? "Hay 1 cosa por resolver." : `Hay ${failed} cosas por resolver.`}
      </p>
      <ul>
        {#each items as item (item.label)}
          <li class={looks[item.status].tone}>
            <span aria-label={looks[item.status].label}>{looks[item.status].mark}</span>
            <div>
              <strong>{item.label}</strong>
              {#if item.source === "simulated"}<span class="muted">{sourceNotes.simulated}</span>{/if}
              <p>{item.detail}</p>
              {#if item.fix === "openProjector"}
                <button class="primary fix" disabled={fixing} onclick={openProjector}>
                  {fixing ? "Abriendo…" : "Abrir proyector"}
                </button>
              {/if}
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

  .fix {
    margin-top: 6px;
  }

  li.good {
    background: var(--ok-bg);
  }

  li.bad {
    background: var(--bad-bg);
  }

  li.ask {
    background: var(--warn-bg);
  }

  li.ask > span {
    color: var(--warn-ink);
  }

  li.good > span {
    color: var(--ok);
  }

  li.bad > span {
    color: var(--bad);
  }
</style>
