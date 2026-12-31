<script lang="ts">
  import type { Snippet } from "svelte";
  import type { App } from "../lib/app-state.svelte";
  import type { Action } from "../lib/bindings";

  interface Props {
    app: App;
    action: Action;
    big?: boolean;
    plain?: boolean;
    children: Snippet;
  }

  let { app, action, big = false, plain = false, children }: Props = $props();
</script>

<button class={{ big, primary: !plain }} disabled={!app.can(action)} onclick={() => app.run(action)}>
  {@render children()}{app.keyHint(action)}
</button>
