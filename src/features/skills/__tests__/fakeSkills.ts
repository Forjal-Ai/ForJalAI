/**
 * Las órdenes de habilidades de Rust, en memoria. Hace lo justo para que la interfaz
 * vea lo que vería: las comprobaciones de verdad se prueban en Rust
 * (`protected/skills/tests.rs`).
 */
import type {
  FoundSkillDto,
  ProjectSkillDto,
  SkillChangesDto,
  SkillDto,
  SkillPlace,
  SkillsHereDto,
  SkillViewDto,
  SwitchDto,
} from "../../../lib/skills";

export const skill = (name: string, more: Partial<SkillDto> = {}): SkillDto => ({
  name,
  description: `Hace ${name}. Úsala cuando pidan ${name}.`,
  compatibility: null,
  origin: { kind: "written" },
  files: ["SKILL.md"],
  warnings: [],
  leftOut: 0,
  fingerprint: `huella-${name}`,
  tokens: 60,
  whole: true,
  original: "own",
  conversations: 0,
  projects: 0,
  ...more,
});

export const view = (name: string, more: Partial<SkillViewDto> = {}): SkillViewDto => {
  const text = `---\nname: ${name}\ndescription: Hace ${name}.\n---\n\n# ${name}\n\nPaso uno.\n`;
  return {
    name,
    description: `Hace ${name}. Úsala cuando pidan ${name}.`,
    compatibility: null,
    text,
    body: `# ${name}\n\nPaso uno.`,
    files: [{ path: "SKILL.md", bytes: 120, text, cut: false }],
    warnings: [],
    leftOut: 0,
    fingerprint: `huella-${name}`,
    tokens: 60,
    from: null,
    replaces: false,
    ...more,
  };
};

export const found = (name: string, more: Partial<FoundSkillDto> = {}): FoundSkillDto => ({
  name,
  description: `Hace ${name}.`,
  from: `D:\\Skills\\${name}`,
  known: false,
  problem: null,
  ...more,
});

const keyOf = ({ kind, id }: SkillPlace): string => `${kind}:${id}`;

export class FakeSkills {
  list: SkillDto[] = [];
  /** Lo encendido, por sitio (`conversation:c1`). */
  on = new Map<string, SwitchDto[]>();
  fromProject: ProjectSkillDto[] = [];
  /** Lo que hay donde se mire; `null` = se cancela la ventana. */
  found: FoundSkillDto[] | null = [];
  views: Record<string, SkillViewDto> = {};
  changes: SkillChangesDto | null = null;
  /** Órdenes que fallan, con su motivo. */
  fails: Record<string, unknown> = {};
  /** Lo que se ha pedido, en orden. */
  readonly calls: { command: string; args: Record<string, unknown> }[] = [];

  of(command: string): Record<string, unknown>[] {
    return this.calls.filter((call) => call.command === command).map((call) => call.args);
  }

  private here(place: SkillPlace): SkillsHereDto {
    return {
      on: this.on.get(keyOf(place)) ?? [],
      fromProject: place.kind === "project" ? this.fromProject : [],
    };
  }

  /** Lo que hace Rust al empezar el turno con lo que se encendió antes. */
  begin(conversationId: string, switches: readonly SwitchDto[]): void {
    const key = `conversation:${conversationId}`;
    this.on.set(key, [...(this.on.get(key) ?? []), ...switches]);
  }

  /** `undefined` = no es una orden suya. */
  answer(command: string, args: Record<string, unknown>): unknown {
    if (!/^(skills?|project_skill)_/.test(command)) return undefined;
    this.calls.push({ command, args });
    if (command in this.fails) throw this.fails[command];
    const name = args.name as string;
    switch (command) {
      case "skills_list":
        return args.compare === true
          ? this.list
          : this.list.map((one) => (one.original === "own" ? one : { ...one, original: "unknown" }));
      case "skills_look":
        return this.found;
      case "skill_preview":
        return this.views[this.found![args.index as number]!.name];
      case "skill_add": {
        const added = Object.values(this.views).find(
          ({ fingerprint }) => fingerprint === args.fingerprint,
        )!;
        const origin = { kind: "folder" as const, path: added.from ?? "" };
        this.list = [
          ...this.list.filter((one) => one.name !== added.name),
          skill(added.name, { origin, original: "same", warnings: added.warnings }),
        ];
        return this.list;
      }
      case "skill_write": {
        const input = args.input as { name: string; description: string };
        this.list = [
          ...this.list.filter((one) => one.name !== input.name),
          skill(input.name, { description: input.description }),
        ];
        return this.list;
      }
      case "skill_view":
        return this.views[name] ?? view(name);
      case "project_skill_view":
        return this.views[args.path as string];
      case "skill_compare":
        return this.changes;
      case "skill_settle":
        this.list = this.list.map((one) =>
          one.name === name ? { ...one, whole: true, original: "same" } : one,
        );
        return this.list;
      case "skill_remove":
        this.list = this.list.filter((one) => one.name !== name);
        return this.list;
      case "skills_here":
        return this.here(args.place as SkillPlace);
      case "skill_switch": {
        const place = args.place as SkillPlace;
        const wanted = args.switch as SwitchDto;
        const others = this.here(place).on.filter((one) => one.name !== wanted.name);
        this.on.set(keyOf(place), args.on === true ? [...others, wanted] : others);
        return this.here(place);
      }
      default:
        throw new Error(`orden de habilidades sin imitar: ${command}`);
    }
  }
}
