/**
 * El proyecto abierto en Programar (T8, fase 2): qué proyectos hay, cuál está
 * abierto, su árbol y sus conversaciones. Vive fuera de las páginas, como el
 * chat: una respuesta sigue aunque se vaya a otra sección, y al volver está todo
 * como estaba.
 *
 * El árbol se lee carpeta a carpeta, al abrirlas. Nada mira el disco en reposo.
 */
import { useSyncExternalStore } from "react";
import type { I18n } from "../i18n";
import {
  changeApply,
  changeReject,
  changeSaveCopy,
  changesCheck,
  changeUndo,
  type ChangeDto,
} from "./changes";
import { isTauriRuntime } from "./engine";
import { createSecureIdFactory } from "./ids";
import {
  projectAbilities,
  projectAbilitySet,
  projectChoose,
  projectClose,
  projectCreate,
  projectHiddenCount,
  projectLanguage,
  projectOpen,
  projectPackages,
  projectPackagesDo,
  projectShow,
  projectsList,
  projectTree,
  projectUnlist,
  projectUnpack,
  type AbilitiesDto,
  type Ability,
  type HiddenCountDto,
  type LanguageId,
  type PackagesDto,
  type ProjectDto,
  type ProjectRecordDto,
  type TreeItemDto,
} from "./projects";
import { createProjectRuntime, type ProtectedWorkspaceRuntime } from "./protectedWorkspace";
import { watchTurns } from "./turnElsewhere";

/** Lo que se sabe de una carpeta del árbol. */
export interface FolderState {
  /** `null` = todavía no se ha leído. */
  readonly items: readonly TreeItemDto[] | null;
  readonly error: unknown;
}

export interface ProjectsSnapshot {
  /** `null` = todavía no se han leído. */
  readonly known: readonly ProjectRecordDto[] | null;
  readonly current: ProjectDto | null;
  readonly runtime: ProtectedWorkspaceRuntime | null;
  /** Se está eligiendo o abriendo uno. */
  readonly opening: boolean;
  /** Por qué no se ha podido abrir. */
  readonly error: unknown;
  /** Carpetas leídas, por su ruta; `""` es la del proyecto. */
  readonly folders: Readonly<Record<string, FolderState>>;
  readonly expanded: ReadonlySet<string>;
  /** Se enseña también lo oculto, con su candado. */
  readonly withHidden: boolean;
  readonly hidden: HiddenCountDto | null;
  /** Se está aplicando o deshaciendo un cambio: de uno en uno. */
  readonly deciding: boolean;
  /** Lo que puede hacer el modelo sin preguntar; `null` = todavía no se sabe. */
  readonly abilities: AbilitiesDto | null;
  /** Por qué no se ha podido cambiar. */
  readonly abilitiesError: unknown;
  /** Los paquetes de npm del proyecto; `null` = todavía no se sabe. */
  readonly packages: PackagesDto | null;
  /** El que se acaba de quitar de la lista, y cuántas conversaciones guarda. */
  readonly unlisted: { readonly name: string; readonly conversations: number } | null;
}

const EMPTY: ProjectsSnapshot = {
  known: null,
  current: null,
  runtime: null,
  opening: false,
  error: null,
  folders: {},
  expanded: new Set(),
  withHidden: false,
  hidden: null,
  deciding: false,
  abilities: null,
  abilitiesError: null,
  packages: null,
  unlisted: null,
};

/** Cada cuánto se mira cómo va lo que se está bajando o copiando, mientras dura. */
const LOOK_EVERY_MS = 700;

export class ProjectStore {
  private value = EMPTY;
  private readonly listeners = new Set<() => void>();
  private readonly newId = createSecureIdFactory();
  private forget: (() => void) | null = null;

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  getSnapshot = (): ProjectsSnapshot => this.value;

  private set(change: Partial<ProjectsSnapshot>): void {
    this.value = { ...this.value, ...change };
    for (const listener of [...this.listeners]) listener();
  }

  /** Los proyectos conocidos. Si Rust ya tenía uno abierto, vuelve a verse. */
  async load(): Promise<void> {
    if (!isTauriRuntime()) return;
    try {
      const { projects, openId } = await projectsList();
      this.set({ known: projects });
      const open = projects.find(({ id }) => id === openId);
      if (open !== undefined && this.value.current === null && !this.value.opening) {
        this.enter({ ...open, problem: null });
      }
    } catch (error) {
      this.set({ error });
    }
  }

  choose(zip: boolean, i18n: I18n): Promise<void> {
    return this.opening(() => projectChoose(zip, this.newId(), i18n));
  }

  open(projectId: string): Promise<void> {
    return this.opening(() => projectOpen(projectId));
  }

  /** Empieza uno de cero. */
  create(name: string): Promise<void> {
    return this.opening(() => projectCreate(name, this.newId()));
  }

