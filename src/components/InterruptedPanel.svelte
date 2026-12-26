<script lang="ts">
  import type { App } from "../lib/app-state.svelte";
  import type { Session } from "../lib/bindings";
  import { dateAndTime, interruptedTitles } from "../lib/texts";
  import ActionButton from "./ActionButton.svelte";

  interface Props {
    app: App;
    /** `null` when the app could not read what it was doing. */
    session: Session | null;
  }

  let { app, session }: Props = $props();

  const people = $derived(session?.people.map((person) => person.name).join(" y "));
</script>

<section role="alert">
  <div>
    <h2>{interruptedTitles[session?.during ?? "idle"]}{people ? ` con ${people}` : ""}</h2>
    {#if session}
      <p class="muted">Lo último que hizo la app: {dateAndTime(session.since)}</p>
    {/if}
  </div>
  <p>
    Si todavía está en curso, espera a que termine. Después pulsa <strong>Restaurar</strong>: deja JW Library en las
    teles y quita los destacados que puso la app.
  </p>
  {#if !session}
    <p><strong>La app no pudo leer a quién destacó.</strong> Al terminar, revisa en Zoom que nadie siga destacado.</p>
  {/if}
  <div class="actions">
    <ActionButton {app} action="restore">Restaurar</ActionButton>
    <ActionButton {app} action="endZoom" plain>Terminar con Zoom</ActionButton>
  </div>
  <div class="actions">
    <ActionButton {app} action="confirmNormal" plain>Ya está todo normal</ActionButton>
    <p class="muted">Solo si ya lo arreglaste a mano, o si esto fue en otra reunión. La app no cambia nada.</p>
  </div>
</section>

<style>
  section {
    display: grid;
    gap: 12px;
    padding: 16px;
    border: 2px solid var(--bad);
    border-radius: 14px;
    background: var(--surface);
  }

  h2 {
    color: var(--bad);
    overflow-wrap: anywhere;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 14px;
  }

  .actions p {
    flex: 1 1 280px;
  }
</style>
