<script lang="ts">
  import { errorText } from "../lib/app-state.svelte";
  import { commands, type ZoomReading } from "../lib/bindings";

  let reading = $state.raw<ZoomReading | null>(null);
  let problem = $state<string | null>(null);
  let busy = $state(false);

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

  const seconds = (milliseconds: number) =>
    (milliseconds / 1000).toLocaleString("es", { minimumFractionDigits: 1, maximumFractionDigits: 1 });
</script>

<details>
  <summary>Probar Zoom (solo en la versión de pruebas)</summary>
  <p class="muted">
    Lee el panel de participantes y muestra lo que la app entiende. No toca nada en Zoom. El panel debe estar separado
    y fuera de las teles y del timer.
  </p>
  <button disabled={busy} onclick={read}>{busy ? "Leyendo…" : "Leer participantes"}</button>
  {#if problem}<p class="bad" role="alert">{problem}</p>{/if}
  {#if reading && !reading.inMeeting}
    <p class="bad" role="status">Zoom no está en una reunión.</p>
  {:else if reading}
    <p role="status">
      {reading.participants.length}
      {reading.participants.length === 1 ? "participante" : "participantes"}, leídos en {seconds(reading.milliseconds)} s.
    </p>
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

  .bad {
    margin-top: 8px;
    color: var(--bad);
    font-weight: 600;
  }
</style>
