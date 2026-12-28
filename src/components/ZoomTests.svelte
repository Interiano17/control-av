<script lang="ts">
  import { errorText } from "../lib/app-state.svelte";
  import { commands, type Snapshot, type ZoomReading, type ZoomTest } from "../lib/bindings";

  let { snapshot }: { snapshot: Snapshot } = $props();

  let reading = $state.raw<ZoomReading | null>(null);
  let problem = $state<string | null>(null);
  let busy = $state(false);
  /** Id of the person the menu tests use. */
  let chosen = $state("");
  let result = $state<{ ok: boolean; text: string } | null>(null);
  const tests: [ZoomTest, string][] = [
    ["check", "¿Está destacado?"],
    ["spotlight", "Destacar"],
    ["addSpotlight", "Añadir destacado"],
    ["removeSpotlight", "Quitar destacado"],
  ];
  /** The app never acts on someone it doubts. */
  const usable = $derived(reading?.participants.filter((person) => person.doubt == null) ?? []);

  const count = $derived(reading?.participants.length ?? 0);

  async function read() {
    busy = true;
    problem = null;
    try {
      reading = await commands.readZoom();
    } catch (error) {
      reading = null;
      problem = errorText(error);
    } finally {
      busy = false;
    }
  }

  async function test(which: ZoomTest, label: string) {
    result = null;
    try {
      result = { ok: true, text: `${label}: ${await commands.testZoom(chosen, which)}` };
    } catch (error) {
      result = { ok: false, text: `${label}: ${errorText(error)}` };
    }
  }

  const seconds = (milliseconds: number) =>
    (milliseconds / 1000).toLocaleString("es", { minimumFractionDigits: 1, maximumFractionDigits: 1 });
</script>

<details>
  <summary>Probar Zoom (solo en la versión de pruebas)</summary>
  <p class="muted">
    Lee el panel de participantes y muestra lo que la app entiende. Si no caben todos, la lista se mueve sola: no la toques
    mientras lee. Después puedes probar el menú de una persona: cada
    prueba abre su menú y lo comprueba abriéndolo otra vez. Funciona cuando el estado es «Todo normal». El panel debe
    estar separado y fuera de las teles y del timer.
  </p>
  <button disabled={busy || !snapshot.canCheck} onclick={read}>{busy ? "Leyendo…" : "Leer participantes"}</button>
  {#if problem}<p class="bad" role="alert">{problem}</p>{/if}
  {#if reading && !reading.inMeeting}
    <p class="bad" role="status">Zoom no está en una reunión.</p>
  {:else if reading}
    <p role="status">
      {count}{(reading.total ?? 0) > count ? ` de ${reading.total}` : ""}
      {count === 1 && reading.complete ? "participante" : "participantes"}, leídos en {seconds(
        reading.milliseconds,
      )} s.
    </p>
    {#if !reading.complete}
      <p class="bad" role="alert">
        La app no pudo asegurar que vio a todos. Puede faltar alguien, o la lista cambió mientras la recorría.
      </p>
    {/if}
    <table>
      <thead>
        <tr><th scope="col">Nombre</th><th scope="col">Cámara</th><th scope="col">Aviso</th></tr>
      </thead>
      <tbody>
        {#each reading.participants as person, index (index)}
          <tr class={{ doubt: person.doubt != null }}>
            <td>{person.name}{person.me ? " (esta laptop)" : ""}</td>
            <td>{person.doubt != null ? "No se sabe" : person.videoOn ? "Encendida" : "Apagada"}</td>
            <td>{person.doubt ?? ""}</td>
          </tr>
        {/each}
      </tbody>
    </table>
    {#if usable.length > 0}
      <div class="row">
        <select aria-label="Persona que se prueba" bind:value={chosen}>
          <option value="" disabled>Elige a una persona</option>
          {#each usable as person (person.id)}<option value={person.id}>{person.name}</option>{/each}
        </select>
        {#each tests as [which, label] (which)}
          <button disabled={chosen === "" || snapshot.running != null} onclick={() => test(which, label)}>{label}</button>
        {/each}
      </div>
    {/if}
    {#if result}<p class={result.ok ? "good" : "bad"} role={result.ok ? "status" : "alert"}>{result.text}</p>{/if}
  {/if}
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

  button {
    margin-top: 8px;
  }

  table {
    width: 100%;
    margin-top: 8px;
    border-collapse: collapse;
  }

  th,
  td {
    padding: 4px 8px;
    border-bottom: 1px solid var(--line);
    text-align: left;
    vertical-align: top;
  }

  tr.doubt td {
    color: var(--bad);
  }

  .row {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    align-items: center;
    margin-top: 8px;
  }

  .row button {
    margin-top: 0;
  }

  .good,
  .bad {
    margin-top: 8px;
    font-weight: 600;
  }

  .good {
    color: var(--ok);
  }

  .bad {
    color: var(--bad);
  }
</style>
