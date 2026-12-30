<script lang="ts">
  import type { App } from "../lib/app-state.svelte";
  import type { AppState } from "../lib/bindings";
  import { modeTexts } from "../lib/texts";

  let { app, error }: { app: App; error: Extract<AppState, { kind: "error" }> } = $props();

  // The volunteer may have scrolled down to the log.
  const show = (panel: HTMLElement) => panel.scrollIntoView?.({ block: "nearest" });
</script>

<section role="alert" {@attach show}>
  <div>
    <h2>No se pudo: {error.step}</h2>
    <p>{error.message}</p>
  </div>
  <div class="actions">
    <button class="primary" disabled={!app.can("retry")} onclick={() => app.run("retry")}>
      Intentar este paso otra vez
    </button>
    <p class="muted">Repite solo ese paso y sigue con los que faltan.</p>
  </div>
  <div>
    <h3>O termina a mano, haciendo esto:</h3>
    <ol>
      {#each error.remaining as step, index (index)}
        <li>{step}</li>
      {/each}
    </ol>
  </div>
  <div class="actions">
    <button disabled={!app.can("confirmManual")} onclick={() => app.run("confirmManual")}>
      Ya lo terminé a mano
    </button>
    <p class="muted">La app seguirá en «{modeTexts[error.target].title}». Si prefieres empezar de nuevo, usa Restaurar.</p>
  </div>
</section>

<style>
  section {
    display: grid;
    gap: 12px;
    padding: 16px;
    border: 2px solid var(--bad);
    border-radius: 14px;
    background: var(--surface);
  }

  h2 {
    color: var(--bad);
  }

  h3 {
    font-size: 1rem;
  }

  ol {
    padding-left: 24px;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 14px;
  }

  .actions p {
    flex: 1 1 280px;
  }
</style>
