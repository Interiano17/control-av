<script lang="ts">
  import type { Slot } from "../lib/bindings";

  interface Props {
    slot: Slot;
    /** Still preparing, so the camera status matters. */
    waiting: boolean;
    /** On the TVs now, so it matters if the person leaves. */
    live: boolean;
    onchoose: (id: string) => void;
  }

  let { slot, waiting, live, onchoose }: Props = $props();

  const status = $derived(slot.status);
  const ready = $derived(status.kind === "ready");
  // The message already says who is gone.
  const shown = $derived("participant" in status && status.kind !== "chosenGone" ? status.participant.name : slot.name);
  const candidates = $derived("candidates" in status ? status.candidates : []);
  const lost = $derived(live && (status.kind === "cameraOff" || status.kind === "notFound"));
  const liveMessage = $derived.by(() => {
    switch (status.kind) {
      case "ready":
        return "Cámara encendida";
      case "cameraOff":
        return "Apagó la cámara.";
      case "notFound":
        return "Ya no aparece en Zoom con ese nombre.";
      case "outOfSight":
        return "La app no ve a esta persona en la lista de Zoom. Va a buscar otra vez.";
      case "doubt":
        return `La app no puede comprobar su cámara. ${status.reason}`;
      default:
        return "";
    }
  });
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
      case "chosenGone": {
        const instead = candidates.length > 0 ? "elige a otra persona:" : "cancela y cambia el nombre.";
        return `${status.participant.name} ya no aparece en la reunión. Espera a que vuelva, o ${instead}`;
      }
      case "doubt":
        return `${status.reason} La app no puede destacar a esta persona.`;
    }
  });
</script>

<li class={{ ready, lost }}>
  <span class="mark" aria-hidden="true">{ready ? "✓" : lost ? "✕" : "•"}</span>
  <div>
    <strong>{shown}</strong>
    {#if waiting}
      <p>{message}</p>
      {#if candidates.length > 0}
        <div class="choices">
          {#each candidates as candidate (candidate.id)}
            <button onclick={() => onchoose(candidate.id)}>{candidate.name}</button>
          {/each}
        </div>
      {/if}
    {:else if live}
      <p>{liveMessage}</p>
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

  li.lost {
    background: var(--bad-bg);
  }

  .mark {
    color: var(--muted);
    font-weight: 700;
  }

  .ready .mark,
  .ready p {
    color: var(--ok);
  }

  .lost .mark,
  .lost p {
    color: var(--bad);
  }

  .choices {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 8px;
  }
</style>
