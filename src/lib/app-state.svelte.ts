import {
  commands,
  events,
  type Action,
  type CloseAnswer,
  type SimulatorChange,
  type SimulatorState,
  type Snapshot,
  type SystemCheck,
} from "./bindings";

/** Mirror of the state in Rust. It shows what arrives and sends requests; it decides nothing. */
class AppStore {
  snapshot = $state.raw<Snapshot | null>(null);
  simulator = $state.raw<SimulatorState | null>(null);
  /** The last "Revisar sistema". It fills in while the window is open or closed. */
  check = $state.raw<SystemCheck | null>(null);
  /** Last request that could not be done. */
  notice = $state<string | null>(null);

  async start(): Promise<() => void> {
    const stopSnapshots = await events.snapshotChanged.listen(({ payload }) => {
      // An action that starts with a shortcut also leaves the old notice behind.
      if (payload.running && !this.snapshot?.running) this.notice = null;
      this.snapshot = payload;
      if (this.simulator) void this.loadSimulator();
    });
    const stopChecks = await events.systemCheckChanged.listen(({ payload }) => {
      this.check = payload;
    });
    const stopShortcuts = await events.shortcutRejected.listen(({ payload }) => {
      this.notice = payload;
    });
    const first = await commands.getSnapshot();
    // An event may have arrived while waiting, and it is newer.
    this.snapshot ??= first;
    await this.loadSimulator();
    return () => {
      stopSnapshots();
      stopChecks();
      stopShortcuts();
    };
  }

  can = (action: Action): boolean => this.snapshot?.allowed.includes(action) ?? false;

  /** The key that presses a button, to write it after its name. Nothing if it has none that works. */
  keyHint = (action: Action): string => {
    const shortcut = this.snapshot?.shortcuts.find((shortcut) => shortcut.action === action);
    return shortcut ? ` (${shortcut.key})` : "";
  };

  run = (action: Action) => this.attempt(() => commands.runAction(action));
  prepare = (names: string[]) => this.attempt(() => commands.prepareAssignment(names));
  choose = (slot: number, id: string) => this.attempt(() => commands.chooseParticipant(slot, id));
  saveNames = (names: string[]) => this.attempt(() => commands.saveAssignment(names));
  removeNames = (names: string[]) => this.attempt(() => commands.removeAssignment(names));

  openProjector = () => this.attempt(() => commands.openProjector());
  confirmZoomTask = () => this.attempt(() => commands.confirmZoomTask());
  installUpdate = () => this.attempt(() => commands.installUpdate());
  dismissUpdate = () => this.attempt(() => commands.dismissUpdate());
  answerClose = (answer: CloseAnswer) => this.attempt(() => commands.answerClose(answer));

  /** The results of the last one go away. The new ones arrive as events, one by one. */
  async checkSystem() {
    this.check = null;
    try {
      await commands.checkSystem();
    } catch (error) {
      // What it found before failing would look like it is still going on.
      this.check = null;
      throw error;
    }
  }

  async simulate(change: SimulatorChange) {
    await this.attempt(() => commands.changeSimulator(change));
    await this.loadSimulator();
  }

  private async loadSimulator() {
    this.simulator = await commands.getSimulator();
  }

  private async attempt(request: () => Promise<unknown>) {
    this.notice = null;
    try {
      await request();
    } catch (error) {
      this.notice = errorText(error);
    }
  }
}

export const errorText = (error: unknown): string =>
  typeof error === "string" ? error : "Algo salió mal en la app. Cierra y vuelve a abrirla.";

export const createApp = () => new AppStore();
export type App = AppStore;
