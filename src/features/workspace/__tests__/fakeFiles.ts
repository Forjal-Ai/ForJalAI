/**
 * El lector de archivos de Rust, en memoria (T13). Hace lo justo para que la interfaz vea lo
 * que vería: lo de verdad se prueba en Rust (`documents` y `protected/documents`).
 */
import type {
  AttachmentDto,
  AttachmentFactsDto,
  DocumentFactsDto,
  FileDto,
  ImageDto,
  ReadDocumentDto,
  ReadProgress,
} from "../../../lib/attachments";
import type { ProfileVisionDto } from "../../../lib/vision";

export const documentFacts = (
  name: string,
  more: Partial<DocumentFactsDto> = {},
): DocumentFactsDto => ({
  name,
  format: "pdf",
  unit: "page",
  parts: 3,
  letters: 6_000,
  scanned: 0,
  unread: 0,
  cut: false,
  tables: [],
  ...more,
});

export const sheetFacts = (name: string, rows: number): DocumentFactsDto =>
  documentFacts(name, {
    format: "sheet",
    unit: "part",
    parts: 0,
    letters: rows * 40,
    tables: [{ name: "Hoja1", rows, columns: 4 }],
  });

export const attachment = (
  id: string,
  name: string,
  facts: Partial<AttachmentFactsDto> = {},
  format = "pdf",
): FileDto => ({
  id,
  kind: "document",
  name,
  format,
  bytes: 1_000,
  facts: { documents: [documentFacts(name)], skipped: [], ...facts },
});

export const image = (id: string, name: string, width = 640, height = 480): ImageDto => ({
  id,
  kind: "image",
  name,
  format: "png",
  bytes: 5_000,
  facts: { width, height },
});

interface Gate {
  readonly open: () => void;
  readonly wait: Promise<void>;
}

/** La descarga de lo que le hace ver a un modelo. */
interface Getting {
  readonly packId: string;
  readonly total: number;
  done: number;
  readonly resolve: (report: unknown) => void;
  readonly reject: (reason: unknown) => void;
}

export class FakeFiles {
  getting: Getting | null = null;
  /** Lo que se ha pedido bajar. */
  readonly asked: string[] = [];
  /** Por qué no se puede bajar. */
  refuseDownload: string | null = null;
  /** Lo que se ha dado a leer, en orden. */
  readonly read: { name: string; text: string }[] = [];
  /** Lo que se cuenta de cada uno, por su nombre. */
  facts: Record<string, Partial<AttachmentFactsDto>> = {};
  /** Los que no se pueden leer: el código de su motivo. */
  problems: Record<string, string> = {};
  /** Cómo va cada uno de los que se están leyendo. */
  progress: Record<string, ReadProgress> = {};
  /** Lo leído de cada uno, para verlo; sin él, ya no está. */
  texts: Record<string, ReadDocumentDto> = {};
  /** Los perfiles que ven imágenes. */
  visions: ProfileVisionDto[] = [];
  /** Las imágenes cuyas letras se han leído, y lo que medían. */
  readonly letters: string[] = [];
  readonly stopped: string[] = [];
  /** Se le pide parar cuando ya había acabado. */
  tooLateToStop = false;
  readonly dropped: string[] = [];
  /** Lo que se ha pedido ver: conversación, adjunto y documento. */
  readonly shown: unknown[] = [];
  private readonly known = new Map<string, AttachmentDto>();
  private readonly gates = new Map<string, Gate>();
  private readonly tickets = new Map<string, string>();
  private next = 1;

  /** Ese archivo no acaba de leerse hasta que se diga. */
  hold(name: string): () => void {
    let open = (): void => {};
    const wait = new Promise<void>((resolve) => (open = resolve));
    this.gates.set(name, { open, wait });
    return open;
  }

  /** El adjunto con ese identificador, si se ha leído. */
  ready(id: string): AttachmentDto | undefined {
    return this.known.get(id);
  }

  /** Acaba la descarga: ese modelo ya puede ver. */
  finishDownload(): void {
    const { packId, total, resolve } = this.getting!;
    this.getting = null;
    this.visions = this.visions.map((one) => (one.packId === packId ? { ...one, ready: true } : one));
    resolve({
      packId,
      file: "mmproj.gguf",
      path: "D:\\m\\mmproj.gguf",
      sizeBytes: total,
      sha256: "a".repeat(64),
      outcome: "downloaded",
      resumedFromBytes: 0,
      restartedFromZero: false,
      downloadedBytes: total,
      networkMs: 1,
      averageBytesPerSec: 1,
      headerCheck: { kind: "verified" },
    });
  }

