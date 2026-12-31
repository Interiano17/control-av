import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { expect, test } from "vitest";
import App from "./App.svelte";
import {
  events,
  mockCommands,
  type CheckItem,
  type CheckStage,
  type Config,
  type Display,
  type MockCommandHandlers,
  type MockCommandsHandle,
  type Snapshot,
  type WindowInfo,
} from "./lib/bindings";

const base: Snapshot = {
  state: { kind: "idle" },
  running: null,
  allowed: ["putSpeaker", "prepareAssignment", "restore"],
  shortcuts: [],
  canCheck: true,
  slots: [],
  savedAssignments: [],
  health: {
    obs: { kind: "ok" },
    zoom: { kind: "ok" },
    jw: { kind: "ok" },
    displays: { kind: "problem", reason: "Hay 3 y deberían ser 4." },
  },
  log: [],
  warning: null,
  automaticProblem: null,
  update: null,
  zoomTitleProblem: null,
  jwTitleProblem: null,
  tvProblem: null,
  peopleProblem: null,
  sessionProblem: null,
  zoomTask: null,
  closeQuestion: false,
  closing: false,
  sources: { obs: "simulated", displays: "simulated", windows: "simulated", zoom: "simulated" },
  trial: false,
};

async function open(snapshot: Partial<Snapshot> = {}, handlers: Partial<MockCommandHandlers> = {}) {
  const calls = mockCommands({
    getSnapshot: () => ({ ...base, ...snapshot }),
    getSimulator: () => null,
    runAction: () => null,
    ...handlers,
  });
  render(App);
  await screen.findByRole("heading", { level: 1 });
  await waitFor(() => expect(calls.calls.map((call) => call.command)).toContain("getSimulator"));
  calls.clear();
  return calls;
}

/** What Rust sends while "Revisar sistema" goes on. */
async function report(items: CheckItem[], stage: CheckStage = { kind: "done" }) {
  await events.systemCheckChanged.emit({ items, stage });
  return null;
}

const button = (name: string) => screen.getByRole("button", { name });

test("only the buttons Rust allows are enabled", async () => {
  await open();
  expect(button("Poner discursante en las teles")).toBeEnabled();
  expect(button("Restaurar")).toBeEnabled();
  expect(button("Mostrar imagen")).toBeDisabled();
  expect(button("Quitar imagen")).toBeDisabled();
  expect(button("Terminar discurso")).toBeDisabled();
});

test("each button says its key, only if it works", async () => {
  const calls = await open({
    shortcuts: [
      { action: "showImage", key: "F1" },
      { action: "restore", key: "Ctrl+F6" },
    ],
  });
  expect(button("Mostrar imagen (F1)")).toBeDisabled();
  expect(button("Quitar imagen")).toBeInTheDocument();
  await fireEvent.click(button("Restaurar (Ctrl+F6)"));
  expect(calls.calls).toEqual([{ command: "runAction", args: { action: "restore" } }]);
  await events.snapshotChanged.emit(base);
  await waitFor(() => expect(button("Mostrar imagen")).toBeInTheDocument());
});

test("a button sends its action and the screen follows the event", async () => {
  const calls = await open();
  await fireEvent.click(button("Poner discursante en las teles"));
  expect(calls.calls).toEqual([{ command: "runAction", args: { action: "putSpeaker" } }]);
  // Nothing changes until Rust says so.
  expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("Todo normal");

  await events.snapshotChanged.emit({ ...base, state: { kind: "speakerOnTv" }, allowed: ["showImage"] });
  await waitFor(() => expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("Mostrando discursante"));
  expect(button("Mostrar imagen")).toBeEnabled();
  expect(button("Restaurar")).toBeDisabled();
});

test("shows progress while a sequence runs", async () => {
  await open({ running: { label: "Destacar nuestra cámara en Zoom", number: 3, total: 3 }, allowed: [] });
  expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("Destacar nuestra cámara en Zoom");
  expect(screen.getByText(/Paso 3 de 3/)).toBeInTheDocument();
  expect(button("Restaurar")).toBeDisabled();
});

test("an error says what failed and what is left to do by hand", async () => {
  const calls = await open({
    state: {
      kind: "error",
      step: "Cambiar OBS a la escena de las teles",
      message: "No hay conexión con OBS.",
      remaining: ["Cambiar OBS a la escena de las teles", "Destacar nuestra cámara en Zoom"],
      target: "imageShown",
    },
    allowed: ["restore", "retry", "confirmManual"],
  });
  const alert = screen.getByRole("alert");
  expect(alert).toHaveTextContent("No hay conexión con OBS.");
  expect(within(alert).getAllByRole("listitem")).toHaveLength(2);
  expect(alert).toHaveTextContent("Mostrando imagen");
  await fireEvent.click(button("Ya lo terminé a mano"));
  await fireEvent.click(button("Intentar este paso otra vez"));
  expect(calls.calls).toEqual([
    { command: "runAction", args: { action: "confirmManual" } },
    { command: "runAction", args: { action: "retry" } },
  ]);
});

test("after closing halfway it says with whom and does not claim that all is normal", async () => {
  const calls = await open({
    state: {
      kind: "interrupted",
      session: {
        during: "assignmentLive",
        people: [
          { id: "a", name: "Ana López" },
          { id: "j", name: "José Ramírez" },
        ],
        since: "2026-12-25T19:42:00-06:00",
      },
    },
    allowed: ["restore", "endZoom", "confirmNormal"],
  });
  expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("La app se cerró sin terminar");
  expect(screen.queryByText(/En las teles:/)).not.toBeInTheDocument();
  const alert = screen.getByRole("alert");
  expect(alert).toHaveTextContent("La app se cerró durante una asignación con Ana López y José Ramírez");
  expect(alert).toHaveTextContent(/diciembre/);
  await fireEvent.click(within(alert).getByRole("button", { name: "Restaurar" }));
  await fireEvent.click(within(alert).getByRole("button", { name: "Ya está todo normal" }));
  expect(calls.calls.map((call) => call.args)).toEqual([{ action: "restore" }, { action: "confirmNormal" }]);
});

test("without the names it asks to look at Zoom", async () => {
  await open({ state: { kind: "interrupted", session: null }, allowed: ["restore", "endZoom", "confirmNormal"] });
  expect(screen.getByRole("alert")).toHaveTextContent("La app no pudo leer a quién destacó");
});

test("says that what is going on could not be remembered", async () => {
  await open({ sessionProblem: "No se pudo guardar lo que está en curso: disco lleno" });
  expect(screen.getByRole("alert")).toHaveTextContent("disco lleno");
});

