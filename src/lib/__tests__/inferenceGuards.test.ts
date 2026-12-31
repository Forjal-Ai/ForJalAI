/**
 * Pruebas de regresión del contrato de serialización IPC (Fase 2.1E.3B.5.2).
 *
 * Los fixtures son payloads JSON **reales**: cadenas que se parsean tal cual
 * llegan por `invoke` o por el canal `basalt://inference`, y que coinciden con
 * las aserciones exactas de las pruebas Rust
 * (`src-tauri/src/engines/chat_ipc/tests.rs`, sección «Serialización real del
 * contrato IPC»). Si Rust renombra un campo, aquí falla la guard; si
 * TypeScript cambia lo que lee, falla aquí. La única fuente de verdad es el
 * JSON del cable.
 *
 * El fallo real que originó esta fase: `ChatSendAck` serializaba
 * `{"request_id": …}` y los eventos llevaban `request_id`/`profile_id`/
 * `chat_id`/`finish_reason`. El `invoke` devolvía un objeto perfectamente
 * válido y el worker emitía, pero `isChatSendAck` no encontraba `requestId` y
 * el controlador cerraba el turno con «ipcRejected — Respuesta de envío no
 * reconocida (sin requestId)», mientras las guards del canal descartaban todos
 * los eventos.
 */

import { describe, expect, it } from "vitest";
import {
  asChatIpcError,
  isChatCancelResult,
  isChatSendAck,
  isInferenceEvent,
  isTerminalEventType,
} from "../inference";
import type { ChatSendAckDto } from "../inference";

/** JSON del cable, parseado tal y como lo entrega Tauri. */
function wire(payload: string): unknown {
  return JSON.parse(payload);
}

/** Los diez eventos del canal, tal y como los emite Rust (camelCase). */
const EVENTOS_REALES: readonly string[] = [
  '{"type":"started","requestId":"inf-1","profileId":"perfil-1"}',
  '{"type":"meta","requestId":"inf-1","index":1,"chatId":"chat-1","model":"Qwen3.8-Flash-Next UD-IQ2_XS","created":1795899167}',
  '{"type":"delta","requestId":"inf-1","index":2,"text":"Hola","reasoningContent":"pienso"}',
  '{"type":"metrics","requestId":"inf-1","index":3,"usage":{"promptTokens":5,"completionTokens":7,"totalTokens":12},"timings":{"promptMs":12.5,"promptPerSecond":400,"promptPerTokenMs":2.5,"predictedMs":1536,"predictedPerSecond":26,"predictedPerTokenMs":38.5}}',
  '{"type":"finish","requestId":"inf-1","index":4,"reason":"stop"}',
  '{"type":"result","requestId":"inf-1","content":"Respuesta","reasoningContent":null,"model":"Qwen3.8-Flash-Next UD-IQ2_XS","finishReason":"stop","usage":{"promptTokens":5,"completionTokens":7,"totalTokens":12}}',
  '{"type":"completed","requestId":"inf-1"}',
  '{"type":"cancelled","requestId":"inf-1"}',
  '{"type":"failed","requestId":"inf-1","code":"streamIncomplete","message":"El flujo terminó sin [DONE]"}',
  '{"type":"disconnected","requestId":"inf-1"}',
];

/**
 * El mismo canal con el contrato roto (lo que Rust emitía antes de la
 * corrección): discriminantes correctos, campos en snake_case. Ninguno puede
 * aceptarse: sería aceptar datos incompletos interpretados a medias.
 */
const EVENTOS_CON_CONTRATO_ROTO: readonly string[] = [
  '{"type":"started","request_id":"inf-1","profile_id":"perfil-1"}',
  '{"type":"meta","request_id":"inf-1","index":1,"chat_id":"chat-1","model":"m","created":null}',
  '{"type":"delta","request_id":"inf-1","index":2,"text":"Hola","reasoning_content":"pienso"}',
  '{"type":"metrics","request_id":"inf-1","index":3,"usage":{"promptTokens":5,"completionTokens":7,"totalTokens":12},"timings":null}',
  '{"type":"finish","request_id":"inf-1","index":4,"reason":"stop"}',
  '{"type":"result","request_id":"inf-1","content":"R","reasoning_content":null,"model":null,"finish_reason":"stop","usage":null}',
  '{"type":"completed","request_id":"inf-1"}',
  '{"type":"cancelled","request_id":"inf-1"}',
  '{"type":"failed","request_id":"inf-1","code":"timeout","message":"sin respuesta"}',
  '{"type":"disconnected","request_id":"inf-1"}',
];

