<script lang="ts">
  import type { Snapshot } from "../lib/bindings";
  import { banner, modeTexts, sourceNotes, stateTitle } from "../lib/texts";

  let { snapshot }: { snapshot: Snapshot } = $props();

  const build = $derived(banner(snapshot.sources));
  const lights = $derived([
    { name: "OBS", ok: snapshot.health.obs, source: snapshot.sources.obs },
    { name: "Zoom", ok: snapshot.health.zoom, source: snapshot.sources.zoom },
    { name: "JW Library", ok: snapshot.health.jw, source: snapshot.sources.windows },
    { name: "Pantallas", ok: snapshot.health.displays, source: snapshot.sources.displays },
  ]);
</script>

<header>
  <p class={["build", build.kind]}>{build.text}</p>
  <div class={["bar", snapshot.state.kind, { working: snapshot.running }]}>
    <div class="state" aria-live="polite">
      {#if snapshot.running}
        <h1>{snapshot.running.label}…</h1>
        <p>Paso {snapshot.running.number} de {snapshot.running.total}. Espera un momento.</p>
      {:else}
        <h1>{stateTitle(snapshot.state)}</h1>
        {#if snapshot.state.kind === "error"}
          <p>La app se detuvo. Abajo dice qué falta.</p>
        {:else if snapshot.state.kind === "interrupted"}
          <p>Abajo dice qué hacer.</p>
        {:else if snapshot.tvProblem}
          <p>Algo cambió. Abajo dice qué revisar.</p>
        {:else}
          <p>En las teles: {modeTexts[snapshot.state.kind].onTv}</p>
        {/if}
      {/if}
    </div>
    <ul aria-label="Conexiones">
      {#each lights as light (light.name)}
        <li class={{ ok: light.ok, unknown: light.ok === null }}>
          <span class="mark" aria-hidden="true">{light.ok === null ? "–" : light.ok ? "✓" : "✕"}</span>
          {light.name}
          {#if sourceNotes[light.source]}<span class="source">{sourceNotes[light.source]}</span>{/if}
          {#if light.ok !== null}<span class="reader">{light.ok ? "listo" : "con problema"}</span>{/if}
        </li>
      {/each}
    </ul>
  </div>
</header>

<style>
  .build {
    padding: 4px 20px;
    background: var(--warn-bg);
    color: var(--warn-ink);
    font-weight: 600;
    text-align: center;
  }

  .build.mixed {
    background: #cfe3f8;
    color: #0a3c70;
  }

  .build.trial {
    background: #8f2c00;
    color: #fff;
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

  .bar.idle,
  .bar.zoomEnded {
    background: #33414f;
  }

  .bar.error,
  .bar.interrupted {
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

  li.unknown {
    color: #52606d;
  }

  .source {
    font-size: 0.85rem;
    font-weight: 400;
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
