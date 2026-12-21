<script lang="ts">
  import type { App } from "../lib/app-state.svelte";
  import Modal from "./Modal.svelte";

  let { app }: { app: App } = $props();
</script>

<!-- Closing the dialog with Esc is the same as "Cancelar". -->
<Modal title="Cerrar la app" onclose={() => app.answerClose("cancel")}>
  <p class="question">¿Cerrar el proyector y dejar JW Library en las teles?</p>
  <p class="muted">El proyector de OBS sigue abierto en las teles. Si lo dejas, se queda abierto después de cerrar la app.</p>
  {#snippet actions()}
    <button onclick={() => app.answerClose("cancel")}>Cancelar</button>
    <button onclick={() => app.answerClose("leaveOpen")}>No, dejarlo abierto</button>
    <button class="primary" onclick={() => app.answerClose("endZoom")}>Sí, cerrar el proyector</button>
  {/snippet}
</Modal>

<style>
  .question {
    margin-bottom: 8px;
    font-size: 1.15rem;
    font-weight: 600;
  }
</style>