  private downloadStatus(): unknown {
    const { packId, done, total } = this.getting!;
    return {
      active: {
        target: {
          variantId: "llama-cpp:x",
          engineId: "llama-cpp",
          modelName: "Ornith 1.5 9B",
          label: "Ornith 1.5 9B Q4_K_M",
          vision: true,
        },
        startedAtMs: 1,
        basalt: {
          packId,
          phase: "downloading",
          doneBytes: done,
          totalBytes: total,
          resumedFromBytes: 0,
          speedBytesPerSec: 1,
          etaSeconds: null,
          observedAtMs: 1,
        },
        strata: null,
      },
      last: null,
      flow: null,
    };
  }

  /** Uno que ya estaba guardado con su pregunta. */
  keep(file: AttachmentDto): void {
    this.known.set(file.id, file);
  }

  answer(command: string, args: unknown, options?: { headers?: Record<string, string> }): unknown {
    const input = args as Record<string, unknown>;
    switch (command) {
      case "attachment_read":
        return this.readOne(args as Uint8Array, options?.headers ?? {});
      case "attachment_image": {
        const file = image(`imagen-${this.next++}`, decodeURIComponent(options!.headers!["x-name"]!));
        this.known.set(file.id, file);
        return Promise.resolve(file);
      }
      case "attachment_picture":
        return Promise.resolve(new Uint8Array([1, 2, 3]).buffer);
      case "llama_vision_profiles":
        return Promise.resolve(this.visions);
      case "basalt_model_download": {
        const packId = String(input.packId);
        this.asked.push(packId);
        if (this.refuseDownload !== null) return Promise.reject(this.refuseDownload);
        const total = this.visions.find((one) => one.packId === packId)!.bytes;
        return new Promise((resolve, reject) => {
          this.getting = { packId, total, done: 0, resolve, reject };
        });
      }
      case "basalt_model_download_cancel":
        this.getting?.reject({ code: "cancelled", message: { code: "x", params: {} }, resumable: true });
        this.getting = null;
        return Promise.resolve(true);
      case "model_downloads_status":
        return this.getting === null ? undefined : Promise.resolve(this.downloadStatus());
      case "attachment_progress": {
        const name = this.tickets.get(String(input.ticket));
        return Promise.resolve(name === undefined ? null : (this.progress[name] ?? null));
      }
      case "attachment_stop": {
        const name = this.tickets.get(String(input.ticket)) ?? "";
        this.stopped.push(name);
        if (!this.tooLateToStop) this.problems[name] = "stopped";
        this.gates.get(name)?.open();
        return Promise.resolve(null);
      }
      case "attachment_drop":
        this.dropped.push(String(input.id));
        this.known.delete(String(input.id));
        return Promise.resolve(null);
      case "attachment_text":
        this.shown.push([input.conversationId, input.id, input.document]);
        return Promise.resolve(this.texts[`${String(input.id)}/${String(input.document)}`] ?? null);
      default:
        return undefined;
    }
  }

  private async readOne(
    bytes: Uint8Array,
    headers: Record<string, string>,
  ): Promise<AttachmentDto> {
    const name = decodeURIComponent(headers["x-name"]!);
    const ticket = headers["x-ticket"]!;
    const size = headers["x-size"];
    if (size === undefined) this.read.push({ name, text: new TextDecoder().decode(bytes) });
    else this.letters.push(`${name} ${size}`);
    this.tickets.set(ticket, name);
    await this.gates.get(name)?.wait;
    this.tickets.delete(ticket);
    const problem = this.problems[name];
    if (problem !== undefined) throw { code: `attachment.problem.${problem}`, params: { name } };
    const sheet = /\.(xlsx|csv)$/.test(name);
    const file = attachment(
      `archivo-${this.next++}`,
      name,
      this.facts[name] ?? (sheet ? { documents: [sheetFacts(name, 1_200)] } : {}),
      name.endsWith(".zip") ? "zip" : sheet ? "sheet" : "pdf",
    );
    this.known.set(file.id, file);
    return file;
  }
}
