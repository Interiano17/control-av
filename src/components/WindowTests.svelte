<script lang="ts">
  import { errorText } from "../lib/app-state.svelte";
  import { commands, type Snapshot, type WindowRole, type WindowTest } from "../lib/bindings";
  import { windowRoles } from "../lib/texts";

  let { snapshot }: { snapshot: Snapshot } = $props();

  let role = $state<WindowRole>("jwMedia");
  let result = $state<{ ok: boolean; text: string } | null>(null);
  let onTv = $state<string | null>(null);
  const tests: [WindowTest, string][] = [
    ["raise", "Poner encima"],
    ["moveToTv", "Mover a las teles"],
    ["putBack", "Regresar a su lugar"],
  ];

  async function look() {
    try {
      onTv = (await commands.shownOnTv()) ?? "Nada";
    } catch (error) {
      onTv = errorText(error);
    }
  }

  async function run(test: WindowTest, label: string) {
    result = null;
    try {
      await commands.testWindow(role, test);
      result = { ok: true, text: `${label}: listo.` };
    } catch (error) {
      result = { ok: false, text: errorText(error) };
    }
    await look();
  }
</script>

<details ontoggle={(event) => event.currentTarget.open && look()}>
  <summary>Probar ventanas (solo en la versión de pruebas)</summary>
  <p class="muted">
    Mueve una sola ventana, sin OBS ni Zoom. Funciona cuando el estado es «Todo normal». Con «Poner encima», la ventana
    se queda en la pantalla donde está.
  </p>
  <div class="row">
    <select aria-label="Ventana que se prueba" bind:value={role}>
      {#each windowRoles as [key, label] (key)}<option value={key}>{label}</option>{/each}
    </select>
    {#each tests as [test, label] (test)}
      <button disabled={snapshot.running != null} onclick={() => run(test, label)}>{label}</button>
    {/each}
  </div>
  {#if result}<p class={result.ok ? "good" : "bad"} role="status">{result.text}</p>{/if}
  <p class="row">
    <span>La app ve en las teles: <strong>{onTv ?? "…"}</strong></span>
    <button onclick={look}>Volver a mirar</button>
  </p>
</details>

<style>
  details {
    padding: 10px 16px;
    border: 1px dashed var(--line);
    border-radius: 14px;
  }

  summary {
    font-weight: 600;
    cursor: pointer;
  }

  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 12px;
    margin-top: 8px;
  }

  select {
    flex: 1 1 260px;
  }

  .good,
  .bad {
    margin-top: 8px;
    color: var(--ok);
    font-weight: 600;
  }

  .bad {
    color: var(--bad);
  }
</style>
