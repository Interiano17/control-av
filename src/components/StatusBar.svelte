<script lang="ts">
  import type { Light, Snapshot, Source } from "../lib/bindings";
  import { banner, modeTexts, sourceNotes, stateTitle } from "../lib/texts";

  let { snapshot }: { snapshot: Snapshot } = $props();

  const build = $derived(banner(snapshot.sources));
  const lights = $derived([
    { name: "OBS", light: snapshot.health.obs, source: snapshot.sources.obs },
    { name: "Zoom", light: snapshot.health.zoom, source: snapshot.sources.zoom },
    { name: "JW Library", light: snapshot.health.jw, source: snapshot.sources.windows },
    { name: "Pantallas", light: snapshot.health.displays, source: snapshot.sources.displays },
  ]);
  const marks = { ok: "✓", problem: "✕", byHand: "–" };
  /** The light whose reason was asked for. */
  let asked = $state<string | null>(null);
  const reason = $derived.by(() => {
    const light = lights.find(({ name }) => name === asked)?.light;
    return light?.kind === "problem" ? light.reason : null;
  });

  // One that is solved does not open by itself if it fails again.
  $effect(() => {
    if (reason === null) asked = null;
  });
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
      {#snippet content(name: string, kind: Light["kind"], source: Source)}
        <span class="mark" aria-hidden="true">{marks[kind]}</span>
        {name}
        {#if sourceNotes[source]}<span class="source">{sourceNotes[source]}</span>{/if}
        {#if kind !== "byHand"}<span class="reader">{kind === "ok" ? "listo" : "con problema"}</span>{/if}
      {/snippet}
      {#each lights as { name, light, source } (name)}
        <li>
          {#if light.kind === "problem"}
            <button
              class="light"
              aria-expanded={asked === name}
              aria-controls="light-reason"
              onclick={() => (asked = asked === name ? null : name)}
            >
              {@render content(name, light.kind, source)}
              <span class="more" aria-hidden="true">{asked === name ? "▴" : "▾"}</span>
            </button>
          {:else}
            <span class={["light", light.kind]}>{@render content(name, light.kind, source)}</span>
          {/if}
        </li>
      {/each}
    </ul>
    <div id="light-reason" class="reason" role="status">
      {#if reason !== null}<p><strong>{asked}:</strong> {reason}</p>{/if}
    </div>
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

  .light {
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: 0;
    padding: 5px 12px 5px 6px;
    border: 0;
    border-radius: 99px;
    background: #fff;
    color: #b3261e;
    font-weight: 600;
  }

  button.light:hover {
    background: #fdecea;
  }

  button.light:focus-visible {
    outline-color: #fff;
  }

  .light.ok {
    color: #157a3e;
  }

  .light.byHand {
    color: #52606d;
  }

  .more {
    font-size: 0.8rem;
  }

  .reason {
    flex-basis: 100%;
  }

  .reason:empty {
    display: none;
  }

  .reason p {
    padding: 8px 14px;
    border-radius: var(--radius);
    background: #fff;
    color: #17212b;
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