test("a rejected request is explained", async () => {
  await open({}, { runAction: () => Promise.reject("No se puede usar en este momento.") });
  await fireEvent.click(button("Restaurar"));
  expect(await screen.findByRole("alert")).toHaveTextContent("No se puede usar en este momento.");
});

test("prepares an assignment with the names typed", async () => {
  const calls = await open({}, { prepareAssignment: () => null });
  expect(button("Preparar")).toBeDisabled();
  await fireEvent.input(screen.getByLabelText("Primera persona"), { target: { value: " Ana López " } });
  await fireEvent.click(button("Preparar"));
  expect(calls.calls[0]).toEqual({ command: "prepareAssignment", args: { names: ["Ana López"] } });
});

test("saved names fill the fields", async () => {
  await open({ savedAssignments: [["Ana", "José"]] });
  await fireEvent.click(button("Ana y José"));
  expect(screen.getByLabelText("Primera persona")).toHaveValue("Ana");
  expect(screen.getByLabelText("Segunda persona (si hay)")).toHaveValue("José");
});

test("shows each camera and asks who is who", async () => {
  const calls = await open(
    {
      state: { kind: "assignmentPreparing" },
      allowed: ["cancelAssignment", "restore"],
      slots: [
        { name: "Jose", status: { kind: "ready", participant: { id: "j", name: "José Ramírez" } } },
        {
          name: "Ana",
          status: {
            kind: "ambiguous",
            candidates: [
              { id: "a1", name: "Ana López" },
              { id: "a2", name: "Ana Ruiz" },
            ],
          },
        },
      ],
    },
    { chooseParticipant: () => null },
  );
  expect(screen.getByText("Cámara encendida")).toBeInTheDocument();
  expect(button("Iniciar asignación")).toBeDisabled();
  await fireEvent.click(button("Ana Ruiz"));
  expect(calls.calls[0]).toEqual({ command: "chooseParticipant", args: { slot: 1, participantId: "a2" } });
});

test("the chosen person who left is named, and nobody takes their place without asking", async () => {
  const gone = { id: "a2", name: "Ana López García" };
  const preparing = (candidates: { id: string; name: string }[]): Snapshot => ({
    ...base,
    state: { kind: "assignmentPreparing" },
    allowed: ["cancelAssignment", "restore"],
    slots: [{ name: "Ana", status: { kind: "chosenGone", participant: gone, candidates } }],
  });
  const calls = await open(preparing([{ id: "a1", name: "Ana López" }]), { chooseParticipant: () => null });
  expect(screen.getByText(/^Ana López García ya no aparece en la reunión\./)).toBeInTheDocument();
  await fireEvent.click(button("Ana López"));
  expect(calls.calls[0]).toEqual({ command: "chooseParticipant", args: { slot: 0, participantId: "a1" } });

  await events.snapshotChanged.emit(preparing([]));
  await waitFor(() => expect(screen.queryByRole("button", { name: "Ana López" })).not.toBeInTheDocument());
  expect(screen.getByText("Ana López García ya no aparece en la reunión. Espera a que vuelva, o cancela y cambia el nombre.")).toBeInTheDocument();
});

test("while preparing it says why Zoom cannot be read", async () => {
  await open({
    state: { kind: "assignmentPreparing" },
    allowed: ["cancelAssignment", "restore"],
    slots: [{ name: "José", status: { kind: "ready", participant: { id: "j", name: "José Ramírez" } } }],
    peopleProblem: "El panel de participantes está cerrado.",
  });
  expect(screen.getByText("Cámara encendida")).toBeInTheDocument();
  expect(screen.getByText(/revisar la lista de Zoom.*El panel de participantes está cerrado/)).toBeInTheDocument();
  expect(screen.queryByText(/cómo sigue la asignación/)).not.toBeInTheDocument();
});

test("an update waits for the volunteer to decide", async () => {
  const calls = await open(
    { update: { version: "1.2.0", stage: "available", blocked: null } },
    { installUpdate: () => null, dismissUpdate: () => undefined },
  );
  expect(screen.getByText(/versión nueva de la app: 1\.2\.0/)).toBeInTheDocument();
  expect(calls.calls).toEqual([]);
  await fireEvent.click(button("Instalar"));
  await fireEvent.click(button("Ahora no"));
  expect(calls.calls.map((call) => call.command)).toEqual(["installUpdate", "dismissUpdate"]);
});

test("a blocked update says why", async () => {
  await open({ update: { version: "1.2.0", stage: "available", blocked: "Hay una reunión." } });
  expect(button("Instalar")).toBeDisabled();
  expect(screen.getByText("Hay una reunión.")).toBeInTheDocument();
});

test("an update in progress cannot be pressed again", async () => {
  await open({ update: { version: "1.2.0", stage: "downloading", blocked: null } });
  expect(screen.getByText(/Descargando/)).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Instalar" })).not.toBeInTheDocument();
});

test("the simulator panel only appears when Rust offers it", async () => {
  await open();
  expect(screen.queryByText(/Simulador/)).not.toBeInTheDocument();
  expect(screen.getByText(/MODO SIMULADO/)).toBeInTheDocument();
});

test("in the simulator somebody can leave the meeting and come back", async () => {
  const person = (id: string, name: string, me = false) => ({ id, name, me, videoOn: true, doubt: null });
  const calls = await open(
    {},
    {
      getSimulator: () => ({
        obsConnected: true,
        virtualCamera: true,
        inMeeting: true,
        tvConnected: true,
        jwOpen: true,
        secondWindowOpen: true,
        projectorOpen: true,
        scene: "Discursante",
        onTv: "",
        participants: [person("own", "Audio y Video", true), person("j", "José Ramírez")],
        away: [person("m", "María Torres")],
        spotlighted: [],
        fault: null,
      }),
      changeSimulator: () => null,
    },
  );
  expect(await screen.findAllByText("Sale")).toHaveLength(1);
  await fireEvent.click(screen.getByLabelText("Sacar de la reunión a José Ramírez"));
  await fireEvent.click(screen.getByText("Vuelve María Torres"));
  const changes = calls.calls.filter((call) => call.command === "changeSimulator").map((call) => call.args);
  expect(changes).toEqual([
    { change: { kind: "present", id: "j", on: false } },
    { change: { kind: "present", id: "m", on: true } },
  ]);
});

