import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { expect, test } from "vitest";
import App from "./App.svelte";
import {
  events,
  mockCommands,
  type Config,
  type Display,
  type MockCommandHandlers,
  type Snapshot,
} from "./lib/bindings";

const base: Snapshot = {
  state: { kind: "idle" },
  running: null,
  allowed: ["putSpeaker", "prepareAssignment", "restore"],
  slots: [],
  savedAssignments: [],
  health: { obs: true, zoom: true, jw: true, displays: false },
  log: [],
  warning: null,
  update: null,
  zoomTask: null,
  sources: { obs: "simulated", displays: "simulated", windows: "simulated", zoom: "simulated" },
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

const button = (name: string) => screen.getByRole("button", { name });

test("only the buttons Rust allows are enabled", async () => {
  await open();
  expect(button("Poner discursante en las teles")).toBeEnabled();
  expect(button("Restaurar")).toBeEnabled();
  expect(button("Mostrar imagen")).toBeDisabled();
  expect(button("Quitar imagen")).toBeDisabled();
  expect(button("Terminar discurso")).toBeDisabled();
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
    allowed: ["restore", "confirmManual"],
  });
  const alert = screen.getByRole("alert");
  expect(alert).toHaveTextContent("No hay conexión con OBS.");
  expect(within(alert).getAllByRole("listitem")).toHaveLength(2);
  expect(alert).toHaveTextContent("Mostrando imagen");
  await fireEvent.click(button("Ya lo terminé a mano"));
  expect(calls.calls[0]).toEqual({ command: "runAction", args: { action: "confirmManual" } });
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

test("the system check lists problems", async () => {
  await open(
    {},
    {
      checkSystem: () => [
        { label: "OBS", source: "real", status: "ok", detail: "Conectado" },
        { label: "Pantallas", source: "simulated", status: "problem", detail: "Hay 3 y deberían ser 4." },
      ],
    },
  );
  await fireEvent.click(button("Revisar sistema"));
  expect(await screen.findByText("Hay 1 cosa por resolver.")).toBeInTheDocument();
  expect(screen.getByText("Hay 3 y deberían ser 4.")).toBeInTheDocument();
});

const realObs: Partial<Snapshot> = {
  sources: { obs: "real", displays: "simulated", windows: "simulated", zoom: "byHand" },
  health: { obs: true, zoom: null, jw: true, displays: true },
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
});

test("the trial app warns that it controls the real windows", async () => {
  await open({ sources: { obs: "real", displays: "real", windows: "real", zoom: "byHand" } });
  expect(screen.getByText(/VERSIÓN DE PRUEBA: controla OBS y las ventanas de verdad/)).toBeInTheDocument();
});

test("what is left in Zoom is shown until confirmed, without blocking", async () => {
  const calls = await open(
    { ...realObs, state: { kind: "imageShown" }, allowed: ["hideImage", "restore"], zoomTask: "destaca nuestra cámara." },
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
    checkSystem: () => [
      { label: "OBS", source: "real", status: "ok", detail: "Conectado" },
      { label: "Reunión de Zoom", source: "byHand", status: "byHand", detail: "Mira en Zoom." },
      { label: "Ventana de prueba", source: "simulated", status: "ok", detail: "En las teles" },
    ],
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
    operator: 2,
    timer: 3,
    tv: 4,
    expectedCount: 4,
    monitors: { app: "a", operator: "", timer: "", tv: "gone" },
  },
  obs: { host: "localhost", port: 4455, password: "", tvScene: "", webcamScene: "" },
  windows: { zoomMain: anyWindow, zoomSecond: anyWindow, zoomParticipants: anyWindow, jwMedia: anyWindow },
  zoom: {
    ownName: "",
    assignmentWindow: "main",
    moreMenu: "",
    spotlight: "",
    addSpotlight: "",
    removeSpotlight: "",
  },
  shortcuts: { showImage: "", hideImage: "", startAssignment: "", endAssignment: "" },
  timing: { stepSeconds: 10, verifySeconds: 3 },
};

const screens: Display[] = [
  { index: 1, id: "a", name: "Laptop", x: 0, y: 0, width: 1920, height: 1080, primary: true },
  { index: 2, id: "b", name: "Tele", x: -1280, y: 100, width: 1280, height: 720, primary: false },
];

async function openSettings(selectable: boolean) {
  const calls = await open(
    {},
    {
      getConfig: () => structuredClone(config),
      listScenes: () => ["Cámara"],
      listDisplays: () => ({ displays: screens, selectable }),
      saveConfig: () => null,
    },
  );
  await fireEvent.click(button("Configuración"));
  await screen.findByRole("list", { name: "Mapa de pantallas" });
  return calls;
}

test("a screen is chosen by its monitor", async () => {
  const calls = await openSettings(true);
  const map = within(screen.getByRole("list", { name: "Mapa de pantallas" })).getAllByRole("listitem");
  expect(map.map((item) => item.style.left)).toEqual(["40%", "0%"]);

  const tv = screen.getByLabelText("Teles");
  expect(within(tv).getByRole("option", { selected: true })).toHaveTextContent("No conectada (era la 4)");
  await fireEvent.change(tv, { target: { value: "b" } });
  expect(map[1]).toHaveTextContent("Teles");
  await fireEvent.click(button("Guardar"));
  const saved = calls.calls.find((call) => call.command === "saveConfig")?.args as { config: Config };
  expect(saved.config.displays.monitors.tv).toBe("b");
});

test("screens that are only for comparing cannot be chosen", async () => {
  await openSettings(false);
  expect(screen.getByText(/solo para comparar/)).toBeInTheDocument();
  expect(screen.queryByLabelText("Teles")).not.toBeInTheDocument();
});
