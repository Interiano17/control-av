<script lang="ts">
  import type { Snippet } from "svelte";

  interface Props {
    title: string;
    onclose: () => void;
    /** Instead of closing with Esc. */
    onescape?: () => void;
    children: Snippet;
    actions: Snippet;
  }

  let { title, onclose, onescape, children, actions }: Props = $props();

  const open = (dialog: HTMLDialogElement) => dialog.showModal();

  function onkeydown(event: KeyboardEvent) {
    // The browser only lets `cancel` be stopped once in a row, so a second Esc would close it.
    if (event.key === "Escape" && onescape && !event.defaultPrevented) {
      event.preventDefault();
      onescape();
    }
  }

  function oncancel(event: Event) {
    // Choosing no file in a field also sends `cancel`, and it gets here.
    if (event.target === event.currentTarget && onescape) {
      event.preventDefault();
      onescape();
    }
  }
</script>

<dialog {@attach open} {onclose} {onkeydown} {oncancel} aria-label={title}>
  <div class="frame">
    <h2>{title}</h2>
    <div class="body">{@render children()}</div>
    <div class="actions">{@render actions()}</div>
  </div>
</dialog>

<style>
  .frame {
    display: grid;
    grid-template-rows: auto minmax(0, 1fr) auto;
    max-height: calc(100vh - 34px);
  }

  h2,
  .actions {
    padding: 14px 20px;
  }

  .body {
    padding: 4px 20px 16px;
    overflow-y: auto;
  }

  .actions {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 10px;
    border-top: 1px solid var(--line);
  }
</style>