  private async opening(work: () => Promise<ProjectDto | null>): Promise<void> {
    if (this.value.opening || this.busy()) return;
    this.set({ opening: true, error: null, unlisted: null });
    try {
      const project = await work();
      if (project !== null) this.enter(project);
    } catch (error) {
      this.set({ error });
    } finally {
      this.set({ opening: false });
    }
    void this.load();
  }

  /** El modelo está contestando sobre el proyecto: no se cambia a mitad. */
  private busy(): boolean {
    return this.value.runtime?.controller.answering === true;
  }

  private enter(project: ProjectDto): void {
    this.leave();
    const runtime = createProjectRuntime(project.id);
    this.forget = watchTurns(runtime.controller, "coding");
    this.set({ ...EMPTY, known: this.value.known, current: project, runtime });
    runtime.start();
    if (project.problem === null) {
      void this.read("");
      void this.count();
      void this.loadAbilities();
      void this.loadPackages();
    }
  }

  private leave(): void {
    this.forget?.();
    this.forget = null;
    this.value.runtime?.dispose();
  }

  /** «Quitar de la lista»: uno que no esté abierto. */
  async unlist({ id, name }: ProjectRecordDto): Promise<void> {
    if (this.value.opening || this.value.current?.id === id) return;
    this.set({ error: null, unlisted: null });
    try {
      this.set({ unlisted: { name, conversations: await projectUnlist(id) } });
    } catch (error) {
      this.set({ error });
    }
    void this.load();
  }

  async close(): Promise<void> {
    const { current, known } = this.value;
    if (current === null || this.busy()) return;
    this.leave();
    this.set({ ...EMPTY, known });
    await projectClose(current.id).catch(() => undefined);
  }

  private async read(path: string): Promise<void> {
    const { current } = this.value;
    if (current === null) return;
    let next: FolderState;
    try {
      next = { items: await projectTree(current.id, path), error: null };
    } catch (error) {
      next = { items: null, error };
    }
    // Mientras se leía se ha cambiado de proyecto.
    if (this.value.current?.id !== current.id) return;
    this.set({ folders: { ...this.value.folders, [path]: next } });
  }

  private async count(): Promise<void> {
    const { current } = this.value;
    if (current === null) return;
    const hidden = await projectHiddenCount(current.id).catch(() => null);
    if (this.value.current?.id === current.id) this.set({ hidden });
  }

  toggle(path: string): void {
    const expanded = new Set(this.value.expanded);
    if (!expanded.delete(path)) {
      expanded.add(path);
      void this.read(path);
    }
    this.set({ expanded });
  }

  setWithHidden(withHidden: boolean): void {
    this.set({ withHidden });
  }

  /** Vuelve a leer lo que se ve. */
  async refresh(): Promise<void> {
    await Promise.all([
      this.read(""),
      ...[...this.value.expanded].map((path) => this.read(path)),
      this.count(),
    ]);
  }

  /* ── Lo que puede hacer el modelo sin preguntar (T10, fase 1) ── */

  /** Lo pide y, mientras se esté bajando algo, lo vuelve a pedir. */
  private async withAbilities(work: (id: string) => Promise<AbilitiesDto>): Promise<void> {
    const { current } = this.value;
    if (current === null || current.problem !== null) return;
    const isOther = () => this.value.current?.id !== current.id;
    try {
      const abilities = await work(current.id);
      if (isOther()) return;
      this.set({ abilities, abilitiesError: null });
      if (abilities.adding !== null) this.lookAgain();
    } catch (abilitiesError) {
      if (!isOther()) this.set({ abilitiesError });
    }
  }

  private looking = false;
  private lookAgain(): void {
    if (this.looking) return;
    this.looking = true;
    setTimeout(() => {
      this.looking = false;
      void this.loadAbilities();
    }, LOOK_EVERY_MS);
  }

  loadAbilities = (): Promise<void> => this.withAbilities(projectAbilities);

  setAbility(ability: Ability, on: boolean): Promise<void> {
    return this.withAbilities((id) => projectAbilitySet(id, ability, on));
  }

  language(language: LanguageId, action: "add" | "cancel" | "remove"): Promise<void> {
    return this.withAbilities((id) => projectLanguage(id, language, action));
  }

  /* ── Los paquetes del proyecto (T10, fase 2) ── */

  /** Lo pide y, mientras se estén poniendo, lo vuelve a pedir. */
  private async withPackages(work: (id: string) => Promise<PackagesDto>): Promise<void> {
    const { current } = this.value;
    if (current === null || current.problem !== null || current.kind === "zip") return;
    const packages = await work(current.id).catch(() => null);
    if (packages === null || this.value.current?.id !== current.id) return;
    const wasWorking = this.value.packages?.working != null;
    this.set({ packages });
    if (packages.working !== null) this.watchPackages();
    // Ya están: la carpeta tiene cosas nuevas.
    else if (wasWorking) void this.refresh();
  }