describe("regresión del contrato de serialización IPC (2.1E.3B.5.2)", () => {
  it("acepta el ack real de `basalt_chat_send` (requestId, jamás request_id)", () => {
    const ack = wire('{"requestId":"inf-7"}');
    expect(isChatSendAck(ack)).toBe(true);
    const confirmada = ack as ChatSendAckDto;
    expect(confirmada.requestId).toBe("inf-7");
  });

  it("rechaza el ack con el contrato roto: es literalmente el fallo reportado", () => {
    // Con este payload el backend aceptó la petición y el worker emite, pero
    // el frontend no puede correlacionarla: el turno se declara fallado.
    expect(isChatSendAck(wire('{"request_id":"inf-7"}'))).toBe(false);
    expect(isChatSendAck(undefined)).toBe(false);
    expect(isChatSendAck({})).toBe(false);
    expect(isChatSendAck({ requestId: 7 })).toBe(false);
  });

  it("acepta los diez eventos reales del canal, incluidos los terminales", () => {
    for (const payload of EVENTOS_REALES) {
      expect(isInferenceEvent(wire(payload)), `evento real rechazado: ${payload}`).toBe(true);
    }
    for (const type of ["completed", "cancelled", "failed", "disconnected"]) {
      expect(isTerminalEventType(type)).toBe(true);
    }
    expect(isTerminalEventType("timeout")).toBe(false);
  });

  it("rechaza los diez eventos con el contrato roto (antes no pasaba ninguno)", () => {
    for (const payload of EVENTOS_CON_CONTRATO_ROTO) {
      // Clave inexistente para la guard → descarte declarado. Esto es lo que
      // producía «eventos descartados» y turnos sin terminal en la UI real.
      expect(isInferenceEvent(wire(payload)), `evento roto aceptado: ${payload}`).toBe(false);
    }
  });

  it("un delta puede traer solo contenido o solo razonamiento, ambos camelCase", () => {
    expect(
      isInferenceEvent(wire('{"type":"delta","requestId":"inf-1","index":1,"text":"Hola"}')),
    ).toBe(true);
    expect(
      isInferenceEvent(
        wire('{"type":"delta","requestId":"inf-1","index":1,"reasoningContent":"pienso"}'),
      ),
    ).toBe(true);
    // Delta vacío y delta solo con la clave del contrato roto: violación
    // declarada, nunca contenido inventado.
    expect(isInferenceEvent(wire('{"type":"delta","requestId":"inf-1","index":1}'))).toBe(false);
    expect(
      isInferenceEvent(
        wire('{"type":"delta","requestId":"inf-1","index":1,"reasoning_content":""}'),
      ),
    ).toBe(false);
  });

  it("`result` exige reasoningContent serializado (null sí, ausente no)", () => {
    // Rust lo emite siempre: `null` = el motor no separó razonamiento.
    expect(
      isInferenceEvent(
        wire(
          '{"type":"result","requestId":"inf-1","content":"R","reasoningContent":null,"model":null,"finishReason":null,"usage":null}',
        ),
      ),
    ).toBe(true);
    // Ausente (el contrato roto lo omitía por llamarse `reasoning_content`):
    // el frontend no distingue «sin razonamiento» de «dato no leído».
    expect(
      isInferenceEvent(
        wire('{"type":"result","requestId":"inf-1","content":"R","model":null,"finishReason":null,"usage":null}'),
      ),
    ).toBe(false);
    expect(
      isInferenceEvent(
        wire('{"type":"result","requestId":"inf-1","content":"R","reasoning_content":null,"model":null,"finishReason":null,"usage":null}'),
      ),
    ).toBe(false);
  });

  it("acepta el resultado de cancelación real y rechaza su forma snake_case", () => {
    expect(
      isChatCancelResult(wire('{"requestId":"inf-4","outcome":"alreadyCompleted"}')),
    ).toBe(true);
    expect(isChatCancelResult(wire('{"requestId":"inf-4","outcome":"cancelled"}'))).toBe(true);
    expect(isChatCancelResult(wire('{"request_id":"inf-4","outcome":"cancelled"}'))).toBe(false);
    expect(
      isChatCancelResult(wire('{"requestId":"inf-4","outcome":"already_completed"}')),
    ).toBe(false);
  });

  it("traduce el error estructurado real y conserva su código estable", () => {
    expect(
      asChatIpcError(
        wire('{"code":"inferenceActive","message":"Ya hay una inferencia en curso"}'),
      ),
    ).toEqual({ code: "inferenceActive", message: "Ya hay una inferencia en curso" });
    // Una cadena suelta de Tauri se declara con código del transporte.
    expect(asChatIpcError("boom")).toEqual({ code: "ipcRejected", message: "boom" });
    // Un objeto sin `message` no es el contrato: se declara, no se rellena.
    expect(asChatIpcError({ code: "nope" })).toBeNull();
  });
});
