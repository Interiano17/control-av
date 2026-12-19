<script lang="ts">
  import type { Display, DisplayConfig, DisplayList } from "../lib/bindings";

  let { list, config = $bindable() }: { list: DisplayList; config: DisplayConfig } = $props();

  const roles = [
    ["tv", "Teles"],
    ["timer", "Timer (no se toca)"],
    ["app", "Esta app (laptop)"],
    ["operator", "Monitor del equipo AV"],
  ] as const;

  const bounds = $derived.by(() => {
    const left = Math.min(...list.displays.map((display) => display.x));
    const top = Math.min(...list.displays.map((display) => display.y));
    return {
      left,
      top,
      width: Math.max(...list.displays.map((display) => display.x + display.width)) - left,
      height: Math.max(...list.displays.map((display) => display.y + display.height)) - top,
    };
  });
  const share = (part: number, whole: number) => `${(100 * part) / whole}%`;
  const size = ({ width, height }: Display) => `${width} × ${height}`;
  const unplugged = (id: string) => id !== "" && !list.displays.some((display) => display.id === id);
  const uses = (display: Display) =>
    list.selectable && display.id ? roles.filter(([role]) => config.monitors[role] === display.id) : [];
</script>

<p class="muted">
  Compara este mapa con el de Windows, en Configuración → Sistema → Pantalla. Guíate por la posición: el número que
  muestra Windows puede ser otro.
</p>

{#if list.displays.length > 0}
  <ul
    class="map"
    style:aspect-ratio="{bounds.width} / {bounds.height}"
    style:width="min(100%, {(220 * bounds.width) / bounds.height}px)"
    aria-label="Mapa de pantallas"
  >
    {#each list.displays as display, index (index)}
      <li
        style:left={share(display.x - bounds.left, bounds.width)}
        style:top={share(display.y - bounds.top, bounds.height)}
        style:width={share(display.width, bounds.width)}
        style:height={share(display.height, bounds.height)}
      >
        <strong>{display.index}</strong>
        {#each uses(display) as [role, label] (role)}<span>{label}</span>{/each}
      </li>
    {/each}
  </ul>
  <table>
    <thead><tr><th>N.º</th><th>Monitor</th><th>Tamaño</th><th>Posición</th></tr></thead>
    <tbody>
      {#each list.displays as display, index (index)}
        <tr>
          <td>{display.index}</td>
          <td>
            {display.name || "Sin nombre"}{display.primary ? " (principal)" : ""}
            <small class="muted">{display.id || "Windows no la identifica, así que no se puede elegir."}</small>
          </td>
          <td>{size(display)}</td>
          <td>{display.x}, {display.y}</td>
        </tr>
      {/each}
    </tbody>
  </table>
{/if}

{#if list.selectable}
  <div class="grid">
    {#each roles as [role, label] (role)}
      <label>
        {label}
        <select bind:value={config.monitors[role]}>
          <option value="">Sin elegir</option>
          {#if unplugged(config.monitors[role])}
            <option value={config.monitors[role]}>No conectada (era la {config[role]})</option>
          {/if}
          {#each list.displays.filter((display) => display.id) as display (display.id)}
            <option value={display.id}>{display.index}: {display.name || "Sin nombre"} ({size(display)})</option>
          {/each}
        </select>
      </label>
    {/each}
  </div>
{:else}
  <p class="note">
    Estas son las pantallas reales de este equipo, solo para comparar. En esta versión las ventanas y las teles siguen
    simuladas, así que todavía no se eligen aquí.
  </p>
{/if}

<style>
  .map {
    position: relative;
    margin: 10px auto;
    padding: 0;
    list-style: none;
  }

  .map li {
    position: absolute;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    border: 2px solid var(--surface);
    border-radius: 8px;
    background: var(--action);
    color: #fff;
    font-size: 0.8rem;
    line-height: 1.2;
    text-align: center;
    overflow: hidden;
  }

  .map strong {
    font-size: 1.4rem;
  }

  table {
    width: 100%;
    margin-bottom: 12px;
    border-collapse: collapse;
    font-size: 0.95rem;
  }

  th,
  td {
    padding: 6px 8px;
    border-bottom: 1px solid var(--line);
    text-align: left;
    vertical-align: top;
  }

  small {
    display: block;
    overflow-wrap: anywhere;
  }

  .grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 10px 14px;
  }

  label {
    display: grid;
    gap: 4px;
    font-size: 0.95rem;
  }

  .note {
    padding: 10px 14px;
    border-radius: var(--radius);
    background: var(--warn-bg);
    color: var(--warn-ink);
  }
</style>