test("the system check lists problems", async () => {
  await open(
    {},
    {
      checkSystem: () => report([
        { label: "OBS", source: "real", status: "ok", detail: "Conectado" },
        { label: "Pantallas", source: "simulated", status: "problem", detail: "Hay 3 y deberían ser 4." },
      ]),
    },
  );
  await fireEvent.click(button("Revisar sistema"));
  expect(await screen.findByText("Hay 1 cosa por resolver.")).toBeInTheDocument();
  expect(screen.getByText("Hay 3 y deberían ser 4.")).toBeInTheDocument();
});

const obsItem: CheckItem = { label: "OBS", source: "real", status: "ok", detail: "Conectado" };
const cameraItem: CheckItem = {
  label: "Cámara virtual de OBS",
  source: "real",
  status: "problem",
  detail: "Está apagada: a Zoom no le llega la imagen.",
};

test("the system check fills in one by one and only sums up at the end", async () => {
  await open({}, { checkSystem: () => report([], { kind: "checking", label: "OBS" }) });
  await fireEvent.click(button("Revisar sistema"));
  expect(await screen.findByText("Revisando: OBS…")).toBeInTheDocument();
  expect(button("Revisar otra vez")).toBeDisabled();

  await report([obsItem], { kind: "checking", label: "Cámara virtual de OBS" });
  expect(await screen.findByText("Revisando: Cámara virtual de OBS…")).toBeInTheDocument();
  expect(screen.getByText("Conectado")).toBeInTheDocument();
  expect(screen.queryByText(/Todo está listo|por resolver/)).not.toBeInTheDocument();

  await report([obsItem, cameraItem]);
  expect(await screen.findByText("Hay 1 cosa por resolver.")).toBeInTheDocument();
  expect(screen.queryByText(/Revisando/)).not.toBeInTheDocument();
  expect(button("Revisar otra vez")).toBeEnabled();
});

test("a check stopped by an action keeps what it found and says why", async () => {
  await open({}, { checkSystem: () => report([obsItem], { kind: "checking", label: "Reunión de Zoom" }) });
  await fireEvent.click(button("Revisar sistema"));
  await screen.findByText("Conectado");
  await events.snapshotChanged.emit({ ...base, canCheck: false });
  await report([obsItem], { kind: "stopped" });
  expect(await screen.findByText(/La revisión se detuvo porque empezó una acción/)).toBeInTheDocument();
  expect(screen.getByText("Conectado")).toBeInTheDocument();
  expect(screen.queryByText("Todo está listo.")).not.toBeInTheDocument();
  expect(button("Revisar otra vez")).toBeDisabled();
  await events.snapshotChanged.emit(base);
  await waitFor(() => expect(button("Revisar otra vez")).toBeEnabled());
});

test("looking again starts without the results of before", async () => {
  let times = 0;
  await open(
    {},
    { checkSystem: () => (times++ === 0 ? report([obsItem, cameraItem]) : report([], { kind: "checking", label: "OBS" })) },
  );
  await fireEvent.click(button("Revisar sistema"));
  await screen.findByText("Hay 1 cosa por resolver.");
  await fireEvent.click(button("Revisar otra vez"));
  expect(await screen.findByText("Revisando: OBS…")).toBeInTheDocument();
  expect(screen.queryByText("Conectado")).not.toBeInTheDocument();
  expect(screen.queryByText("Cámara virtual de OBS")).not.toBeInTheDocument();
});

test("opening the window again shows the check that is still going on", async () => {
  const calls = await open({}, { checkSystem: () => report([obsItem], { kind: "checking", label: "Pantallas" }) });
  await fireEvent.click(button("Revisar sistema"));
  await screen.findByText("Conectado");
  await fireEvent.click(button("Cerrar"));
  await fireEvent.click(button("Revisar sistema"));
  expect(await screen.findByText("Revisando: Pantallas…")).toBeInTheDocument();
  expect(calls.calls.map((call) => call.command)).toEqual(["checkSystem"]);
});

test("nothing is checked while an action runs", async () => {
  await open({ trial: true, canCheck: false });
  expect(button("Revisar sistema")).toBeDisabled();
  await fireEvent.click(screen.getByText(/Probar Zoom/));
  expect(button("Leer participantes")).toBeDisabled();
});

const realObs: Partial<Snapshot> = {
  sources: { obs: "real", displays: "simulated", windows: "simulated", zoom: "byHand" },
  health: { obs: { kind: "ok" }, zoom: { kind: "byHand" }, jw: { kind: "ok" }, displays: { kind: "ok" } },
};

test("real and simulated parts are told apart", async () => {
  await open(realObs);
  expect(screen.getByText(/MODO MIXTO: OBS es real/)).toBeInTheDocument();
  expect(screen.queryByText(/MODO SIMULADO/)).not.toBeInTheDocument();
  const lights = within(screen.getByRole("list", { name: "Conexiones" })).getAllByRole("listitem");
  expect(lights[0]).not.toHaveTextContent(/simulado|a mano/);
  expect(lights[1]).toHaveTextContent("a mano");
  expect(lights[1]).not.toHaveTextContent(/listo|problema/);
  expect(lights[2]).toHaveTextContent("simulado");
  expect(within(screen.getByRole("list", { name: "Conexiones" })).queryByRole("button")).not.toBeInTheDocument();
});

test("a red light says why when it is pressed, and closes when it is solved", async () => {
  await open();
  const light = () => within(screen.getByRole("list", { name: "Conexiones" })).queryByRole("button");
  expect(light()).toHaveAccessibleName(/Pantallas.*con problema/);
  expect(light()).toHaveAttribute("aria-expanded", "false");
  expect(screen.queryByText(/Hay 3 y deberían ser 4/)).not.toBeInTheDocument();
  await fireEvent.click(light()!);
  expect(screen.getByText(/Hay 3 y deberían ser 4/)).toBeInTheDocument();
  expect(light()).toHaveAttribute("aria-expanded", "true");
  await fireEvent.click(light()!);
  expect(screen.queryByText(/Hay 3 y deberían ser 4/)).not.toBeInTheDocument();

  await fireEvent.click(light()!);
  await events.snapshotChanged.emit({ ...base, health: { ...base.health, displays: { kind: "ok" } } });
  await waitFor(() => expect(light()).not.toBeInTheDocument());
  expect(screen.queryByText(/Hay 3 y deberían ser 4/)).not.toBeInTheDocument();
  await events.snapshotChanged.emit(base);
  await waitFor(() => expect(light()).toHaveAttribute("aria-expanded", "false"));
});

test("a bug in the automatic check is shown until it works again", async () => {
  await open({ automaticProblem: "La revisión automática falló." });
  expect(screen.getByRole("alert")).toHaveTextContent("La revisión automática falló.");
  await events.snapshotChanged.emit(base);
  await waitFor(() => expect(screen.queryByRole("alert")).not.toBeInTheDocument());
});

