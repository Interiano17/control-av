<script lang="ts">
  import { untrack } from "svelte";
  import { errorText, type App } from "../lib/app-state.svelte";
  import { commands } from "../lib/bindings";
  import { sourceNotes } from "../lib/texts";
  import Modal from "./Modal.svelte";

  let { app, onclose }: { app: App; onclose: () => void } = $props();

  let problem = $state<string | null>(null);
  let fixing = $state(false);
  const items = $derived(app.check?.items ?? []);
  const stage = $derived(app.check?.stage);
  const looking = $derived(problem == null && (stage == null || stage.kind === "checking"));
  const canCheck = $derived(app.snapshot?.canCheck ?? false);
  const failed = $derived(items.filter((item) => item.status === "problem").length);
  const byHand = $derived(items.some((item) => item.status === "byHand"));

  const looks = {
    ok: { mark: "✓", label: "Listo", tone: "good" },
    problem: { mark: "✕", label: "Problema", tone: "bad" },
    byHand: { mark: "?", label: "Revísalo tú", tone: "ask" },
  } as const;

  async function check() {
    problem = null;
    try {
      await app.checkSystem();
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

  // One that was still going on when the window was closed goes on here.
  if (untrack(() => app.check?.stage.kind) !== "checking") void check();
</script>

<Modal title="Revisar sistema" {onclose}>
  {#if problem}
    <p class="summary bad" role="alert">{problem}</p>
  {/if}
  {#if looking}
    <p class="summary">Revisando{stage?.kind === "checking" ? `: ${stage.label}` : ""}…</p>
  {/if}
  <div aria-live="polite">
    {#if stage?.kind === "stopped" && !fixing}
      <p class="summary ask">
        La revisión se detuvo porque empezó una acción. Púlsala otra vez cuando termine.
      </p>
    {:else if stage?.kind === "done"}
      <p class={["summary", failed > 0 ? "bad" : "good"]}>
        {failed === 0
          ? byHand
            ? "Lo que la app puede revisar está listo. Falta que revises lo marcado con «?»."
            : "Todo está listo."
          : failed === 1 ? "Hay 1 cosa por resolver." : `Hay ${failed} cosas por resolver.`}
      </p>
    {/if}
  </div>
  <ul>
    {#each items as item (item.label)}
      <li class={looks[item.status].tone}>
        <span aria-label={looks[item.status].label}>{looks[item.status].mark}</span>
        <div>
          <strong>{item.label}</strong>
          {#if item.source === "simulated"}<span class="muted">{sourceNotes.simulated}</span>{/if}
          <p>{item.detail}</p>
          {#if item.fix === "openProjector"}
            <button class="primary fix" disabled={fixing || !canCheck} onclick={openProjector}>
              {fixing ? "Abriendo…" : "Abrir proyector"}
            </button>
          {/if}
        </div>
      </li>
    {/each}
  </ul>
  {#snippet actions()}
    <button disabled={looking || fixing || !canCheck} onclick={check}>Revisar otra vez</button>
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

  .summary.ask {
    color: var(--warn-ink);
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
