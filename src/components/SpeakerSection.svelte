<script lang="ts">
  import type { App } from "../lib/app-state.svelte";
  import ActionButton from "./ActionButton.svelte";

  let { app }: { app: App } = $props();
</script>

<section aria-labelledby="speaker-title">
  <h2 id="speaker-title">Discursante por Zoom</h2>
  <ActionButton {app} action="putSpeaker">Poner discursante en las teles</ActionButton>
  <p class="muted">Antes de mostrar una imagen, elígela en JW Library.</p>
  <div class="pair">
    <ActionButton {app} action="showImage" big>Mostrar imagen</ActionButton>
    <ActionButton {app} action="hideImage" big>Quitar imagen</ActionButton>
  </div>
  <ActionButton {app} action="endSpeech" plain>Terminar discurso</ActionButton>
</section>

<style>
  section {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 16px;
    border: 1px solid var(--line);
    border-radius: 14px;
    background: var(--surface);
  }

  .pair {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 10px;
  }
</style>
