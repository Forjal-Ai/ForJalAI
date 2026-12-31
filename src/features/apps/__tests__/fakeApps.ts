/**
 * Las órdenes de aplicaciones de Rust, en memoria. Hace lo justo para que la interfaz vea
 * lo que vería: las comprobaciones de verdad se prueban en Rust
 * (`protected/apps/tests.rs`).
 */
import type {
  AboutAppDto,
  AppDto,
  AppFolderDto,
  AppsDto,
  AppToolDto,
  FoundAppDto,
  ReadyApp,
  ReadyAppDto,
  ToolSizesDto,
} from "../../../lib/apps";

export const tool = (name: string, more: Partial<AppToolDto> = {}): AppToolDto => ({
  name,
  about: `Hace ${name}.`,
  inputs: "",
  saysReadOnly: false,
  chosen: true,
  suggested: false,
  tokens: 300,
  changed: null,
  ...more,
});

export const app = (id: string, more: Partial<AppDto> = {}): AppDto => ({
  id,
  name: id,
  ready: null,
  origin: { kind: "here" },
  state: "ready",
  problem: null,
  installing: null,
  caged: true,
  internet: false,
  folders: [],
  needsFolder: false,
  args: [],
  variables: [],
  tools: [tool("leer")],
  toolsSeen: `huella-${id}`,
  bytes: 0,
  ramBytes: null,
  conversations: 0,
  projects: 0,
  ...more,
});

const READY: Record<ReadyApp, ReadyAppDto> = {
  documents: {
    which: "documents",
    origin: { kind: "npm", package: "@sylphx/anymd", version: "8.5.19" },
    publisher: "SylphxAI",
    licence: "MIT",
    diskBytes: 31_457_280,
    internet: false,
    needsFolder: true,
    missing: null,
  },
  internet: {
    which: "internet",
    origin: { kind: "pyPi", package: "duckduckgo-mcp-server", version: "0.8.0" },
    publisher: "Nick Clyde",
    licence: "MIT",
    diskBytes: 53_477_376,
    internet: true,
    needsFolder: false,
    missing: { runtime: "python", downloadBytes: 39_845_888 },
  },
  context7: {
    which: "context7",
    origin: { kind: "npm", package: "@upstash/context7-mcp", version: "4.9.19" },
    publisher: "Upstash",
    licence: "MIT",
    diskBytes: 45_088_768,
    internet: true,
    needsFolder: false,
    missing: null,
  },
};
const NAMES = { documents: "Documentos", internet: "Internet", context7: "Context7" };

export const foundApp = (name: string, more: Partial<FoundAppDto> = {}): FoundAppDto => ({
  name,
  problem: null,
  index: 0,
  kind: "npm",
  what: `@x/${name}`,
  args: [],
  variables: [],
  ...more,
});

export class FakeApps {
  on = true;
  list: AppDto[] = [];
  /** Las herramientas que enseña cada una al arrancar. */
  offers: Record<string, AppToolDto[]> = {};
  /** Lo que se entiende de lo pegado. */
  found: FoundAppDto[] = [];
  about: AboutAppDto = {
    version: "1.2.3",
    publisher: "x",
    licence: "MIT",
    retired: false,
    path: null,
    missing: null,
  };
  /** La carpeta que se elige en la ventana; `null` = se cancela. */
  folder: string | null = "C:\\Trabajo\\Contratos";
  /** Lo que se contesta en la ventana de Windows. */
  accepts = true;
  /** La instalación se queda en marcha hasta que la prueba la acaba. */
  slow = false;
  sizes: ToolSizesDto | null = null;
  log: string[] = [];
  /** Lo encendido, por conversación. */
  readonly here = new Map<string, string[]>();
  /** Órdenes que fallan, con su motivo. */
  fails: Record<string, unknown> = {};
  /** Lo que se ha pedido, en orden. */
  readonly calls: { command: string; args: Record<string, unknown> }[] = [];

  of(command: string): Record<string, unknown>[] {
    return this.calls.filter((call) => call.command === command).map((call) => call.args);
  }

  dto(): AppsDto {
    const added = this.list.map(({ ready }) => ready);
    return structuredClone({
      on: this.on,
      apps: this.list,
      ready: Object.values(READY).filter(({ which }) => !added.includes(which)),
    });
  }

  change(id: string, change: (app: AppDto) => Partial<AppDto>): AppsDto {
    this.list = this.list.map((one) => (one.id === id ? { ...one, ...change(one) } : one));
    return this.dto();
  }
  /** Ha cambiado cómo arranca: hay que confirmarla otra vez. */
  private restart(id: string, change: (app: AppDto) => Partial<AppDto>): AppsDto {
    return this.change(id, (one) => ({
      ...change(one),
      ramBytes: null,
      state: one.state === "installing" ? "installing" : "unconfirmed",
    }));
  }

