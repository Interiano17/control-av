<script lang="ts">
  import type { Slot } from "../lib/bindings";

  interface Props {
    slot: Slot;
    /** Still preparing, so the camera status matters. */
    waiting: boolean;
    onchoose: (id: string) => void;
  }

  let { slot, waiting, onchoose }: Props = $props();

  const status = $derived(slot.status);
  const ready = $derived(status.kind === "ready");
  const shown = $derived("participant" in status ? status.participant.name : slot.name);
  const message = $derived.by(() => {
    switch (status.kind) {
      case "ready":
        return "Cámara encendida";
      case "cameraOff":
        return "Cámara apagada. Pídele que la encienda.";
      case "searching":
        return "Buscando en la lista de Zoom…";
      case "notFound":
        return "No está en la reunión con ese nombre.";
      case "outOfSight":
        return "La app no lo ha visto en la lista de Zoom. Va a buscar otra vez. Revisa también el nombre.";
      case "sameAsOther":
        return "Es la misma persona que arriba. Revisa los nombres.";
      case "ambiguous":
        return "¿Quién es? Elige a la persona correcta:";
      case "doubt":
        return `${status.reason} La app no puede destacar a esta persona.`;
    }
  });
</script>

<li class={{ ready }}>
  <span class="mark" aria-hidden="true">{ready ? "✓" : "•"}</span>
  <div>
    <strong>{shown}</strong>
    {#if waiting}
      <p>{message}</p>
      {#if status.kind === "ambiguous"}
        <div class="choices">
          {#each status.candidates as candidate (candidate.id)}
            <button onclick={() => onchoose(candidate.id)}>{candidate.name}</button>
          {/each}
        </div>
      {/if}
    {/if}
  </div>
</li>

<style>
  li {
    display: flex;
    gap: 10px;
    padding: 10px 12px;
    border-radius: var(--radius);
    background: var(--sunken);
  }

  li.ready {
    background: var(--ok-bg);
  }

  .mark {
    color: var(--muted);
    font-weight: 700;
  }

  .ready .mark,
  .ready p {
    color: var(--ok);
  }

  .choices {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 8px;
  }
</style>