test("a system check that breaks does not look like it goes on", async () => {
  await open(
    {},
    {
      checkSystem: async () => {
        await report([obsItem], { kind: "checking", label: "Pantallas" });
        return Promise.reject("Ocurrió un error inesperado en la app.");
      },
    },
  );
  await fireEvent.click(button("Revisar sistema"));
  expect(await screen.findByRole("alert")).toHaveTextContent("Ocurrió un error inesperado");
  expect(screen.queryByText(/Revisando/)).not.toBeInTheDocument();
  expect(button("Revisar otra vez")).toBeEnabled();
});

/** The clipboard of the browser, which these tests do not have. */
function clipboard(writeText: (text: string) => Promise<void>) {
  Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
}

test("the report is shown before it is copied", async () => {
  const copied: string[] = [];
  clipboard(async (text) => void copied.push(text));
  await open({}, { getReport: () => "Informe de Control AV\nPersona 1" });
  await fireEvent.click(button("Copiar informe"));
  const box = await screen.findByLabelText("Texto del informe");
  expect(box).toHaveValue("Informe de Control AV\nPersona 1");
  expect(screen.getByText("Los nombres que la app conoce se cambiaron. Revisa el texto antes de enviarlo.")).toBeInTheDocument();
  expect(copied).toEqual([]);
  await fireEvent.click(button("Copiar"));
  expect(await screen.findByText("Copiado.")).toBeInTheDocument();
  expect(copied).toEqual(["Informe de Control AV\nPersona 1"]);
});

test("a report that cannot be copied stays selected", async () => {
  clipboard(() => Promise.reject(new Error("not allowed")));
  await open({}, { getReport: () => "Informe" });
  await fireEvent.click(button("Copiar informe"));
  const box = await screen.findByLabelText<HTMLTextAreaElement>("Texto del informe");
  await fireEvent.click(button("Copiar"));
  expect(await screen.findByRole("alert")).toHaveTextContent("pulsa Ctrl+C");
  expect([box.selectionStart, box.selectionEnd]).toEqual([0, "Informe".length]);
  expect(screen.queryByText("Copiado.")).not.toBeInTheDocument();
});

test("the trial app warns that it controls the real windows", async () => {
  await open({ sources: { obs: "real", displays: "real", windows: "real", zoom: "byHand" } });
  expect(screen.getByText(/controla OBS y las ventanas de verdad. Zoom se hace a mano/)).toBeInTheDocument();
});

test("the trial app on Windows says that it also controls Zoom", async () => {
  await open({ sources: { obs: "real", displays: "real", windows: "real", zoom: "real" } });
  expect(screen.getByText("VERSIÓN DE PRUEBA: controla OBS, las ventanas y Zoom de verdad.")).toBeInTheDocument();
  expect(screen.queryByText(/a mano/)).not.toBeInTheDocument();
});

test("what is left in Zoom is shown until confirmed, without blocking", async () => {
  const calls = await open(
    { ...realObs, state: { kind: "imageShown" }, allowed: ["hideImage", "restore"], zoomTask: "Falta en Zoom: destaca nuestra cámara." },
    { confirmZoomTask: () => undefined },
  );
  expect(screen.getByText(/destaca nuestra cámara/)).toBeInTheDocument();
  expect(button("Quitar imagen")).toBeEnabled();
  await fireEvent.click(button("Listo, ya lo hice"));
  expect(calls.calls).toEqual([{ command: "confirmZoomTask", args: {} }]);
});

test("assignments explain why they are not available", async () => {
  await open({ ...realObs, allowed: ["putSpeaker", "restore"] });
  expect(screen.getByText(/las asignaciones se hacen a mano en Zoom/)).toBeInTheDocument();
});

test("the system check never marks as ready what it cannot see", async () => {
  await open(realObs, {
    checkSystem: () => report([
      { label: "OBS", source: "real", status: "ok", detail: "Conectado" },
      { label: "Reunión de Zoom", source: "byHand", status: "byHand", detail: "Mira en Zoom." },
      { label: "Ventana de prueba", source: "simulated", status: "ok", detail: "En las teles" },
    ]),
  });
  await fireEvent.click(button("Revisar sistema"));
  expect(await screen.findByLabelText("Revísalo tú")).toBeInTheDocument();
  expect(screen.getByText("Ventana de prueba").closest("li")).toHaveTextContent("simulado");
  expect(screen.queryByText("Todo está listo.")).not.toBeInTheDocument();
});

const anyWindow = { title: "", process: "", className: "" };
const config: Config = {
  displays: {
    app: 1,
    timer: 3,
    tv: 4,
    expectedCount: 4,
    monitors: { app: "a", timer: "", tv: "gone" },
  },
  obs: {
    host: "localhost",
    port: 4455,
    password: "",
    projectorScene: "Teles",
    imageScene: "",
    webcamScene: "",
    sources: { jwLibrary: "", speaker: "", assignment: "" },
  },
  windows: {
    zoomMain: anyWindow,
    zoomSecond: anyWindow,
    zoomParticipants: anyWindow,
    jwMedia: anyWindow,
    jwMediaTitle: "JW - Teles",
    zoomToolbarClass: "Barra",
    zoomSecondTitle: "Reunión - Teles",
    obsProjector: { title: "Proyector", process: "obs64", className: "" },
  },
  timer: { program: "", absent: false },
  zoom: {
    assignmentWindow: "main",
    moreOptions: "",
    meMarker: "",
    videoOn: "",
    videoOff: "",
    stopVideo: "",
    spotlight: "",
    replaceSpotlight: "",
    addSpotlight: "",
    removeSpotlight: "",
    menuClass: "",
    menuOpen: "msaa",
    menuClose: "closeWindow",
    panelReading: "msaa",
  },
  shortcuts: { putSpeaker: "", showImage: "", hideImage: "", startAssignment: "", endAssignment: "", restore: "" },
  timing: { stepSeconds: 10, verifySeconds: 3, menuPauseMs: 500, spotlightPauseMs: 4000, listPauseMs: 400, searchSeconds: 30, zoomReadSeconds: 10, menuWaitSeconds: 6 },
};

const screens: Display[] = [
  { index: 1, id: "a", name: "Laptop", x: 0, y: 0, width: 1920, height: 1080, primary: true },
  { index: 2, id: "b", name: "Tele", x: -1280, y: 100, width: 1280, height: 720, primary: false },
];

