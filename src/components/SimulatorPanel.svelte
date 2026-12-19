<script lang="ts">
  import type { App } from "../lib/app-state.svelte";
  import type { FaultKind, SimulatorState } from "../lib/bindings";

  let { app, simulator }: { app: App; simulator: SimulatorState } = $props();

  let after = $state(0);

  const switches = $derived([
    { kind: "obsConnected", label: "OBS abierto", on: simulator.obsConnected },
    { kind: "inMeeting", label: "Zoom en reunión", on: simulator.inMeeting },
    { kind: "jwOpen", label: "JW Library abierta", on: simulator.jwOpen },
    { kind: "tvConnected", label: "Teles conectadas", on: simulator.tvConnected },
  ] as const);
  const faults: [FaultKind, string][] = [
    ["error", "Da error"],
    ["noEffect", "Dice que sí, pero no hace nada"],
    ["hang", "No responde"],
  ];
</script>

<details>
  <summary>Simulador (solo en desarrollo)</summary>
  <p>
    En las teles se ve: <strong>{simulator.onTv}</strong>. Escena de OBS: <strong>{simulator.scene}</strong>.
  </p>
  <div class="columns">
    <div>
      <h3>Sistema</h3>
      {#each switches as item (item.kind)}
        <label>
          <input
            type="checkbox"
            checked={item.on}
            onchange={(event) => app.simulate({ kind: item.kind, on: event.currentTarget.checked })}
          />
          {item.label}
        </label>
      {/each}
    </div>
    <div>
      <h3>Cámaras en Zoom</h3>
      {#each simulator.participants as person (person.id)}
        <label>
          <input
            type="checkbox"
            checked={person.videoOn}
            onchange={(event) => app.simulate({ kind: "camera", id: person.id, on: event.currentTarget.checked })}
          />
          {person.name}{person.spotlighted ? " (destacado)" : ""}
        </label>
      {/each}
    </div>
    <div>
      <h3>Provocar un fallo</h3>
      <label class="stacked">
        Acciones que sí funcionan antes
        <input type="number" min="0" max="5" bind:value={after} />
      </label>
      {#each faults as [kind, label] (kind)}
        <button
          aria-pressed={simulator.fault?.kind === kind}
          onclick={() => app.simulate({ kind: "fault", fault: { kind, after: after ?? 0 } })}>{label}</button
        >
      {/each}
      {#if simulator.fault}
        <button onclick={() => app.simulate({ kind: "fault", fault: null })}>Quitar el fallo</button>
      {/if}
    </div>
  </div>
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

  .columns {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 16px;
    margin-top: 8px;
  }

  .columns > div {
    display: grid;
    align-content: start;
    gap: 6px;
  }

  h3 {
    font-size: 1rem;
  }

  label {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .stacked {
    display: grid;
  }

  [aria-pressed="true"] {
    border-color: var(--bad);
    color: var(--bad);
  }
</style>
