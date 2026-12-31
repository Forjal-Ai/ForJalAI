/**
 * Cada palabra que llega del motor cambia el estado, y repintar con cada una es
 * volver a interpretar todo el texto: con un modelo rápido (70 por segundo) y
 * una respuesta larga, la pantalla llegaba a ocupar un núcleo del procesador,
 * el mismo que necesita el modelo (medido en T6, fase 5d).
 *
 * Aquí se agrupan SOLO los avisos en los que lo único que ha pasado es que el
 * texto ha crecido. Todo lo demás —empezar, la primera palabra, acabar, un
 * error, otra conversación— se avisa al momento y con todo el texto recibido.
 */
import type {
  ChatMessageDto,
  ConversationController,
  ConversationSnapshot,
} from "./inferenceController";

/** Unas doce veces por segundo: el ojo lo ve seguido. */
export const PAINT_EVERY_MS = 80;
/** Interpretar el texto cuesta según lo largo que es: se espacia igual, y así no pasa
 *  de la sexta parte de un núcleo ni con lo más largo que se guarda (262.144 letras,
 *  medio segundo cada vez). */
const MS_PER_CHARACTER = 1 / 100;
const PAINT_AT_LEAST_EVERY_MS = 3_000;

const LIVE_TEXT: ReadonlySet<string> = new Set(["content", "reasoningContent", "deltaCount"]);
const OF_CONVERSATION: ReadonlySet<string> = new Set(["messages", "updatedAtMs"]);

function sameBut<T extends object>(before: T, after: T, except: ReadonlySet<string>): boolean {
  return (Object.keys(after) as (keyof T & string)[]).every(
    (key) => except.has(key) || before[key] === after[key],
  );
}

/** La pareja que cambia en dos listas iguales por lo demás; `null` si cambia
 *  otra cosa (o nada). */
function onlyChange<T>(before: readonly T[], after: readonly T[]): readonly [T, T] | null {
  if (before.length !== after.length) return null;
  const changed = after.flatMap((item, index) => (item === before[index] ? [] : [index]));
  return changed.length === 1 ? [before[changed[0]], after[changed[0]]] : null;
}

const written = (message: ChatMessageDto): number =>
  message.role === "assistant"
    ? message.content.length + (message.reasoningContent?.length ?? 0)
    : 0;

/** Lo que lleva escrito la respuesta si solo ha crecido su texto; si no, `null`. */
export function grownText(before: ConversationSnapshot, after: ConversationSnapshot): number | null {
  if (
    !sameBut(before, after, new Set(["conversations", "persistence"])) ||
    !sameBut(before.persistence, after.persistence, new Set())
  ) {
    return null;
  }
  const conversation = onlyChange(before.conversations, after.conversations);
  if (conversation === null || !sameBut(conversation[0], conversation[1], OF_CONVERSATION)) return null;
  const message = onlyChange(conversation[0].messages, conversation[1].messages);
  if (message === null || !sameBut(message[0], message[1], LIVE_TEXT)) return null;
  const [old, now] = message;
  if (old.role !== "assistant" || now.role !== "assistant") return null;
  // De «esperando» a la primera palabra, o de pensar a contestar: se ve ya.
  if ((old.content === "") !== (now.content === "")) return null;
  if ((old.reasoningContent ?? "") === "" && (now.reasoningContent ?? "") !== "") return null;
  return written(now);
}

/** `controller.subscribe`, con los avisos de texto agrupados. */
export function pacedSubscribe(
  controller: Pick<ConversationController, "subscribe" | "getSnapshot">,
): (onChange: () => void) => () => void {
  return (onChange) => {
    let painted = controller.getSnapshot();
    let paintedAt = -Infinity;
    let timer: ReturnType<typeof setTimeout> | null = null;
    const paint = () => {
      if (timer !== null) clearTimeout(timer);
      timer = null;
      painted = controller.getSnapshot();
      paintedAt = performance.now();
      onChange();
    };
    const unsubscribe = controller.subscribe(() => {
      const length = grownText(painted, controller.getSnapshot());
      if (length === null) return paint();
      if (timer !== null) return undefined;
      const every = Math.min(PAINT_AT_LEAST_EVERY_MS, PAINT_EVERY_MS + length * MS_PER_CHARACTER);
      const wait = paintedAt + every - performance.now();
      if (wait <= 0) return paint();
      timer = setTimeout(paint, wait);
      return undefined;
    });
    return () => {
      if (timer !== null) clearTimeout(timer);
      unsubscribe();
    };
  };
}