const openWindows: WindowInfo[] = [
  {
    pattern: { title: "JW Library", process: "JWLibrary", className: "Marco" },
    display: 2,
    minimized: false,
    alwaysOnTop: true,
  },
  { pattern: { title: "Reloj", process: "timer", className: "" }, display: 1, minimized: false, alwaysOnTop: false },
];

async function openSettings(snapshot: Partial<Snapshot> = {}, handlers: Partial<MockCommandHandlers> = {}) {
  const calls = await open(
    snapshot,
    {
      getConfig: () => structuredClone(config),
      listScenes: () => ["Cámara", "Teles"],
      listSceneSources: ({ scene }) => (scene === "Teles" ? ["JW Library", "Zoom 2"] : []),
      listDisplays: () => screens,
      listWindows: () => openWindows,
      saveConfig: () => null,
      ...handlers,
    },
  );
  await fireEvent.click(button("Configuración"));
  await screen.findByRole("list", { name: "Mapa de pantallas" });
  return calls;
}

const savedConfig = (calls: MockCommandsHandle) =>
  (calls.calls.find((call) => call.command === "saveConfig")?.args as { config: Config }).config;

test("a shortcut that cannot be used is explained like a button", async () => {
  await open();
  await events.shortcutRejected.emit("\"Mostrar imagen\" no se puede usar en este momento.");
  expect(await screen.findByRole("alert")).toHaveTextContent("no se puede usar");
  // The next shortcut that works leaves the notice behind.
  await events.snapshotChanged.emit({ ...base, running: { label: "Paso", number: 1, total: 2 } });
  await waitFor(() => expect(screen.queryByRole("alert")).not.toBeInTheDocument());
  // One that is rejected meanwhile stays until somebody reads it.
  await events.shortcutRejected.emit("\"Quitar imagen\" no se puede usar en este momento.");
  await events.snapshotChanged.emit({ ...base, running: { label: "Paso", number: 2, total: 2 } });
  expect(await screen.findByRole("alert")).toHaveTextContent("Quitar imagen");
});

test("shortcuts are only offered where they work, with what they take away", async () => {
  const calls = await openSettings({ trial: true });
  expect(screen.getByText(/dejan de\s+funcionar en los demás programas/)).toBeInTheDocument();
  await fireEvent.input(screen.getByLabelText("Mostrar imagen"), { target: { value: "Ctrl+F1" } });
  await fireEvent.input(screen.getByLabelText("Restaurar"), { target: { value: "Ctrl+F6" } });
  await fireEvent.click(button("Guardar"));
  const { shortcuts } = savedConfig(calls);
  expect([shortcuts.showImage, shortcuts.putSpeaker, shortcuts.restore]).toEqual(["Ctrl+F1", "", "Ctrl+F6"]);
});

test("the published app does not offer shortcuts", async () => {
  await openSettings();
  expect(screen.queryByText("Teclas rápidas")).not.toBeInTheDocument();
});

const settings = () => screen.queryByRole("dialog", { name: "Configuración" });

test("settings without changes just close", async () => {
  await openSettings();
  const host = screen.getByLabelText("Dirección");
  // Leaving a field as it was is not a change.
  await fireEvent.input(host, { target: { value: "otra" } });
  await fireEvent.input(host, { target: { value: "localhost" } });
  await fireEvent.click(button("Cancelar"));
  expect(settings()).not.toBeInTheDocument();
  await fireEvent.click(button("Configuración"));
  await screen.findByRole("list", { name: "Mapa de pantallas" });
  await fireEvent.keyDown(screen.getByLabelText("Dirección"), { key: "Escape" });
  expect(settings()).not.toBeInTheDocument();
});

test("settings ask before discarding changes", async () => {
  const calls = await openSettings();
  const host = screen.getByLabelText("Dirección");
  host.focus();
  await fireEvent.input(host, { target: { value: "otra" } });

  await fireEvent.keyDown(host, { key: "Escape" });
  expect(screen.getByText("¿Descartar los cambios sin guardar?")).toBeInTheDocument();
  expect(button("Seguir editando")).toHaveFocus();
  // Pressing it again does not lose them, and neither does the way the browser has to close it.
  await fireEvent.keyDown(button("Seguir editando"), { key: "Escape" });
  expect(host).toHaveValue("otra");
  await waitFor(() => expect(host).toHaveFocus());
  expect(await fireEvent(settings()!, new Event("cancel", { cancelable: true }))).toBe(false);
  await fireEvent.click(button("Seguir editando"));

  await fireEvent.click(button("Cancelar"));
  await fireEvent.click(button("Descartar cambios"));
  expect(settings()).not.toBeInTheDocument();
  expect(calls.calls.map((call) => call.command)).not.toContain("saveConfig");
});

test("settings start with the basic part and show the other one when asked or when it has a mistake", async () => {
  const calls = await openSettings();
  const step = screen.getByLabelText<HTMLInputElement>("Máximo por paso");
  expect(button("Básica")).toHaveAttribute("aria-pressed", "true");
  expect(screen.getByLabelText("Dirección")).toBeVisible();
  expect(step).not.toBeVisible();
  await fireEvent.click(button("Avanzada"));
  expect(step).toBeVisible();
  expect(screen.getByLabelText("Texto: Quitar destacado")).toBeVisible();
  expect(screen.getByLabelText("Dirección")).not.toBeVisible();

  await fireEvent.input(step, { target: { value: "" } });
  await fireEvent.click(button("Básica"));
  await fireEvent.click(button("Guardar"));
  expect(step).toBeVisible();
  expect(calls.calls.map((call) => call.command)).not.toContain("saveConfig");
});

const choose = (file: File) =>
  fireEvent.change(screen.getByLabelText("Archivo para importar"), { target: { files: [file] } });

test("the settings are exported and it says where", async () => {
  await openSettings({}, { exportConfig: () => "C:\\Descargas\\control-av.json" });
  await fireEvent.click(button("Avanzada"));
  await fireEvent.click(button("Exportar configuración"));
  expect(await screen.findByText("Configuración exportada en C:\\Descargas\\control-av.json")).toBeInTheDocument();
});

