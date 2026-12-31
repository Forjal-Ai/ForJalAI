/**
 * ¿Puede ver el modelo la imagen que se le va a mandar? (T13). Lógica pura.
 *
 * Un modelo que ve necesita un archivo aparte, que se baja la primera vez, y arrancar con él. En
 * las tarjetas grandes va siempre con el modelo; en las pequeñas lo frenaría, y solo se carga
 * cuando hay una imagen.
 */
import type { ProfileVisionDto } from "../../lib/vision";
import type { ModelChoice } from "./useModelSwitch";

export type Sight =
  /** No hay imágenes, o las ve: se envía sin más. */
  | { readonly kind: "fine" }
  /** Aún no se sabe qué modelos ven. */
  | { readonly kind: "checking" }
  /** Ve, pero hay que cargarlo para que vea. */
  | { readonly kind: "load"; readonly choice: ModelChoice }
  /** Se ha intentado cargar para que vea, y no ve. */
  | { readonly kind: "failed"; readonly choice: ModelChoice }
  /** Le falta el archivo. */
  | { readonly kind: "missing"; readonly choice: ModelChoice; readonly vision: ProfileVisionDto }
  | {
      readonly kind: "downloading";
      readonly choice: ModelChoice;
      readonly done: number;
      readonly total: number;
    }
  /** No ve. `other`: uno de los suyos que sí. */
  | {
      readonly kind: "blind";
      readonly model: string;
      readonly other: { readonly choice: ModelChoice; readonly vision: ProfileVisionDto } | null;
    };

const FINE: Sight = { kind: "fine" };

export interface SightInput {
  /** Hay imágenes en la pregunta que se escribe. */
  readonly attached: boolean;
  /** Y en las de antes de la conversación. */
  readonly before: boolean;
  /** El que va a contestar: el cargado, el que viene o el que se cargará. */
  readonly answering: ModelChoice | null;
  /** Está cargado, y ve. */
  readonly sees: boolean;
  /** Ya se ha intentado cargar para que viera. */
  readonly tried: boolean;
  /** `null` = no se sabe todavía, o no se sabe qué perfiles hay. */
  readonly visions: readonly ProfileVisionDto[] | null;
  readonly choices: readonly ModelChoice[];
  /** El archivo que se está bajando ahora. */
  readonly downloading: { packId: string; done: number; total: number } | null;
}

export function sightOf(input: SightInput): Sight {
  const { attached, before, answering, sees, tried, visions, choices, downloading } = input;
  if ((!attached && !before) || sees) return FINE;
  // Las de antes no son motivo para no contestar: al modelo se le dice que las había.
  if (visions === null) return attached ? { kind: "checking" } : FINE;
  if (answering === null) return FINE;
  const visionOf = ({ profileId }: ModelChoice) =>
    visions.find((vision) => vision.profileId === profileId);
  const own = visionOf(answering);
  if (own === undefined) {
    if (!attached) return FINE;
    const others = choices
      .filter(({ profileId }) => profileId !== answering.profileId)
      .flatMap((choice) => {
        const vision = visionOf(choice);
        return vision === undefined ? [] : [{ choice, vision }];
      });
    // Mejor uno que ya pueda, y de esos, el que mejor lea.
    const merit = ({ vision }: { vision: ProfileVisionDto }) =>
      (vision.ready ? 2 : 0) + (vision.smallPrint ? 1 : 0);
    const other = others.sort((a, b) => merit(b) - merit(a))[0] ?? null;
    return { kind: "blind", model: answering.model, other };
  }
  if (own.ready) {
    if (tried) return attached ? { kind: "failed", choice: answering } : FINE;
    return { kind: "load", choice: answering };
  }
  if (!attached) return FINE;
  if (downloading?.packId === own.packId) {
    const { done, total } = downloading;
    return { kind: "downloading", choice: answering, done, total };
  }
  return { kind: "missing", choice: answering, vision: own };
}

/** «Ornith», de «Ornith 1.5 9B» o de «Ornith-1.5-9B-Q4_K_M»: para una frase corta. */
export const shortModel = (model: string): string =>
  /^(.*?[^\s_-])[\s_-]+\d/.exec(model)?.[1] ?? model;

/** Hasta que el usuario decida algo, la pregunta no puede salir. */
export const needsDecision = ({ kind }: Sight): boolean =>
  kind === "missing" || kind === "blind" || kind === "failed";

/** Ya se puede cargar: antes hay que saber si ve, o tener el archivo. */
export const canLoadNow = ({ kind }: Sight): boolean => kind === "fine" || kind === "load";

/** El mensaje puede quedarse esperando: se resuelve solo. */
export const isOnItsWay = ({ kind }: Sight): boolean =>
  kind === "load" || kind === "downloading" || kind === "checking";