  /** Lo que hace Rust al empezar el turno. */
  begin(conversationId: string, apps: { switchOn: string[]; call: string | null }): void {
    const now = new Set(this.here.get(conversationId) ?? []);
    for (const id of [...apps.switchOn, ...(apps.call === null ? [] : [apps.call])]) now.add(id);
    this.here.set(conversationId, [...now]);
  }

  /** `undefined` = no es una orden suya. */
  answer(command: string, args: Record<string, unknown>): unknown {
    if (!/^apps?_/.test(command)) return undefined;
    this.calls.push({ command, args });
    if (command in this.fails) throw this.fails[command];
    const id = args.id as string;
    const conversation = args.conversationId as string;
    switch (command) {
      case "apps_list":
        return this.dto();
      case "apps_switch_all":
        this.on = args.on as boolean;
        if (!this.on) this.list = this.list.map((one) => ({ ...one, ramBytes: null }));
        return this.dto();
      case "app_read":
      case "app_write":
        return this.found;
      case "app_about":
        return this.about;
      case "app_add": {
        const input = args.input as { kind: string; which: ReadyApp; name: string; args: string[] };
        const own =
          input.kind === "ready"
            ? app(NAMES[input.which].toLowerCase(), {
                name: NAMES[input.which],
                ready: input.which,
                origin: READY[input.which].origin,
                internet: READY[input.which].internet,
                needsFolder: READY[input.which].needsFolder,
              })
            : app(input.name.toLowerCase(), { name: input.name, args: input.args });
        const added: AppDto = {
          ...own,
          tools: [],
          state: this.slow ? "installing" : "unconfirmed",
          installing: this.slow ? { stage: "package", received: 1_048_576, total: 4_194_304 } : null,
        };
        this.list = [...this.list, added];
        return { id: added.id, apps: this.dto() };
      }
      case "app_install":
        return this.change(id, () => ({ state: "unconfirmed", problem: null }));
      case "app_install_cancel":
        this.change(id, () => ({
          state: "unfinished",
          installing: null,
          problem: { code: "app.error.stopped", params: {} },
        }));
        return null;
      case "app_change": {
        const change = args.change as Omit<Partial<AppDto>, "variables"> & {
          variables?: string[];
        };
        const { name, variables, ...rest } = change;
        if (name !== undefined) this.change(id, () => ({ name }));
        if (Object.keys(change).every((key) => key === "name")) return this.dto();
        return this.restart(id, (one) => ({
          ...(rest as Partial<AppDto>),
          ...(variables === undefined
            ? {}
            : {
                variables: variables.map(
                  (key) =>
                    one.variables.find((old) => old.name === key) ?? { name: key, filled: false },
                ),
              }),
        }));
      }
      case "app_key":
        return this.change(id, (one) => ({
          variables: one.variables.map((variable) =>
            variable.name === args.name ? { ...variable, filled: args.value !== null } : variable,
          ),
        }));
      case "app_folder_add":
        if (this.folder === null) return null;
        return this.restart(id, ({ folders }) => ({
          folders: [...folders, { path: this.folder!, access: args.access } as AppFolderDto],
        }));
      case "app_folder_set":
        return this.restart(id, ({ folders }) => ({
          folders: folders.flatMap((one) =>
            one.path !== args.path
              ? [one]
              : args.access === null
                ? []
                : [{ ...one, access: args.access } as AppFolderDto],
          ),
        }));
      case "app_open": {
        if (!this.accepts) return null;
        return this.change(id, (one) => {
          const tools =
            one.tools.length > 0
              ? one.tools
              : (this.offers[id] ?? [tool("leer"), tool("escribir")]).map((offer) => ({
                  ...offer,
                  chosen: false,
                }));
          return {
            tools,
            ramBytes: 10_485_760,
            state: tools.some(({ chosen }) => chosen) ? "ready" : "noTools",
          };
        });
      }
      case "app_stop":
        return this.change(id, () => ({ ramBytes: null }));
      case "app_choose":
        return this.change(id, ({ tools, toolsSeen }) => {
          if (args.seen !== toolsSeen) throw { code: "app.error.changedMeanwhile", params: {} };
          return {
            state: "ready",
            tools: tools
              .filter(({ changed }) => changed?.gone !== true)
              .map((one) => ({
                ...one,
                changed: null,
                chosen: (args.tools as string[]).includes(one.name),
              })),
          };
        });
      case "app_remove":
        this.list = this.list.filter((one) => one.id !== id);
        return this.dto();
      case "app_log":
        return this.log;
      case "app_sizes":
        return this.sizes;
      case "apps_here":
        return this.here.get(conversation) ?? [];
      case "app_switch": {
        const rest = (this.here.get(conversation) ?? []).filter((one) => one !== id);
        const now = args.on === true ? [...rest, id] : rest;
        this.here.set(conversation, now);
        return now;
      }
      case "app_permit":
        return null;
      default:
        throw new Error(`orden desconocida: ${command}`);
    }
  }
}
