<script lang="ts">
  import { onMount } from "svelte";
  import ActionLog from "./components/ActionLog.svelte";
  import AssignmentSection from "./components/AssignmentSection.svelte";
  import CloseQuestion from "./components/CloseQuestion.svelte";
  import ErrorPanel from "./components/ErrorPanel.svelte";
  import InterruptedPanel from "./components/InterruptedPanel.svelte";
  import SettingsDialog from "./components/SettingsDialog.svelte";
  import SimulatorPanel from "./components/SimulatorPanel.svelte";
  import SpeakerSection from "./components/SpeakerSection.svelte";
  import StatusBar from "./components/StatusBar.svelte";
  import SystemCheck from "./components/SystemCheck.svelte";
  import UpdateNotice from "./components/UpdateNotice.svelte";
  import WindowTests from "./components/WindowTests.svelte";
  import ZoomTests from "./components/ZoomTests.svelte";
  import ZoomTask from "./components/ZoomTask.svelte";
  import { createApp, errorText } from "./lib/app-state.svelte";

  const app = createApp();
  let checking = $state(false);
  let configuring = $state(false);

  onMount(() => {
    let closed = false;
    let stop: (() => void) | undefined;
    app.start().then(
      (stopListening) => (closed ? stopListening() : (stop = stopListening)),
      (error) => (app.notice = errorText(error)),
    );
    return () => {
      closed = true;
      stop?.();
    };
  });

  const snapshot = $derived(app.snapshot);
</script>

<div class="app">
  {#if snapshot}
    <StatusBar {snapshot} />
  {/if}

  <main>
    {#if app.notice}
      <div class="notice bad" role="alert">
        <span>{app.notice}</span>
        <button onclick={() => (app.notice = null)}>Cerrar aviso</button>
      </div>
    {/if}
    {#if snapshot?.closing}
      <div class="notice" role="status">La app se cerrará al terminar esta acción.</div>
    {/if}
    {#if snapshot?.warning}
      <div class="notice" role="status">{snapshot.warning}</div>
    {/if}

    {#if snapshot?.automaticProblem}
      <div class="notice bad" role="alert">{snapshot.automaticProblem}</div>
    {/if}

    {#if snapshot?.zoomTitleProblem}
      <div class="notice bad" role="alert">
        No se pudo poner el título a la segunda ventana de Zoom. {snapshot.zoomTitleProblem}
      </div>
    {/if}

    {#if snapshot?.jwTitleProblem}
      <div class="notice bad" role="alert">
        No se pudo poner el título a la ventana multimedia de JW Library. {snapshot.jwTitleProblem}
      </div>
    {/if}

    {#if snapshot?.tvProblem}
      <div class="notice bad" role="alert">
        <span>{snapshot.tvProblem.text}</span>
        {#if snapshot.tvProblem.canOpenProjector}
          <button disabled={!!snapshot.running} onclick={app.openProjector}>Abrir proyector</button>
        {/if}
      </div>
    {/if}

    {#if snapshot?.sessionProblem}
      <div class="notice bad" role="alert">
        Los botones funcionan igual. {snapshot.sessionProblem}
      </div>
    {/if}

    {#if snapshot}
      {#if snapshot.update}
        <UpdateNotice {app} update={snapshot.update} />
      {/if}
      {#if snapshot.state.kind === "error"}
        <ErrorPanel {app} error={snapshot.state} />
      {:else if snapshot.state.kind === "interrupted"}
        <InterruptedPanel {app} session={snapshot.state.session ?? null} />
      {/if}
      {#if snapshot.zoomTask}
        <ZoomTask {app} task={snapshot.zoomTask} />
      {/if}
      <div class="sections">
        <SpeakerSection {app} />
        <AssignmentSection {app} {snapshot} />
      </div>
      <ActionLog entries={snapshot.log} />
      {#if snapshot.trial}
        <WindowTests {snapshot} />
        <ZoomTests {snapshot} />
      {/if}
      {#if app.simulator}
        <SimulatorPanel {app} simulator={app.simulator} sources={snapshot.sources} />
      {/if}
    {:else if !app.notice}
      <p class="muted">Abriendo…</p>
    {/if}
  </main>

  <footer>
    <button disabled={!snapshot?.canCheck} onclick={() => (checking = true)}>Revisar sistema</button>
    <button onclick={() => (configuring = true)}>Configuración</button>
    <span class="hint muted">¿Te perdiste? Restaurar deja JW Library en las teles.</span>
    <button class="restore" disabled={!app.can("restore")} onclick={() => app.run("restore")}>
      Restaurar{app.keyHint("restore")}
    </button>
    <button class="restore" disabled={!app.can("endZoom")} onclick={() => app.run("endZoom")}>Terminar con Zoom</button>
  </footer>
</div>

{#if checking}
  <SystemCheck {app} onclose={() => (checking = false)} />
{/if}
{#if snapshot?.closeQuestion}
  <CloseQuestion {app} />
{/if}
{#if configuring}
  <SettingsDialog trial={snapshot?.trial ?? false} onclose={() => (configuring = false)} />
{/if}

<style>
  .app {
    display: grid;
    grid-template-rows: auto minmax(0, 1fr) auto;
    height: 100%;
  }

  main {
    display: flex;
    flex-direction: column;
    gap: 14px;
    grid-row: 2;
    padding: 16px 20px;
    overflow-y: auto;
  }

  main > :global(*) {
    flex: none;
  }

  .sections {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 14px;
  }

  .notice {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 10px 14px;
    border-radius: var(--radius);
    background: var(--warn-bg);
    color: var(--warn-ink);
    font-weight: 600;
  }

  .notice.bad {
    background: var(--bad-bg);
    color: var(--bad);
  }

  footer {
    display: flex;
    grid-row: 3;
    align-items: center;
    gap: 10px;
    padding: 12px 20px;
    border-top: 1px solid var(--line);
    background: var(--surface);
  }

  .hint {
    flex: 1;
    text-align: right;
  }

  .restore {
    min-width: 160px;
    border-width: 2px;
  }
</style>
