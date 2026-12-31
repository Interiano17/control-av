<script lang="ts">
  import { errorText } from "../lib/app-state.svelte";
  import { commands, type Config } from "../lib/bindings";

  /** What was read only fills the form: it is saved like any other change. */
  let { onimport }: { onimport: (config: Config) => void } = $props();

  let done = $state<string[]>([]);
  let problem = $state<string | null>(null);
  let picker = $state<HTMLInputElement>();

  async function exportConfig() {
    done = [];
    problem = null;
    try {
      done = [`Configuración exportada en ${await commands.exportConfig()}`];
    } catch (error) {
      problem = errorText(error);
    }
  }

  async function importConfig(event: Event & { currentTarget: HTMLInputElement }) {
    const input = event.currentTarget;
    const file = input.files?.[0];
    if (!file) return;
    done = [];
    problem = null;
    try {
      const { config, notes } = await commands.readBackup(await file.text());
      onimport(config);
      done = [`Se cargó ${file.name}. Todavía no se guarda: revisa los datos y presiona Guardar.`, ...notes];
    } catch (error) {
      problem = errorText(error);
    } finally {
      // Otherwise choosing the same file again would do nothing.
      input.value = "";
    }
  }
</script>

<fieldset>
  <legend>Respaldo</legend>
  <p class="muted">
    Exportar guarda una copia en la carpeta de descargas, con lo último que guardaste y sin la contraseña de OBS.
    Importar reemplaza lo que ves en esta ventana, pero nada cambia en la app hasta que presiones Guardar.
  </p>
  <div class="grid">
    <button type="button" onclick={exportConfig}>Exportar configuración</button>
    <!-- The field for files has its own texts, in the language of the browser. -->
    <button type="button" onclick={() => picker?.click()}>Importar configuración</button>
    <input
      bind:this={picker}
      type="file"
      accept=".json"
      hidden
      aria-label="Archivo para importar"
      onchange={importConfig}
    />
  </div>
  <div role="status">
    {#each done as line (line)}<p class="done">{line}</p>{/each}
  </div>
  {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
</fieldset>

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
    gap: 10px 14px;
  }

  .done,
  .problem {
    margin-top: 6px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }

  .problem {
    color: var(--bad);
  }
</style>
