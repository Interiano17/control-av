<script lang="ts">
  import { errorText } from "../lib/app-state.svelte";
  import { commands, type Config, type DisplayList } from "../lib/bindings";
  import DisplayMap from "./DisplayMap.svelte";
  import Modal from "./Modal.svelte";

  let { onclose }: { onclose: () => void } = $props();

  let config = $state<Config | null>(null);
  let scenes = $state.raw<string[]>([]);
  let displays = $state.raw<DisplayList | null>(null);
  let displayProblem = $state<string | null>(null);
  let problem = $state<string | null>(null);
  let saving = $state(false);

  const windowFields = [
    ["zoomMain", "Ventana principal de Zoom"],
    ["zoomSecond", "Segunda ventana de Zoom"],
    ["zoomParticipants", "Panel de participantes de Zoom"],
    ["jwMedia", "Ventana multimedia de JW Library"],
  ] as const;
  const zoomTexts = [
    ["moreMenu", "Menú de cada participante"],
    ["spotlight", "Destacar"],
    ["addSpotlight", "Añadir destacado"],
    ["removeSpotlight", "Quitar destacado"],
  ] as const;
  const shortcutFields = [
    ["showImage", "Mostrar imagen"],
    ["hideImage", "Quitar imagen"],
    ["startAssignment", "Iniciar asignación"],
    ["endAssignment", "Terminar asignación"],
  ] as const;

  async function readDisplays() {
    displayProblem = null;
    try {
      displays = await commands.listDisplays();
    } catch (error) {
      displayProblem = errorText(error);
    }
  }

  async function load() {
    try {
      config = await commands.getConfig();
      await readDisplays();
      scenes = await commands.listScenes();
    } catch (error) {
      problem = errorText(error);
    }
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (!config) return;
    saving = true;
    problem = null;
    try {
      await commands.saveConfig($state.snapshot(config));
      onclose();
    } catch (error) {
      problem = errorText(error);
    } finally {
      saving = false;
    }
  }

  void load();
</script>

<Modal title="Configuración" {onclose}>
  {#if config}
    <form id="settings-form" onsubmit={save}>
      <fieldset>
        <legend>Pantallas</legend>
        {#if displayProblem}<p class="problem" role="alert">{displayProblem}</p>{/if}
        {#if displays}<DisplayMap list={displays} bind:config={config.displays} />{/if}
        <div class="grid below">
          <label>
            Cuántas pantallas debe haber
            <input type="number" min="1" max="16" required bind:value={config.displays.expectedCount} />
          </label>
          <button type="button" onclick={readDisplays}>Volver a leer las pantallas</button>
        </div>
      </fieldset>

      <fieldset>
        <legend>OBS</legend>
        {#if scenes.length === 0}
          <p class="muted">
            Para elegir las escenas de una lista, abre OBS, guarda aquí los datos de conexión y vuelve a entrar.
          </p>
        {/if}
        <datalist id="scenes">
          {#each scenes as scene (scene)}<option value={scene}></option>{/each}
        </datalist>
        <div class="grid">
          <label>Escena de las teles<input list="scenes" bind:value={config.obs.tvScene} /></label>
          <label>Escena de la cámara<input list="scenes" bind:value={config.obs.webcamScene} /></label>
          <label>Dirección<input bind:value={config.obs.host} /></label>
          <label>Puerto<input type="number" min="1" max="65535" required bind:value={config.obs.port} /></label>
          <label>Contraseña<input type="password" autocomplete="off" bind:value={config.obs.password} /></label>
        </div>
      </fieldset>

      <fieldset>
        <legend>Zoom</legend>
        <div class="grid">
          <label>Nombre de esta laptop en Zoom<input bind:value={config.zoom.ownName} /></label>
          <label>
            Ventana para las asignaciones
            <select bind:value={config.zoom.assignmentWindow}>
              <option value="main">Ventana principal</option>
              <option value="second">Segunda ventana</option>
            </select>
          </label>
          {#each zoomTexts as [key, label] (key)}
            <label>Texto: {label}<input bind:value={config.zoom[key]} /></label>
          {/each}
        </div>
      </fieldset>

      <fieldset>
        <legend>Cómo reconocer cada ventana</legend>
        <p class="muted">Basta con llenar uno de los tres datos. Se busca que lo contenga.</p>
        {#each windowFields as [key, label] (key)}
          <p class="window">{label}</p>
          <div class="grid three">
            <label>Título<input bind:value={config.windows[key].title} /></label>
            <label>Programa<input bind:value={config.windows[key].process} /></label>
            <label>Clase<input bind:value={config.windows[key].className} /></label>
          </div>
        {/each}
      </fieldset>

      <fieldset>
        <legend>Teclas rápidas</legend>
        <p class="muted">Se guardan, pero todavía no funcionan.</p>
        <div class="grid">
          {#each shortcutFields as [key, label] (key)}
            <label>{label}<input bind:value={config.shortcuts[key]} /></label>
          {/each}
        </div>
      </fieldset>

      <fieldset>
        <legend>Tiempos, en segundos</legend>
        <div class="grid">
          <label>
            Máximo por paso<input type="number" min="1" max="60" required bind:value={config.timing.stepSeconds} />
          </label>
          <label>
            Para comprobar cada paso
            <input type="number" min="1" max="30" required bind:value={config.timing.verifySeconds} />
          </label>
        </div>
      </fieldset>
    </form>
  {:else if !problem}
    <p>Cargando…</p>
  {/if}

  {#snippet actions()}
    {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
    <button type="button" onclick={onclose}>Cancelar</button>
    <button class="primary" form="settings-form" disabled={!config || saving}>Guardar</button>
  {/snippet}
</Modal>

<style>
  fieldset {
    margin: 0 0 18px;
    padding: 0;
    border: 0;
  }

  legend {
    margin-bottom: 8px;
    padding: 0;
    font-size: 1.1rem;
    font-weight: 700;
  }

  .grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    align-items: end;
    gap: 10px 14px;
  }

  .below {
    margin-top: 10px;
  }

  .three {
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }

  label {
    display: grid;
    gap: 4px;
    font-size: 0.95rem;
  }

  .window {
    margin: 12px 0 4px;
    font-weight: 600;
  }

  .problem {
    flex: 1;
    color: var(--bad);
    font-weight: 600;
  }
</style>
