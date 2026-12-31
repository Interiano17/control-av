<script lang="ts">
  import { errorText } from "../lib/app-state.svelte";
  import { commands, type Config, type Display, type WindowInfo } from "../lib/bindings";
  import { windowRoles } from "../lib/texts";
  import DisplayMap from "./DisplayMap.svelte";
  import Modal from "./Modal.svelte";
  import WindowPicker from "./WindowPicker.svelte";

  let { trial, onclose }: { trial: boolean; onclose: () => void } = $props();

  let config = $state<Config | null>(null);
  let scenes = $state.raw<string[]>([]);
  /** Sources of the scene of the projector. */
  let sources = $state.raw<string[]>([]);
  let sceneProblem = $state<string | null>(null);
  let sourceProblem = $state<string | null>(null);
  let displays = $state.raw<Display[] | null>(null);
  let displayProblem = $state<string | null>(null);
  let windows = $state.raw<WindowInfo[]>([]);
  let windowProblem = $state<string | null>(null);
  let problem = $state<string | null>(null);
  let saving = $state(false);

  const zoomTexts = [
    ["moreOptions", "Menú de cada participante (va antes del nombre)"],
    ["meMarker", "Marca de esta laptop"],
    ["videoOn", "Cámara encendida"],
    ["videoOff", "Cámara apagada"],
    ["stopVideo", "Botón para detener el vídeo"],
    ["spotlight", "Destacar (cuando nadie está destacado)"],
    ["replaceSpotlight", "Reemplazar destacado"],
    ["addSpotlight", "Añadir destacado"],
    ["removeSpotlight", "Quitar destacado"],
    ["menuClass", "Clase de la ventana del menú"],
  ] as const;
  const zoomAccesses = [
    ["msaa", "MSAA"],
    ["uiAutomation", "UI Automation"],
  ] as const;
  const menuCloses = [
    ["closeWindow", "Cerrar la ventana del menú"],
    ["invoke", "Presionar otra vez el botón del menú"],
    ["collapse", "Contraer el botón del menú"],
  ] as const;
  const projectorSources = [
    ["jwLibrary", "Fuente de JW Library"],
    ["speaker", "Fuente del discursante"],
    ["assignment", "Fuente de la asignación"],
  ] as const;
  const projectorFields = [
    ["title", "Título (basta una parte)"],
    ["process", "Programa"],
    ["className", "Clase"],
  ] as const;
  const shortcutFields = [
    ["putSpeaker", "Poner discursante en las teles"],
    ["showImage", "Mostrar imagen"],
    ["hideImage", "Quitar imagen"],
    ["startAssignment", "Iniciar asignación"],
    ["endAssignment", "Terminar asignación"],
    ["restore", "Restaurar"],
  ] as const;

  async function readDisplays() {
    displayProblem = null;
    try {
      displays = await commands.listDisplays();
    } catch (error) {
      displayProblem = errorText(error);
    }
  }

  async function readWindows() {
    windowProblem = null;
    try {
      windows = await commands.listWindows();
    } catch (error) {
      windowProblem = errorText(error);
    }
  }

  async function readScenes() {
    sceneProblem = null;
    try {
      scenes = await commands.listScenes();
    } catch (error) {
      sceneProblem = errorText(error);
    }
  }

  async function readSources() {
    const scene = config?.obs.projectorScene.trim();
    sourceProblem = null;
    try {
      sources = scene ? await commands.listSceneSources(scene) : [];
    } catch (error) {
      // The ones on the list may be of another scene.
      sources = [];
      sourceProblem = errorText(error);
    }
  }

  async function load() {
    try {
      config = await commands.getConfig();
      await Promise.all([readDisplays(), readWindows()]);
      await readScenes();
      await readSources();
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
        {#if displays}<DisplayMap {displays} bind:config={config.displays} />{/if}
        <div class="grid below">
          <label>
            Cuántas pantallas debe haber
            <input type="number" min="1" max="16" required bind:value={config.displays.expectedCount} />
          </label>
          <button type="button" onclick={readDisplays}>Volver a leer las pantallas</button>
        </div>
      </fieldset>

      <fieldset>
        <legend>Timer</legend>
        <p class="muted">
          La app nunca toca la pantalla ni el programa del timer. Hasta saber cuáles son, no mueve ninguna ventana. La
          pantalla se elige arriba.
        </p>
        <div class="grid">
          <label>Programa del timer<input bind:value={config.timer.program} /></label>
          <WindowPicker
            label="Elegir el programa del timer"
            {windows}
            onpick={(pattern) => config && (config.timer.program = pattern.process)}
          />
        </div>
        {#if trial}
          <label class="check">
            <input type="checkbox" bind:checked={config.timer.absent} />
            Este equipo no tiene timer (solo en la versión de pruebas)
          </label>
        {/if}
      </fieldset>

      <fieldset>
        <legend>OBS</legend>
        {#if sceneProblem}
          <p class="problem" role="alert">No se pudieron leer las escenas de OBS. {sceneProblem}</p>
        {/if}
        {#if scenes.length === 0}
          <p class="muted">
            Para elegir las escenas de una lista, abre OBS, guarda aquí los datos de conexión y vuelve a entrar.
          </p>
        {/if}
        <datalist id="scenes">
          {#each scenes as scene (scene)}<option value={scene}></option>{/each}
        </datalist>
        <datalist id="projector-sources">
          {#each sources as source (source)}<option value={source}></option>{/each}
        </datalist>
        <div class="grid">
          <label>
            Escena del proyector (la que se ve en las teles)
            <input list="scenes" bind:value={config.obs.projectorScene} onchange={readSources} />
          </label>
          <label>
            Escena con la imagen (la que va a Zoom)
            <input list="scenes" bind:value={config.obs.imageScene} />
          </label>
          <label>Escena de la cámara<input list="scenes" bind:value={config.obs.webcamScene} /></label>
        </div>
        {#if sourceProblem && sourceProblem !== sceneProblem}
          <p class="problem hint" role="alert">No se pudieron leer las fuentes de esa escena. {sourceProblem}</p>
        {/if}
        <p class="muted hint">
          Las fuentes son las de la escena del proyector. La app muestra una y oculta las demás. Si la asignación se ve
          en la segunda ventana de Zoom, su fuente puede ser la misma que la del discursante.
        </p>
        <div class="grid">
          {#each projectorSources as [key, label] (key)}
            <label>{label}<input list="projector-sources" bind:value={config.obs.sources[key]} /></label>
          {/each}
        </div>
        <div class="grid below">
          <label>Dirección<input bind:value={config.obs.host} /></label>
          <label>Puerto<input type="number" min="1" max="65535" required bind:value={config.obs.port} /></label>
          <label>Contraseña<input type="password" autocomplete="off" bind:value={config.obs.password} /></label>
        </div>
      </fieldset>

      <fieldset>
        <legend>Zoom</legend>
        <label>
          Ventana de Zoom que usa la fuente de las asignaciones
          <select bind:value={config.zoom.assignmentWindow} aria-describedby="assignment-window-help">
            <option value="main">Ventana principal</option>
            <option value="second">Segunda ventana</option>
          </select>
        </label>
        <p id="assignment-window-help" class="muted hint">
          Debe coincidir con la fuente de OBS, que decide lo que se ve en las teles. La app usa este dato para revisar la
          ventana correcta.
        </p>
        <div class="grid">
          {#each zoomTexts as [key, label] (key)}
            <label>Texto: {label}<input bind:value={config.zoom[key]} /></label>
          {/each}
          <label>
            Cómo leer el panel de participantes
            <select bind:value={config.zoom.panelReading}>
              {#each zoomAccesses as [value, label] (value)}<option {value}>{label}</option>{/each}
            </select>
          </label>
          <label>
            Cómo abrir el menú de un participante
            <select bind:value={config.zoom.menuOpen}>
              {#each zoomAccesses as [value, label] (value)}<option {value}>{label}</option>{/each}
            </select>
          </label>
          <label>
            Cómo cerrar el menú sin elegir nada
            <select bind:value={config.zoom.menuClose}>
              {#each menuCloses as [value, label] (value)}<option {value}>{label}</option>{/each}
            </select>
          </label>
        </div>
        <p class="muted">
          Las opciones del menú se eligen por su texto completo y exacto, como lo escribe Zoom. Nunca escribas solo «Quitar»:
          en Zoom esa opción saca a la persona de la reunión.
        </p>
      </fieldset>

      <fieldset>
        <legend>Cómo reconocer cada ventana</legend>
        <p class="muted">
          Abre cada ventana y elígela de la lista. Si una parte del título cambia cada vez, bórrala: basta con una parte
          del título o de la clase, pero el programa debe ser el mismo. Lo que quede vacío no se revisa.
        </p>
        {#if windowProblem}<p class="problem" role="alert">{windowProblem}</p>{/if}
        <button type="button" onclick={readWindows}>Volver a leer las ventanas</button>
        {#each windowRoles as [key, label] (key)}
          <p class="window">{label}</p>
          <WindowPicker
            label="Elegir: {label}"
            {windows}
            onpick={(pattern) => config && (config.windows[key] = { ...pattern })}
          />
          <div class="grid three">
            {#if key === "zoomMain"}
              <label>Clase de su barra<input bind:value={config.windows.zoomToolbarClass} /></label>
            {:else if key === "zoomSecond"}
              <label>Título que le pone la app<input bind:value={config.windows.zoomSecondTitle} /></label>
            {:else if key === "jwMedia"}
              <label>Título que le pone la app en las teles<input bind:value={config.windows.jwMediaTitle} /></label>
            {:else}
              <label>Título<input bind:value={config.windows[key].title} /></label>
            {/if}
            <label>Programa<input bind:value={config.windows[key].process} /></label>
            <label>Clase<input bind:value={config.windows[key].className} /></label>
          </div>
          {#if key === "zoomSecond"}
            <p class="muted hint">
              Las dos ventanas de la reunión son iguales, así que en ambas listas sirve cualquiera de las dos. La app
              sabe que la principal es la que tiene la barra de Zoom, y a la otra le pone este título para que OBS la
              distinga.
            </p>
          {:else if key === "jwMedia"}
            <p class="muted hint">
              Las dos ventanas de JW Library son iguales, así que en la lista sirve cualquiera de las dos. La app toma
              como multimedia la única que está en la pantalla de las teles, con la principal en otra pantalla, y le
              pone este título. En OBS, elige ese título en todas las fuentes que capturan JW Library.
            </p>
          {/if}
        {/each}
        <p class="window">Proyector de OBS</p>
        <WindowPicker
          label="Elegir: Proyector de OBS"
          {windows}
          onpick={(pattern) => config && (config.windows.obsProjector = { ...pattern })}
        />
        <div class="grid three">
          {#each projectorFields as [key, label] (key)}
            <label>{label}<input bind:value={config.windows.obsProjector[key]} /></label>
          {/each}
        </div>
        <p class="muted hint">
          La app solo cierra una ventana de este programa, con este título, que llene la pantalla de las teles. Del
          título basta «Proyector», porque OBS le añade el nombre de la escena de dos formas distintas.
        </p>
      </fieldset>

      {#if trial}
        <fieldset>
          <legend>Teclas rápidas</legend>
          <p class="muted">
            Funcionan aunque estés en otro programa. Por eso, mientras esta app esté abierta, esas teclas dejan de
            funcionar en los demás programas. Si necesitas alguna, usa una combinación, por ejemplo Ctrl+F1. Lo que
            quede vacío no tiene tecla.
          </p>
          <div class="grid">
            {#each shortcutFields as [key, label] (key)}
              <label>{label}<input bind:value={config.shortcuts[key]} /></label>
            {/each}
          </div>
        </fieldset>
      {/if}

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
          <label>
            Extra para buscar a alguien en la lista de Zoom
            <input type="number" min="1" max="120" required bind:value={config.timing.searchSeconds} />
          </label>
          <label>
            Para que Zoom responda cada vez que se lee
            <input type="number" min="2" max="30" required bind:value={config.timing.zoomReadSeconds} />
          </label>
          <label>
            Para que Zoom abra o cierre un menú
            <input type="number" min="1" max="15" required bind:value={config.timing.menuWaitSeconds} />
          </label>
        </div>
      </fieldset>

      <fieldset>
        <legend>Pausas en Zoom, en milisegundos</legend>
        <p class="muted">
          Si la app va muy rápido, Zoom puede ignorar un destacado. Si eso pasa, sube estos números. 1000 es un segundo.
        </p>
        <div class="grid">
          <label>
            Antes de elegir en el menú
            <input type="number" min="0" max="2000" required bind:value={config.timing.menuPauseMs} />
          </label>
          <label>
            Antes de añadir a la segunda persona
            <input type="number" min="0" max="15000" required bind:value={config.timing.spotlightPauseMs} />
          </label>
          <label>
            Después de mover la lista de participantes
            <input type="number" min="0" max="2000" required bind:value={config.timing.listPauseMs} />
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

  .muted {
    margin-bottom: 8px;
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
    margin-top: 6px;
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }

  label {
    display: grid;
    gap: 4px;
    font-size: 0.95rem;
  }

  .check {
    display: flex;
    align-items: center;
    margin-top: 10px;
  }

  .hint {
    margin-top: 6px;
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
