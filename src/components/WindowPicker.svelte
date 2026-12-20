<script lang="ts">
  import type { WindowInfo, WindowPattern } from "../lib/bindings";

  interface Props {
    label: string;
    windows: WindowInfo[];
    onpick: (pattern: WindowPattern) => void;
  }

  let { label, windows, onpick }: Props = $props();

  function describe({ pattern, display, minimized, alwaysOnTop }: WindowInfo): string {
    const notes = [
      pattern.process || "programa desconocido",
      minimized ? "minimizada" : display === null || display === undefined ? null : `pantalla ${display}`,
      alwaysOnTop ? "siempre encima" : null,
    ];
    return `${pattern.title} (${notes.filter(Boolean).join(", ")})`;
  }

  function pick(event: Event & { currentTarget: HTMLSelectElement }) {
    const chosen = windows[Number(event.currentTarget.value)];
    if (chosen) onpick(chosen.pattern);
    // It is only a shortcut to fill the fields, so it never stays on an old choice.
    event.currentTarget.value = "";
  }
</script>

<select aria-label={label} onchange={pick}>
  <option value="">{windows.length > 0 ? "Elegir de las ventanas abiertas…" : "No se ven ventanas abiertas"}</option>
  {#each windows as window, index (index)}<option value={String(index)}>{describe(window)}</option>{/each}
</select>