  private watching = false;
  private watchPackages(): void {
    if (this.watching) return;
    this.watching = true;
    setTimeout(() => {
      this.watching = false;
      void this.loadPackages();
    }, LOOK_EVERY_MS);
  }

  loadPackages = (): Promise<void> => this.withPackages(projectPackages);

  installPackages(action: "install" | "cancel"): Promise<void> {
    return this.withPackages((id) => projectPackagesDo(id, action));
  }

  /* ── Los cambios que propone el modelo (T8, fase 3) ── */

  /** Compara con el disco los cambios de la conversación que se ve. */
  async checkChanges(): Promise<void> {
    const { current, runtime } = this.value;
    const id = runtime?.controller.getSnapshot().activeConversationId ?? null;
    if (current === null || current.problem !== null || runtime == null || id === null) return;
    const changes = await changesCheck(id).catch(() => null);
    if (changes !== null && this.value.runtime === runtime) {
      runtime.controller.updateChanges(id, changes);
    }
    // Aplicar un `package.json` pone sus paquetes en la carpeta.
    void this.loadPackages();
  }

  /** Lo que se decide sobre un cambio, de uno en uno. Después se vuelven a mirar
   *  los demás: puede que toquen el mismo archivo. */
  private async decide<T>(
    messageId: string,
    work: () => Promise<{ change: ChangeDto | null; answer: T }>,
  ): Promise<T | null> {
    const { runtime } = this.value;
    const id = runtime?.controller.getSnapshot().activeConversationId ?? null;
    if (runtime == null || id === null || this.value.deciding || this.busy()) return null;
    this.set({ deciding: true });
    try {
      const { change, answer } = await work();
      if (change !== null) runtime.controller.updateChanges(id, { [messageId]: [change] });
      return answer;
    } finally {
      this.set({ deciding: false });
      void this.checkChanges();
      void this.refresh();
    }
  }

  /** «Aplicar». Con un `.zip`, antes se guarda en una carpeta. */
  async applyChange(messageId: string, change: ChangeDto, i18n: I18n): Promise<void> {
    await this.decide(messageId, async () => {
      const { current } = this.value;
      if (current?.kind === "zip") {
        const project = await projectUnpack(current.id, i18n);
        if (project === null) return { change: null, answer: undefined };
        // El mismo proyecto, con sus conversaciones: solo cambia de sitio.
        this.set({ current: project, folders: {}, expanded: new Set() });
        void this.loadAbilities();
      }
      const applied = await changeApply(messageId, change.position, change.result);
      return { change: applied.change, answer: undefined };
    });
  }

  /** «Aplicar todo», en orden. Se para en el primero que no se pueda: su tarjeta dice por
   *  qué, y los demás siguen pendientes. */
  async applyAll(messageId: string, changes: readonly ChangeDto[], i18n: I18n): Promise<void> {
    for (const change of changes) {
      await this.applyChange(messageId, change, i18n);
      // Al cancelar la ventana de un `.zip`, no se vuelve a abrir para el siguiente.
      if (this.value.current?.kind === "zip") return;
    }
  }

  async undoAll(messageId: string, changes: readonly ChangeDto[]): Promise<void> {
    for (const change of [...changes].reverse()) await this.undoChange(messageId, change);
  }

  async rejectChange(messageId: string, change: ChangeDto): Promise<void> {
    await this.decide(messageId, async () => ({
      change: await changeReject(messageId, change.position),
      answer: undefined,
    }));
  }

  async undoChange(messageId: string, change: ChangeDto): Promise<void> {
    await this.decide(messageId, async () => ({
      change: await changeUndo(messageId, change.position),
      answer: undefined,
    }));
  }

  /** Guarda en otro sitio lo que había antes. El nombre con el que ha quedado, o
   *  `null` si se canceló. */
  saveCopy(messageId: string, change: ChangeDto, i18n: I18n): Promise<string | null> {
    return this.decide(messageId, async () => ({
      change: null,
      answer: await changeSaveCopy(messageId, change.position, i18n),
    }));
  }

  /** Enseña un archivo oculto al modelo, hasta cerrar el proyecto. */
  async show(item: TreeItemDto): Promise<void> {
    const { current } = this.value;
    if (current === null) return;
    const folder = item.path.slice(0, Math.max(0, item.path.length - item.name.length - 1));
    try {
      await projectShow(current.id, item.path);
      await Promise.all([this.read(folder), this.count()]);
    } catch (error) {
      this.set({ error });
    }
  }
}

let store: ProjectStore | null = null;
/** Uno solo por carga de la aplicación. */
export function getProjectStore(): ProjectStore {
  store ??= new ProjectStore();
  return store;
}

/** EXCLUSIVO DE PRUEBAS. */
export function resetProjectStoreForTests(): void {
  store = null;
}

export function useProjects(): ProjectsSnapshot {
  const current = getProjectStore();
  return useSyncExternalStore(current.subscribe, current.getSnapshot);
}
