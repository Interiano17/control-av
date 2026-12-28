<script lang="ts">
  import type { App } from "../lib/app-state.svelte";
  import type { Snapshot } from "../lib/bindings";
  import ActionButton from "./ActionButton.svelte";
  import SlotRow from "./SlotRow.svelte";

  let { app, snapshot }: { app: App; snapshot: Snapshot } = $props();

  let first = $state("");
  let second = $state("");

  const names = $derived([first, second].map((name) => name.trim()).filter(Boolean));
  const byHand = $derived(snapshot.sources.zoom === "byHand");
  const editing = $derived(snapshot.slots.length === 0);
  const live = $derived(snapshot.state.kind === "assignmentLive");
  const unknown = $derived(
    live
      ? "No se pudo comprobar cómo sigue la asignación. Arriba está lo último que se supo."
      : "No se pudo revisar la lista de Zoom. Arriba está lo último que se supo. " +
          "Si sigue así, «Iniciar asignación» no se puede usar.",
  );

  function use([one = "", two = ""]: string[]) {
    first = one;
    second = two;
  }
</script>

<section aria-labelledby="assignment-title">
  <h2 id="assignment-title">Asignación por Zoom</h2>

  {#if byHand}
    <p class="by-hand">
      Por ahora, las asignaciones se hacen a mano en Zoom: la app todavía no puede ver quién tiene la cámara encendida.
    </p>
  {/if}
  {#if editing}
    <form
      onsubmit={(event) => {
        event.preventDefault();
        void app.prepare(names);
      }}
    >
      <label>
        Primera persona
        <input bind:value={first} autocomplete="off" />
      </label>
      <label>
        Segunda persona (si hay)
        <input bind:value={second} autocomplete="off" />
      </label>
      <div class="pair">
        <button class="primary" disabled={!app.can("prepareAssignment") || names.length === 0}>Preparar</button>
        <button type="button" disabled={names.length === 0} onclick={() => app.saveNames(names)}>
          Guardar para esta semana
        </button>
      </div>
    </form>
    {#if snapshot.savedAssignments.length > 0}
      <div class="saved">
        <p class="muted">Guardadas esta semana:</p>
        <ul>
          {#each snapshot.savedAssignments as saved (saved.join("|"))}
            <li>
              <button type="button" onclick={() => use(saved)}>{saved.join(" y ")}</button>
              <button type="button" aria-label="Borrar {saved.join(' y ')}" onclick={() => app.removeNames(saved)}>
                ✕
              </button>
            </li>
          {/each}
        </ul>
      </div>
    {/if}
  {:else}
    <ul class="slots">
      {#each snapshot.slots as slot, index (index)}
        <SlotRow
          {slot}
          waiting={app.can("cancelAssignment")}
          {live}
          onchoose={(id) => app.choose(index, id)}
        />
      {/each}
    </ul>
    {#if snapshot.peopleProblem}
      <p class="unknown" role="status">
        {unknown} {snapshot.peopleProblem}
      </p>
    {/if}
    <div class="pair">
      <ActionButton {app} action="startAssignment" big>Iniciar asignación</ActionButton>
      <ActionButton {app} action="endAssignment" big>Terminar asignación</ActionButton>
    </div>
    {#if app.can("cancelAssignment")}
      <ActionButton {app} action="cancelAssignment" plain>Cancelar y cambiar nombres</ActionButton>
    {/if}
  {/if}
</section>

<style>
  section,
  form {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  section {
    padding: 16px;
    border: 1px solid var(--line);
    border-radius: 14px;
    background: var(--surface);
  }

  label {
    display: grid;
    gap: 4px;
    font-weight: 600;
  }

  .by-hand,
  .unknown {
    padding: 10px 14px;
    border-radius: var(--radius);
    background: var(--warn-bg);
    color: var(--warn-ink);
  }

  .pair {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 10px;
  }

  ul {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    padding: 0;
    list-style: none;
  }

  .slots {
    flex-direction: column;
    flex-wrap: nowrap;
  }

  .saved {
    display: grid;
    gap: 6px;
  }

  .saved li {
    display: flex;
    max-width: 100%;
  }

  .saved button:first-child {
    border-right: 0;
    border-radius: var(--radius) 0 0 var(--radius);
    overflow-wrap: anywhere;
  }

  .saved button:last-child {
    min-width: 44px;
    border-radius: 0 var(--radius) var(--radius) 0;
  }
</style>
