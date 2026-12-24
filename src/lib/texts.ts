import type { AppState, Mode, Source, Sources, WindowRole } from "./bindings";

interface ModeText {
  title: string;
  onTv: string;
}

export const modeTexts: Record<Mode, ModeText> = {
  idle: { title: "Todo normal", onTv: "JW Library" },
  speakerOnTv: { title: "Mostrando discursante", onTv: "Discursante por Zoom" },
  imageShown: { title: "Mostrando imagen", onTv: "Imagen de JW Library" },
  assignmentPreparing: { title: "Preparando asignación", onTv: "JW Library" },
  assignmentLive: { title: "Asignación en curso", onTv: "Participantes por Zoom" },
  zoomEnded: { title: "Zoom terminado", onTv: "JW Library, sin proyector" },
};

export const windowRoles: [WindowRole, string][] = [
  ["zoomMain", "Ventana principal de Zoom"],
  ["zoomSecond", "Segunda ventana de Zoom"],
  ["zoomParticipants", "Panel de participantes de Zoom"],
  ["jwMedia", "Ventana multimedia de JW Library"],
];

export const sourceNotes: Record<Source, string | null> = { real: null, simulated: "simulado", byHand: "a mano" };

/** What the volunteer must know about this build before pressing anything. */
export function banner({ obs, windows, zoom }: Sources): { kind: "simulated" | "mixed" | "trial"; text: string } {
  if (windows === "real" && zoom === "real") {
    return { kind: "trial", text: "VERSIÓN DE PRUEBA: controla OBS, las ventanas y Zoom de verdad." };
  }
  if (windows === "real") {
    return { kind: "trial", text: "VERSIÓN DE PRUEBA: controla OBS y las ventanas de verdad. Zoom se hace a mano." };
  }
  if (obs === "real") {
    return {
      kind: "mixed",
      text: "MODO MIXTO: OBS es real. Las ventanas y las teles son simuladas. Zoom se hace a mano.",
    };
  }
  return { kind: "simulated", text: "MODO SIMULADO: no controla OBS, Zoom ni las teles de verdad" };
}

export const stateTitle = (state: AppState): string =>
  state.kind === "error" ? "Hay un paso sin terminar" : modeTexts[state.kind].title;