test("imported settings only fill the form until they are saved", async () => {
  const imported = structuredClone(config);
  imported.obs.host = "otra";
  imported.obs.projectorScene = "Cámara";
  const calls = await openSettings({}, { readBackup: () => ({ config: imported, notes: ["Falta la contraseña."] }) });
  await choose(new File(["{}"], "respaldo.json"));
  expect(await screen.findByText(/Se cargó respaldo.json. Todavía no se guarda/)).toBeInTheDocument();
  expect(screen.getByText("Falta la contraseña.")).toBeInTheDocument();
  expect(calls.calls).toContainEqual({ command: "readBackup", args: { text: "{}" } });
  expect(screen.getByLabelText("Dirección")).toHaveValue("otra");
  await waitFor(() => expect(calls.calls).toContainEqual({ command: "listSceneSources", args: { scene: "Cámara" } }));
  expect(calls.calls.map((call) => call.command)).not.toContain("saveConfig");

  await fireEvent.click(button("Cancelar"));
  await fireEvent.click(button("Seguir editando"));
  await fireEvent.click(button("Guardar"));
  expect(savedConfig(calls)).toEqual(imported);
});

test("a file that is not a backup changes nothing", async () => {
  await openSettings({}, { readBackup: () => Promise.reject("Ese archivo no es una configuración.") });
  await choose(new File(["x"], "foto.json"));
  expect(await screen.findByText("Ese archivo no es una configuración.")).toBeInTheDocument();
  expect(screen.getByLabelText("Dirección")).toHaveValue("localhost");
  // Choosing no file does not close the window.
  await fireEvent(screen.getByLabelText("Archivo para importar"), new Event("cancel", { bubbles: true }));
  expect(settings()).toBeInTheDocument();
  await fireEvent.click(button("Cancelar"));
  expect(settings()).not.toBeInTheDocument();
});

test("a screen is chosen by its monitor", async () => {
  const calls = await openSettings();
  const map = within(screen.getByRole("list", { name: "Mapa de pantallas" })).getAllByRole("listitem");
  expect(map.map((item) => item.style.left)).toEqual(["40%", "0%"]);

  const tv = screen.getByLabelText("Teles");
  expect(within(tv).getByRole("option", { selected: true })).toHaveTextContent("No conectada (era la 4)");
  await fireEvent.change(tv, { target: { value: "b" } });
  expect(map[1]).toHaveTextContent("Teles");
  await fireEvent.click(button("Guardar"));
  expect(savedConfig(calls).displays.monitors.tv).toBe("b");
});

test("a window is chosen from the ones that are open", async () => {
  const calls = await openSettings();
  await fireEvent.click(button("Avanzada"));
  const picker = screen.getByLabelText("Elegir: Ventana multimedia de JW Library");
  expect(within(picker).getByRole("option", { name: "JW Library (JWLibrary, pantalla 2, siempre encima)" })).toBeVisible();
  await fireEvent.change(picker, { target: { value: "0" } });
  // Of the timer only the program matters: all its windows are protected.
  await fireEvent.change(screen.getByLabelText("Elegir el programa del timer"), { target: { value: "1" } });
  await fireEvent.click(button("Guardar"));
  const saved = savedConfig(calls);
  expect(saved.windows.jwMedia).toEqual(openWindows[0]?.pattern);
  expect(saved.windows.jwMediaTitle).toBe("JW - Teles");
  expect(saved.windows.zoomSecond).toEqual(anyWindow);
  expect(saved.timer).toEqual({ program: "timer", absent: false });
});

test("the second Zoom window keeps its title when another one is chosen", async () => {
  const calls = await openSettings();
  await fireEvent.change(screen.getByLabelText("Elegir: Segunda ventana de Zoom"), { target: { value: "0" } });
  const title = screen.getByLabelText("Título que le pone la app");
  expect(title).toHaveValue("Reunión - Teles");
  await fireEvent.input(title, { target: { value: "Otro título" } });
  await fireEvent.click(button("Guardar"));
  const { windows } = savedConfig(calls);
  expect(windows.zoomSecondTitle).toBe("Otro título");
  expect(windows.zoomSecond.className).toBe("Marco");
  expect(windows.zoomToolbarClass).toBe("Barra");
});

test("the title for the JW Library window can be changed", async () => {
  const calls = await openSettings();
  const title = screen.getByLabelText("Título que le pone la app en las teles");
  expect(title).toHaveValue("JW - Teles");
  await fireEvent.input(title, { target: { value: "Otro" } });
  await fireEvent.click(button("Guardar"));
  expect(savedConfig(calls).windows.jwMediaTitle).toBe("Otro");
});

test("a JW Library window without its title is shown in red until it is solved", async () => {
  await open({ jwTitleProblem: "Hay 2 ventanas de JW Library en las teles." });
  expect(screen.getByRole("alert")).toHaveTextContent("multimedia de JW Library. Hay 2 ventanas");
  expect(button("Poner discursante en las teles")).toBeEnabled();
  await events.snapshotChanged.emit(base);
  await waitFor(() => expect(screen.queryByRole("alert")).not.toBeInTheDocument());
});

test("a Zoom window without its title is shown in red until it is solved", async () => {
  await open({ zoomTitleProblem: "La ventana no responde." });
  expect(screen.getByRole("alert")).toHaveTextContent("segunda ventana de Zoom. La ventana no responde.");
  expect(button("Poner discursante en las teles")).toBeEnabled();
  await events.snapshotChanged.emit(base);
  await waitFor(() => expect(screen.queryByRole("alert")).not.toBeInTheDocument());
});

test("says that the TVs may be empty until it is solved", async () => {
  const text = "Las teles pueden verse vacías. La ventana multimedia de JW Library no está.";
  await open({ tvProblem: { text, canOpenProjector: false } });
  expect(screen.getByRole("alert")).toHaveTextContent("Las teles pueden verse vacías. La ventana multimedia");
  expect(button("Poner discursante en las teles")).toBeEnabled();
  await events.snapshotChanged.emit(base);
  await waitFor(() => expect(screen.queryByRole("alert")).not.toBeInTheDocument());
});

test("the warning about the projector can open it and nothing claims what the TVs show", async () => {
  const calls = await open(
    { state: { kind: "speakerOnTv" }, tvProblem: { text: "El proyector de OBS se cerró.", canOpenProjector: true } },
    {
      openProjector: () => {
        throw "OBS no lo abrió.";
      },
    },
  );
  expect(screen.queryByText(/En las teles:/)).not.toBeInTheDocument();
  expect(screen.getByText("Algo cambió. Abajo dice qué revisar.")).toBeInTheDocument();
  await fireEvent.click(button("Abrir proyector"));
  expect(calls.calls.map((call) => call.command)).toEqual(["openProjector"]);
  expect(await screen.findByText("OBS no lo abrió.")).toBeInTheDocument();

  const running = { label: "Abrir el proyector", number: 1, total: 1 };
  const tvProblem = { text: "El proyector de OBS se cerró.", canOpenProjector: true };
  await events.snapshotChanged.emit({ ...base, tvProblem, running });
  await waitFor(() => expect(button("Abrir proyector")).toBeDisabled());
  await events.snapshotChanged.emit({ ...base, tvProblem: { ...tvProblem, canOpenProjector: false } });
  await waitFor(() => expect(screen.queryByRole("button", { name: "Abrir proyector" })).not.toBeInTheDocument());
});

