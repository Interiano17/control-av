import type { AppState, Mode } from "./bindings";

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
};

export const stateTitle = (state: AppState): string =>
  state.kind === "error" ? "Hay un paso sin terminar" : modeTexts[state.kind].title;
