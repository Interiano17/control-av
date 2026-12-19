<script lang="ts">
  import type { App } from "../lib/app-state.svelte";
  import type { UpdateOffer } from "../lib/bindings";

  let { app, update }: { app: App; update: UpdateOffer } = $props();
</script>

<section aria-label="Actualización">
  <div class="text" role="status">
    {#if update.stage === "available"}
      <strong>Hay una versión nueva de la app: {update.version}</strong>
      <p>
        {update.blocked ?? "Al instalarla, la app se cierra y se vuelve a abrir. No la instales durante una reunión."}
      </p>
    {:else if update.stage === "downloading"}
      <strong>Descargando la versión {update.version}…</strong>
      <p>Puedes seguir usando la app. Se instalará al terminar la descarga, si todo sigue normal.</p>
    {:else}
      <strong>Instalando la versión {update.version}…</strong>
      <p>La app se cerrará y se volverá a abrir sola.</p>
    {/if}
  </div>
  {#if update.stage === "available"}
    <button onclick={app.dismissUpdate}>Ahora no</button>
    <button class="primary" disabled={!!update.blocked} onclick={app.installUpdate}>Instalar</button>
  {/if}
</section>

<style>
  section {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px;
    padding: 10px 14px;
    border: 1px solid var(--action);
    border-radius: var(--radius);
    background: var(--surface);
  }

  .text {
    flex: 1 1 320px;
  }
</style>