test("during an assignment it says who turned the camera off or left", async () => {
  const live: Snapshot = {
    ...base,
    state: { kind: "assignmentLive" },
    allowed: ["endAssignment", "restore"],
    slots: [
      { name: "José", status: { kind: "cameraOff", participant: { id: "j", name: "José Ramírez" } } },
      { name: "María", status: { kind: "notFound" } },
    ],
  };
  await open(live);
  expect(screen.getByText("Apagó la cámara.")).toBeInTheDocument();
  expect(screen.getByText("Ya no aparece en Zoom con ese nombre.")).toBeInTheDocument();
  expect(button("Terminar asignación")).toBeEnabled();
  await events.snapshotChanged.emit({ ...live, peopleProblem: "El panel de participantes está cerrado." });
  expect(await screen.findByText(/lo último que se supo. El panel de participantes está cerrado/)).toBeInTheDocument();
  expect(screen.getByText("Apagó la cámara.")).toBeInTheDocument();
});

test("only the trial app accepts a computer without timer", async () => {
  await openSettings();
  expect(screen.queryByLabelText(/no tiene timer/)).not.toBeInTheDocument();
});

test("the trial app can say that there is no timer", async () => {
  const calls = await openSettings({ trial: true });
  await fireEvent.click(screen.getByLabelText(/no tiene timer/));
  await fireEvent.click(button("Guardar"));
  expect(savedConfig(calls).timer.absent).toBe(true);
});

test("windows are tested one by one only in the trial app", async () => {
  await open();
  expect(screen.queryByText(/Probar ventanas/)).not.toBeInTheDocument();
  expect(screen.queryByText(/Probar Zoom/)).not.toBeInTheDocument();
});

test("the Zoom test lists what the app understands of each participant", async () => {
  const person = { me: false, videoOn: false, doubt: null };
  const calls = await open(
    { trial: true },
    {
      readZoom: () => ({
        inMeeting: true,
        milliseconds: 420,
        total: 2,
        complete: true,
        participants: [
          { ...person, id: "Sala", name: "Sala", me: true, videoOn: true },
          { ...person, id: "iPhone", name: "iPhone", doubt: "Hay otro participante con el mismo nombre." },
        ],
      }),
    },
  );
  await fireEvent.click(screen.getByText(/Probar Zoom/));
  await fireEvent.click(button("Leer participantes"));
  expect(await screen.findByText("Sala (esta laptop)")).toBeInTheDocument();
  expect(screen.getByText(/2 participantes, leídos en 0,4 s/)).toBeInTheDocument();
  expect(screen.getByText("Encendida")).toBeInTheDocument();
  expect(screen.getByText("No se sabe")).toBeInTheDocument();
  expect(screen.getByText("Hay otro participante con el mismo nombre.")).toBeInTheDocument();
  expect(calls.calls).toEqual([{ command: "readZoom", args: {} }]);
});

test("the Zoom test says when somebody may be missing", async () => {
  const sala = { id: "Sala", name: "Sala", me: true, videoOn: true, doubt: null };
  const reading = { inMeeting: true, milliseconds: 100, total: 52, complete: false, participants: [sala] };
  await open({ trial: true }, { readZoom: () => reading });
  await fireEvent.click(screen.getByText(/Probar Zoom/));
  await fireEvent.click(button("Leer participantes"));
  expect(await screen.findByText(/1 de 52 participantes, leídos en 0,1 s/)).toBeInTheDocument();
  expect(screen.getByText(/no pudo asegurar que vio a todos/)).toBeInTheDocument();
});

test("the Zoom test tries the menu only on people without doubts", async () => {
  const person = { me: false, videoOn: true, doubt: null };
  const calls = await open(
    { trial: true },
    {
      readZoom: () => ({
        inMeeting: true,
        milliseconds: 300,
        total: 2,
        complete: true,
        participants: [
          { ...person, id: "Sala", name: "Sala", me: true },
          { ...person, id: "iPhone", name: "iPhone", doubt: "Hay otro participante con el mismo nombre." },
        ],
      }),
      testZoom: ({ test }) => {
        if (test === "addSpotlight") return Promise.reject("El menú de Zoom de Sala no tiene «Añadir destacado».");
        return "Está destacado, según su menú.";
      },
    },
  );
  await fireEvent.click(screen.getByText(/Probar Zoom/));
  await fireEvent.click(button("Leer participantes"));
  const choose = await screen.findByLabelText("Persona que se prueba");
  expect(within(choose).queryByText("iPhone")).not.toBeInTheDocument();
  expect(button("Destacar")).toBeDisabled();

  await fireEvent.change(choose, { target: { value: "Sala" } });
  calls.clear();
  await fireEvent.click(button("Destacar"));
  expect(await screen.findByText("Destacar: Está destacado, según su menú.")).toBeInTheDocument();
  await fireEvent.click(button("Añadir destacado"));
  expect(await screen.findByRole("alert")).toHaveTextContent("no tiene «Añadir destacado»");
  expect(calls.calls).toEqual([
    { command: "testZoom", args: { participant: "Sala", test: "spotlight" } },
    { command: "testZoom", args: { participant: "Sala", test: "addSpotlight" } },
  ]);
});

test("a person Zoom leaves in doubt cannot be chosen for an assignment", async () => {
  await open({
    state: { kind: "assignmentPreparing" },
    allowed: ["cancelAssignment", "restore"],
    slots: [
      {
        name: "iPhone",
        status: { kind: "doubt", participant: { id: "iPhone", name: "iPhone" }, reason: "Hay otro con el mismo nombre." },
      },
    ],
  });
  expect(screen.getByText(/Hay otro con el mismo nombre. La app no puede destacar/)).toBeInTheDocument();
  expect(button("Iniciar asignación")).toBeDisabled();
});

test("a window test says how it went and what is on the TVs", async () => {
  const calls = await open(
    { trial: true },
    { testWindow: () => Promise.reject("La ventana no responde."), shownOnTv: () => "Bloc de notas" },
  );
  await fireEvent.click(screen.getByText(/Probar ventanas/));
  await fireEvent.change(screen.getByLabelText("Ventana que se prueba"), { target: { value: "zoomSecond" } });
  await fireEvent.click(button("Mover a las teles"));
  expect(await screen.findByText("La ventana no responde.")).toBeInTheDocument();
  expect(await screen.findByText("Bloc de notas")).toBeInTheDocument();
  expect(calls.calls).toContainEqual({ command: "testWindow", args: { role: "zoomSecond", test: "moveToTv" } });
});

