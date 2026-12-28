<script lang="ts">
  import { errorText } from "../lib/app-state.svelte";
  import { commands } from "../lib/bindings";
  import Modal from "./Modal.svelte";

  let { onclose }: { onclose: () => void } = $props();

  let report = $state<string | null>(null);
  let problem = $state<string | null>(null);
  let copied = $state(false);
  let box = $state<HTMLTextAreaElement>();

  async function load() {
    try {
      report = await commands.getReport();
    } catch (error) {
      problem = errorText(error);
    }
  }

  async function copy() {
    if (report === null) return;
    copied = false;
    problem = null;
    try {
      await navigator.clipboard.writeText(report);
      copied = true;
    } catch {
      box?.focus();
      box?.select();
      problem = "No se pudo copiar. El texto quedó seleccionado: pulsa Ctrl+C.";
    }
  }

  void load();
</script>

<Modal title="Informe" {onclose}>
  <p class="intro">Los nombres que la app conoce se cambiaron. Revisa el texto antes de enviarlo.</p>
  {#if report !== null}
    <textarea bind:this={box} readonly rows="18" aria-label="Texto del informe" value={report}></textarea>
  {:else if !problem}
    <p>Cargando…</p>
  {/if}

  {#snippet actions()}
    {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
    <p class="copied" role="status">{copied ? "Copiado." : ""}</p>
    <button type="button" onclick={onclose}>Cerrar</button>
    <button type="button" class="primary" disabled={report === null} onclick={copy}>Copiar</button>
  {/snippet}
</Modal>

<style>
  .intro {
    margin-bottom: 10px;
    font-weight: 600;
  }

  textarea {
    display: block;
    width: 100%;
    padding: 10px 12px;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    background: var(--sunken);
    color: inherit;
    font: 0.9rem/1.45 "Cascadia Mono", Consolas, monospace;
    resize: vertical;
  }

  .problem {
    flex: 1;
    color: var(--bad);
    font-weight: 600;
  }

  .copied {
    color: var(--ok);
    font-weight: 600;
  }
</style>
