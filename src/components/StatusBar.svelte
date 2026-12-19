<script lang="ts">
  import type { Snapshot } from "../lib/bindings";
  import { modeTexts, stateTitle } from "../lib/texts";

  let { snapshot }: { snapshot: Snapshot } = $props();

  const lights = $derived([
    { name: "OBS", ok: snapshot.health.obs },
    { name: "Zoom", ok: snapshot.health.zoom },
    { name: "JW Library", ok: snapshot.health.jw },
    { name: "Pantallas", ok: snapshot.health.displays },
  ]);
</script>

<header>
  {#if snapshot.simulated}
    <p class="simulated">MODO SIMULADO: no controla OBS, Zoom ni las teles de verdad</p>
  {/if}
  <div class={["bar", snapshot.state.kind, { working: snapshot.running }]}>
    <div class="state" aria-live="polite">
      {#if snapshot.running}
        <h1>{snapshot.running.label}…</h1>
        <p>Paso {snapshot.running.number} de {snapshot.running.total}. Espera un momento.</p>
      {:else}
        <h1>{stateTitle(snapshot.state)}</h1>
        {#if snapshot.state.kind === "error"}
          <p>La app se detuvo. Abajo dice qué falta.</p>
        {:else}
          <p>En las teles: {modeTexts[snapshot.state.kind].onTv}</p>
        {/if}
      {/if}
    </div>
    <ul aria-label="Conexiones">
      {#each lights as light (light.name)}
        <li class={{ ok: light.ok }}>
          <span class="mark" aria-hidden="true">{light.ok ? "✓" : "✕"}</span>
          {light.name}
          <span class="reader">{light.ok ? "listo" : "con problema"}</span>
        </li>
      {/each}
    </ul>
  </div>
</header>

<style>
  .simulated {
    padding: 4px 20px;
    background: var(--warn-bg);
    color: var(--warn-ink);
    font-weight: 600;
    text-align: center;
  }

  .bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 10px 24px;
    padding: 16px 20px;
    background: #0b5cad;
    color: #fff;
  }

  .bar.idle {
    background: #33414f;
  }

  .bar.error {
    background: #b3261e;
  }

  .bar.working {
    background: #5b3f9e;
  }

  h1 {
    font-size: 1.9rem;
    line-height: 1.15;
  }

  ul {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    padding: 0;
    list-style: none;
  }

  li {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 5px 12px 5px 6px;
    border-radius: 99px;
    background: #fff;
    color: #b3261e;
    font-weight: 600;
  }

  li.ok {
    color: #157a3e;
  }

  .mark {
    display: grid;
    width: 22px;
    height: 22px;
    border-radius: 50%;
    place-items: center;
    background: currentColor;
    font-size: 0.8rem;
    line-height: 1;
    -webkit-text-fill-color: #fff;
  }

  .reader {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
  }
</style>