test("ending Zoom is always at hand, and only when Rust allows it", async () => {
  const calls = await open({ allowed: ["putSpeaker", "restore", "endZoom"] });
  await fireEvent.click(button("Terminar con Zoom"));
  expect(calls.calls).toEqual([{ command: "runAction", args: { action: "endZoom" } }]);

  await events.snapshotChanged.emit({ ...base, state: { kind: "zoomEnded" }, allowed: ["putSpeaker"] });
  await waitFor(() => expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("Zoom terminado"));
  expect(screen.getByText(/JW Library, sin proyector/)).toBeInTheDocument();
  expect(button("Terminar con Zoom")).toBeDisabled();
  expect(button("Restaurar")).toBeDisabled();
});

test("closing with the projector open asks, and the answer goes to Rust", async () => {
  const calls = await open({ closeQuestion: true }, { answerClose: () => null });
  const dialog = screen.getByRole("dialog", { name: "Cerrar la app" });
  expect(dialog).toHaveTextContent("¿Cerrar el proyector y dejar JW Library en las teles?");
  await fireEvent.click(within(dialog).getByRole("button", { name: "Sí, cerrar el proyector" }));
  await fireEvent.click(within(dialog).getByRole("button", { name: "No, dejarlo abierto" }));
  await fireEvent.click(within(dialog).getByRole("button", { name: "Cancelar" }));
  expect(calls.calls.map((call) => call.args)).toEqual([
    { answer: "endZoom" },
    { answer: "leaveOpen" },
    { answer: "cancel" },
  ]);
  await events.snapshotChanged.emit(base);
  await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
});

test("while an action ends, it says that the app will close", async () => {
  const running = { label: "Quitar los destacados en Zoom", number: 2, total: 5 };
  await open({ running, closing: true, allowed: [] });
  expect(screen.getByText("La app se cerrará al terminar esta acción.")).toBeInTheDocument();
  await events.snapshotChanged.emit({ ...base, running });
  await waitFor(() => expect(screen.queryByText(/La app se cerrará/)).not.toBeInTheDocument());
});

test("the system check can open the projector, and then looks again", async () => {
  let opened = false;
  const calls = await open(
    {},
    {
      checkSystem: () => report([
        opened
          ? { label: "Proyector de OBS", source: "real", status: "ok", detail: "Abierto en las teles", fix: null }
          : {
              label: "Proyector de OBS",
              source: "real",
              status: "problem",
              detail: "No está abierto en las teles.",
              fix: "openProjector",
            },
      ]),
      openProjector: () => {
        opened = true;
        return null;
      },
    },
  );
  await fireEvent.click(button("Revisar sistema"));
  await fireEvent.click(await screen.findByRole("button", { name: "Abrir proyector" }));
  expect(await screen.findByText("Abierto en las teles")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Abrir proyector" })).not.toBeInTheDocument();
  expect(calls.calls.map((call) => call.command)).toEqual(["checkSystem", "openProjector", "checkSystem"]);
});

test("a projector that cannot be opened says why", async () => {
  await open(
    {},
    {
      checkSystem: () => report([
        { label: "Proyector de OBS", source: "real", status: "problem", detail: "No está abierto.", fix: "openProjector" },
      ]),
      openProjector: () => Promise.reject("OBS no ve ninguna pantalla en el lugar de las teles."),
    },
  );
  await fireEvent.click(button("Revisar sistema"));
  await fireEvent.click(await screen.findByRole("button", { name: "Abrir proyector" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("OBS no ve ninguna pantalla");
  expect(screen.getByText("No está abierto.")).toBeInTheDocument();
});

test("the sources of the projector are chosen from its scene", async () => {
  const calls = await openSettings();
  const values = () =>
    [...document.querySelectorAll("#projector-sources option")].map((option) => option.getAttribute("value"));
  await waitFor(() => expect(values()).toEqual(["JW Library", "Zoom 2"]));
  expect(calls.calls).toContainEqual({ command: "listSceneSources", args: { scene: "Teles" } });
  await fireEvent.input(screen.getByLabelText("Fuente de JW Library"), { target: { value: "JW Library" } });
  await fireEvent.input(screen.getByLabelText("Fuente del discursante"), { target: { value: "Zoom 2" } });
  await fireEvent.input(screen.getByLabelText(/Escena con la imagen/), { target: { value: "Cámara" } });
  await fireEvent.click(button("Guardar"));
  const { obs, windows } = savedConfig(calls);
  expect(obs.sources).toEqual({ jwLibrary: "JW Library", speaker: "Zoom 2", assignment: "" });
  expect(obs.imageScene).toBe("Cámara");
  expect(windows.obsProjector).toEqual({ title: "Proyector", process: "obs64", className: "" });
});

test("settings say why the lists of OBS are empty, without losing what was chosen", async () => {
  const closed = () => Promise.reject("No hay conexión con OBS.");
  const calls = await openSettings({}, { listScenes: closed, listSceneSources: closed });
  expect(await screen.findByRole("alert")).toHaveTextContent("No se pudieron leer las escenas de OBS. No hay conexión con OBS.");
  const scene = screen.getByLabelText(/Escena del proyector/);
  expect(scene).toHaveValue("Teles");
  await fireEvent.click(button("Guardar"));
  expect(savedConfig(calls)).toEqual(config);
});

test("settings say why the sources of a scene cannot be read", async () => {
  await openSettings(
    {},
    { listSceneSources: ({ scene }) => (scene === "Teles" ? ["JW Library"] : Promise.reject("No existe esa escena.")) },
  );
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  await fireEvent.input(screen.getByLabelText(/Escena del proyector/), { target: { value: "Otra" } });
  await fireEvent.change(screen.getByLabelText(/Escena del proyector/));
  expect(await screen.findByRole("alert")).toHaveTextContent("No existe esa escena.");
  expect(document.querySelectorAll("#scenes option")).toHaveLength(2);
});

test("the Zoom window of the assignments says that it must be the one of the source of OBS", async () => {
  await openSettings();
  const field = screen.getByLabelText("Ventana de Zoom que usa la fuente de las asignaciones");
  expect(field).toHaveValue("main");
  expect(field).toHaveAccessibleDescription(/Debe coincidir con la fuente de OBS/);
});
