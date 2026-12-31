/**
 * Pruebas de INTEGRACIÓN del runtime del AI Workspace con la ruta protegida
 * oficial (T0.I6).
 *
 * Alcance DECLARADO: atraviesan los componentes REALES de la capa TypeScript
 * de la integración —`ProtectedWorkspaceRuntime` (confirmación automática,
 * historial de verificación, recuperación, guardas), `ConversationController`
 * (modo memoria: correlación de eventos, fases del turno, exclusividad),
 * `SessionTurnGateway` (cliente fino del contrato), `ProtectedIpcTransport`
 * (mapeo + guardas + `Channel` por petición) y el mapeo/admisión puros—. La
 * ÚNICA pieza simulada es la frontera IPC: un backend falso en memoria que
 * replica el comportamiento OBSERVABLE de la ruta protegida (comandos
 * `protected_*`, perfil gestionado EXIGIDO, par de mensajes, exclusión de
 * admisión, rastreo del par, vínculo terminal↔desenlace real, abandono con
 * re-lectura, reconciliación preservante, persister de progreso del backend
 * durante el streaming).
 *
 * Las GARANTÍAS de dominio del backend (autoridad, admisión, destino
 * verificado contra el supervisor, terminal, persistencia incremental real,
 * reconciliación preservante, progreso tardío sobre registros terminales)
 * viven en Rust y se demuestran con SQLite real y el motor HTTP/SSE de
 * pruebas en `src-tauri/src/protected/tests.rs`. Aquí se fija el CONTRATO DE
 * LA INTEGRACIÓN: qué llama el frontend, con qué datos y en qué orden, y qué
 * declara ante cada desenlace.
 *
 * DIFERENCIA CLAVE con la ruta experimental: el perfil del turno NO lo estampa
 * la ruta (su estado declarado no lleva `turnProfileId`); lo alimenta el
 * supervisor (puente de producción) vía `controller.setProfileId`, y el
 * backend lo verifica contra el store y la vinculación viva al admitir. Las
 * pruebas fijan eso: sin perfil no hay envío, y con perfil el `turn.begin` lo
 * conserva.
 */

import { describe, expect, it } from "vitest";

import { PROTECTED_RECOVERY_ERROR_CODE } from "../protectedWorkspace";
import {
  delta,
  meta,
  metrics,
  TEST_MODEL_ID,
} from "./inferenceTestKit";
import { isTerminalStoredStatus, type MessageRecordDto } from "../storage";
import {
  FAKE_MANAGED_PROFILE_ID,
  makeProtectedRuntime,
  memoryAssistant,
  restartOn,
  until,
  waitForRoute,
  waitForStoredLoad,
} from "./protectedWorkspaceTestKit";

/** El contenido completo que el worker del doble protegido emite (fragmentos
 *  `["Hola", ", ", "mundo", " protegido", "."]`). */
const FULL_PROTECTED_CONTENT = "Hola, mundo protegido.";

/** Arranca el runtime protegido, espera la lectura de estado y FIJA el perfil
 *  gestionado (simulando el puente del supervisor: `controller.setProfileId`).
 *  Devuelve el id de la conversación creada y activa. */
async function startWithProfile(
  runtime: ReturnType<typeof makeProtectedRuntime>["runtime"],
): Promise<string> {
  runtime.start();
  await waitForRoute(runtime);
  // El perfil lo alimenta el supervisor (no la ruta): se fija en el
  // controlador, igual que haría `SupervisorInferenceBridge` en producción.
  runtime.controller.setProfileId(FAKE_MANAGED_PROFILE_ID);
  await runtime.createConversation();
  return runtime.controller.getSnapshot().activeConversationId!;
}

describe("ProtectedWorkspaceRuntime — ruta protegida y perfil del supervisor", () => {
  it("start() lee el estado declarado una sola vez (StrictMode: idempotente)", async () => {
    const { runtime, backend } = makeProtectedRuntime();
    runtime.start();
    // Doble lectura (StrictMode): idempotente, un solo invoke de estado.
    runtime.start();
    await waitForRoute(runtime);
    const snapshot = runtime.getSnapshot();
    expect(snapshot.routeError).toBeNull();
    expect(snapshot.routeLoading).toBe(false);
    expect(backend.callCount("protected_status")).toBe(1);
    // El estado declarado es la forma protegida (producción, ventana main).
    expect(snapshot.route?.storageMode).toBe("production");
    expect(snapshot.route?.windowLabel).toBe("main");
    expect(snapshot.route?.active).toBe(true);
    runtime.dispose();
  });

  it("la ruta protegida NO estampa perfil propio: sin perfil no hay envío", async () => {
    const { runtime } = makeProtectedRuntime();
    runtime.start();
    await waitForRoute(runtime);
    // La ruta no fija perfil desde el estado (routeProfileId es null): el
    // controlador queda SIN perfil hasta que el supervisor lo alimente.
    expect(runtime.controller.profileId).toBeNull();
    await runtime.createConversation();
    await expect(
      runtime.controller.sendMessage({ text: "hola" }),
    ).rejects.toMatchObject({ code: "invalidProfile" });
    // El rechazo NO dejó turno ni eventos: la ruta no fue invocada.
    expect(runtime.getSnapshot().turnConfirm).toBeNull();
    runtime.dispose();
  });

  it("refreshStatus() propaga el rechazo del estado con su código íntegro", async () => {
    const { runtime } = makeProtectedRuntime({
      statusReject: { code: "authorityInvalidated", message: "documento no vigente" },
    });
    runtime.start();
    await until(() => runtime.getSnapshot().routeError !== null, "error de estado");
    const snapshot = runtime.getSnapshot();
    expect(snapshot.route).toBeNull();
    expect(snapshot.routeError).toEqual({
      code: "authorityInvalidated",
      message: "documento no vigente",
    });
    runtime.dispose();
  });

  it("el perfil del turno lo aporta el supervisor y el turn.begin lo conserva", async () => {
    const { runtime, backend } = makeProtectedRuntime();
    const conversationId = await startWithProfile(runtime);
    await runtime.controller.sendMessage({ text: "hola" });
    await until(
      () => runtime.getSnapshot().turnConfirm?.phase === "confirmed",
      "confirmación terminal",
    );
    // El `turn.begin` conservó el perfil gestionado (lo verifica Rust contra
    // el supervisor; el frontend jamás aporta puerto/PID/URL).
    const beginCall = backend.lastCall("protected_turn_begin");
    const input = beginCall.args.input as Record<string, unknown>;
    expect(input.profileId).toBe(FAKE_MANAGED_PROFILE_ID);
    // La credencial de sesión y los campos de harness NUNCA viajaron.
    expect(input).not.toHaveProperty("sessionId");
    expect(input).not.toHaveProperty("engineId");
    expect(input).not.toHaveProperty("generation");
    expect(conversationId).toBeTruthy();
    runtime.dispose();
  });

  it("sin perfil no se invoca la ruta: el envío se rechaza antes de IPC", async () => {
    const { runtime, backend } = makeProtectedRuntime();
    runtime.start();
    await waitForRoute(runtime);
    await runtime.createConversation();
    await expect(
      runtime.controller.sendMessage({ text: "hola" }),
    ).rejects.toMatchObject({ code: "invalidProfile" });
    // Cero comandos de turno: la admisión ni siquiera se intentó.
    expect(backend.callCount("protected_turn_begin")).toBe(0);
    runtime.dispose();
  });
});

describe("ProtectedWorkspaceRuntime — conversaciones múltiples", () => {
  it("varias conversaciones independientes: creación, selección y envío", async () => {
    const { runtime, backend } = makeProtectedRuntime();
    runtime.start();
    await waitForRoute(runtime);
    runtime.controller.setProfileId(FAKE_MANAGED_PROFILE_ID);

    await runtime.createConversation("A");
    const conversationA = runtime.controller.getSnapshot().activeConversationId!;
    await runtime.createConversation("B");
    const conversationB = runtime.controller.getSnapshot().activeConversationId!;
    expect(conversationA).not.toBe(conversationB);
    expect(backend.conversations.size).toBe(2);

    // Envío en A (aunque B quede activa): el turno pertenece a SU conversación.
    runtime.selectConversation(conversationB);
    await runtime.controller.sendMessage({
      conversationId: conversationA,
      text: "mensaje en A",
    });
    await until(
      () =>
        runtime.getSnapshot().turnConfirm?.phase === "confirmed" &&
        runtime.getSnapshot().turnConfirm?.conversationId === conversationA,
      "turno de A confirmado",
    );

    // A tiene el par de mensajes; B sigue vacía (sin contaminación).
    const messagesA = backend.conversations.get(conversationA)!.messages;
    expect(messagesA.filter((m) => m.role === "user")).toHaveLength(1);
    expect(messagesA.filter((m) => m.role === "assistant")).toHaveLength(1);
    expect(backend.conversations.get(conversationB)!.messages).toHaveLength(0);
    runtime.dispose();
  });

  it("cambio de conversación durante el streaming: los eventos siguen a SU turno", async () => {
    const { runtime } = makeProtectedRuntime({ interFragmentTicks: 4 });
    const conversationA = await startWithProfile(runtime);
    await runtime.createConversation("B");
    const conversationB = runtime.controller.getSnapshot().activeConversationId!;

    await runtime.controller.sendMessage({ conversationId: conversationA, text: "a" });
    await until(
      () => (memoryAssistant(runtime, conversationA)?.content.length ?? 0) > 0,
      "parcial de A",
    );
    runtime.selectConversation(conversationB);
    await until(
      () => runtime.getSnapshot().turnConfirm?.phase === "confirmed",
      "confirmación de A",
    );
    expect(runtime.getSnapshot().turnConfirm?.conversationId).toBe(conversationA);
    expect(memoryAssistant(runtime, conversationB)).toBeNull();
    runtime.dispose();
  });
});

describe("ProtectedWorkspaceRuntime — streaming y finalización", () => {
  it("persistencia durante el streaming: el backend escribe el progreso", async () => {
    const { runtime, backend } = makeProtectedRuntime({
      persistProgress: true,
      interFragmentTicks: 6,
    });
    const conversationId = await startWithProfile(runtime);

    await runtime.controller.sendMessage({ text: "hola" });
    // A mitad del flujo: la base YA lleva progreso no terminal (lo escribe
    // exclusivamente el persister del backend, bajo autoridad).
    await until(
      () => {
        const assistant = backend
          .conversations.get(conversationId)!
          .messages.find((m) => m.role === "assistant");
        return (
          assistant !== undefined &&
          assistant.content.length > 0 &&
          assistant.status !== null &&
          !isTerminalStoredStatus(assistant.status)
        );
      },
      "progreso persistido a mitad del flujo",
    );
    const partial = backend
      .conversations.get(conversationId)!
      .messages.find((m) => m.role === "assistant")!;
    expect(partial.content.length).toBeGreaterThan(0);
    expect(partial.content.length).toBeLessThan(FULL_PROTECTED_CONTENT.length);
    expect(FULL_PROTECTED_CONTENT.startsWith(partial.content)).toBe(true);

    // Desenlace: cierre terminal automático con el contenido agregado.
    await until(
      () => runtime.getSnapshot().turnConfirm?.phase === "confirmed",
      "confirmación terminal",
    );
    const final = backend
      .conversations.get(conversationId)!
      .messages.find((m) => m.role === "assistant")!;
    expect(final.status).toBe("completed");
    expect(final.content).toBe(FULL_PROTECTED_CONTENT);
    expect(final.reasoningContent).toBe("razonando paso a paso ");
    runtime.dispose();
  });

  it("turno completado: confirmación automática única con métricas reales", async () => {
    const { runtime, backend } = makeProtectedRuntime();
    const conversationId = await startWithProfile(runtime);

    await runtime.controller.sendMessage({ text: "hola" });
    await until(
      () => runtime.getSnapshot().turnConfirm?.phase === "confirmed",
      "confirmación terminal",
    );

    // El usuario NO confirmó nada: la confirmación fue automática y ÚNICA.
    expect(backend.callCount("protected_turn_confirm")).toBe(1);
    const confirmCall = backend.lastCall("protected_turn_confirm");
    const finish = (confirmCall.args.input as { finish: Record<string, unknown> }).finish;
    // El estado declarado se deriva del terminal REAL (vínculo E2) y las
    // métricas viajan del agregado en memoria (nunca inventadas).
    expect(finish.status).toBe("completed");
    expect(finish.modelId).toBe(TEST_MODEL_ID);
    expect(finish.finishReason).toBe("stop");
    expect(finish.usage).toEqual({
      promptTokens: 12,
      completionTokens: 34,
      totalTokens: 46,
    });
    expect(finish.timings).not.toBeNull();
    expect(finish.requestId).toBeNull(); // el gateway sella con el id rastreado

    const assistant = backend
      .conversations.get(conversationId)!
      .messages.find((m) => m.role === "assistant")!;
    expect(assistant.status).toBe("completed");
    expect(assistant.content).toBe(FULL_PROTECTED_CONTENT);
    expect(assistant.requestId).toMatch(/^req-/);
    expect(assistant.usage?.totalTokens).toBe(46);

    // Liberación efectiva: la exclusión quedó liberada y el historial
    // verificado refleja la base (sin candidatos de recuperación).
    expect(backend.hasActiveTurn).toBe(false);
    await until(
      () => {
        const entry = runtime.getSnapshot().history[conversationId];
        return entry !== undefined && entry.status === "ready";
      },
      "historial verificado",
    );
    expect(runtime.getSnapshot().recovery).toHaveLength(0);
    const snapshot = runtime.getSnapshot();
    expect(snapshot.turnConfirm?.terminal).toBe("completed");
    expect(snapshot.turnConfirm?.error).toBeNull();
    expect(snapshot.lastError).toBeNull();
    runtime.dispose();
  });

  it("terminal `failed` del worker: cierre declarado con el error real", async () => {
    const { runtime, backend } = makeProtectedRuntime({ engineError: true });
    const conversationId = await startWithProfile(runtime);

    await runtime.controller.sendMessage({ text: "hola" });
    await until(
      () => runtime.getSnapshot().turnConfirm?.phase === "confirmed",
      "confirmación terminal",
    );
    const assistant = backend
      .conversations.get(conversationId)!
      .messages.find((m) => m.role === "assistant")!;
    expect(assistant.status).toBe("failed");
    expect(assistant.error).toEqual({
      code: "streamAborted",
      message: "el flujo de pruebas se abortó",
    });
    runtime.dispose();
  });
});

describe("ProtectedWorkspaceRuntime — cancelación y recuperación", () => {
  it("cancelación: solicitada → terminal recibido → cierre confirmado → admisión posterior", async () => {
    const { runtime, backend } = makeProtectedRuntime({ interFragmentTicks: 6 });
    const conversationId = await startWithProfile(runtime);

    await runtime.controller.sendMessage({ text: "hola" });
    // Cancelación SOLICITADA a mitad del flujo (la fase `cancelling` es del
    // turno en memoria; la cancelación NO se confirma aquí).
    await until(
      () => (memoryAssistant(runtime, conversationId)?.content.length ?? 0) > 0,
      "parcial antes de cancelar",
    );
    runtime.controller.cancelActive();
    // TERMINAL RECIBIDO: el worker lo emite al desmontarse.
    await until(
      () => runtime.getSnapshot().turnConfirm?.phase === "confirmed",
      "cierre de la cancelación",
    );
    expect(runtime.getSnapshot().turnConfirm?.terminal).toBe("cancelled");
    const assistant = backend
      .conversations.get(conversationId)!
      .messages.find((m) => m.role === "assistant")!;
    expect(assistant.status).toBe("cancelled");
    expect(assistant.content.length).toBeGreaterThan(0);
    expect(assistant.content.length).toBeLessThan(FULL_PROTECTED_CONTENT.length);

    // LIBERACIÓN EFECTIVA: la exclusión se liberó y un turno posterior se
    // admite y completa (la cancelación no dejó la ruta bloqueada).
    expect(backend.hasActiveTurn).toBe(false);
    await runtime.controller.sendMessage({ text: "otra vez" });
    await until(
      () => {
        const confirm = runtime.getSnapshot().turnConfirm;
        return confirm !== null && confirm.phase === "confirmed" && confirm.terminal === "completed";
      },
      "segundo turno completado",
    );
    const messages = backend.conversations.get(conversationId)!.messages;
    expect(messages.filter((m) => m.role === "user")).toHaveLength(2);
    runtime.dispose();
  });

  it("fallo de confirmación terminal: declarado, recuperable y cerrado con abandono + reconciliación", async () => {
    const { runtime, backend } = makeProtectedRuntime({
      confirmReject: { code: "storageBusy", message: "la base rechazó el cierre" },
      confirmRejectOnce: true,
      persistProgress: true,
    });
    const conversationId = await startWithProfile(runtime);

    await runtime.controller.sendMessage({ text: "hola" });
    // La confirmación automática FALLA: se declara (código + mensaje) y el
    // mensaje puede quedar NO terminal en la base.
    await until(
      () => runtime.getSnapshot().turnConfirm?.phase === "failed",
      "fallo de confirmación declarado",
    );
    const failedSnapshot = runtime.getSnapshot();
    expect(failedSnapshot.turnConfirm?.error).toEqual({
      code: "storageBusy",
      message: "la base rechazó el cierre",
    });
    expect(failedSnapshot.lastError?.code).toBe("storageBusy");
    // Candidato de recuperación: el parcial REALMENTE persistido.
    await until(
      () => runtime.getSnapshot().recovery.length > 0,
      "candidato de recuperación",
    );
    const candidate = runtime.getSnapshot().recovery[0];
    expect(candidate.conversationId).toBe(conversationId);
    expect(candidate.hasFailedConfirmPair).toBe(true);
    // La puerta de historial bloquea nuevos turnos sobre esta conversación.
    await expect(
      runtime.controller.sendMessage({ conversationId, text: "otro" }),
    ).rejects.toMatchObject({ code: "historyNeedsReconciliation" });

    // RECUPERACIÓN explícita: abandono honesto + reconciliación con el
    // desenlace LOCAL declarado de ESTA ruta protegida.
    await runtime.recoverTurn(candidate.messageId);
    const recovered = backend
      .conversations.get(conversationId)!
      .messages.find((m) => m.id === candidate.messageId)!;
    expect(recovered.status).toBe("failed");
    expect(recovered.finishReason).toBe("interrupted");
    expect(recovered.error?.code).toBe(PROTECTED_RECOVERY_ERROR_CODE);
    // Los datos almacenados se PRESERVAN (el cierre solo aportó el desenlace).
    expect(recovered.content.length).toBeGreaterThan(0);
    expect(runtime.getSnapshot().recovery).toHaveLength(0);
    expect(runtime.getSnapshot().history[conversationId]?.status).toBe("ready");
    // Y un turno posterior vuelve a ser admisible.
    await runtime.controller.sendMessage({ conversationId, text: "otra vez" });
    await until(
      () => {
        const confirm = runtime.getSnapshot().turnConfirm;
        return confirm !== null && confirm.phase === "confirmed";
      },
      "turno posterior admisible",
    );
    runtime.dispose();
  });

  it("historial con turno interrumpido: la puerta bloquea y la recuperación conserva el parcial", async () => {
    const { runtime, backend } = makeProtectedRuntime();
    runtime.start();
    await waitForRoute(runtime);
    runtime.controller.setProfileId(FAKE_MANAGED_PROFILE_ID);
    await runtime.createConversation();
    const conversationId = runtime.controller.getSnapshot().activeConversationId!;
    // Un turno interrumpido ya persistido (asistente NO terminal) en la base.
    const conversation = backend.conversations.get(conversationId)!;
    conversation.messages.push({
      id: "msg-interrumpido",
      conversationId,
      seq: 1,
      role: "assistant",
      content: "parcial de un turno que murió",
      reasoningContent: null,
      status: "submitting",
      requestId: "req-muerto",
      profileId: FAKE_MANAGED_PROFILE_ID,
      modelId: null,
      finishReason: null,
      error: null,
      usage: null,
      timings: null,
      createdAtMs: 1_700_000_000_000,
    } satisfies MessageRecordDto);
    await runtime.refreshHistory(conversationId);
    expect(runtime.getSnapshot().history[conversationId]).toMatchObject({
      status: "needsReconciliation",
    });
    await expect(
      runtime.controller.sendMessage({ conversationId, text: "otro" }),
    ).rejects.toMatchObject({ code: "historyNeedsReconciliation" });
    const candidate = runtime.getSnapshot().recovery[0];
    expect(candidate.messageId).toBe("msg-interrumpido");
    expect(candidate.content).toBe("parcial de un turno que murió");
    expect(candidate.hasFailedConfirmPair).toBe(false);

    // RECUPERACIÓN del parcial: sólo reconcilia y PRESERVA el contenido
    // persistido (el cierre aporta sólo el desenlace declarado de la ruta).
    await runtime.recoverTurn("msg-interrumpido");
    const recovered = backend
      .conversations.get(conversationId)!
      .messages.find((m) => m.id === "msg-interrumpido")!;
    expect(recovered.status).toBe("failed");
    expect(recovered.finishReason).toBe("interrupted");
    expect(recovered.error?.code).toBe(PROTECTED_RECOVERY_ERROR_CODE);
    expect(recovered.content).toBe("parcial de un turno que murió");
    expect(runtime.getSnapshot().recovery).toHaveLength(0);
    runtime.dispose();
  });
});

describe("ProtectedWorkspaceRuntime — gestión de conversaciones", () => {
  it("creación, renombrado y borrado persistentes (mutaciones protegidas)", async () => {
    const { runtime, backend } = makeProtectedRuntime();
    runtime.start();
    await waitForStoredLoad(runtime, backend);
    await runtime.createConversation("Charla A");
    const conversationId = runtime.controller.getSnapshot().activeConversationId!;
    // Persistido en la base de producción (mutación protegida por Rust).
    expect(backend.conversations.get(conversationId)!.record.title).toBe("Charla A");

    // Renombrado: la base se muta primero; la memoria sólo si el backend lo
    // confirma.
    await runtime.renameConversation(conversationId, "Charla B");
    expect(backend.conversations.get(conversationId)!.record.title).toBe("Charla B");
    expect(
      runtime.controller.getSnapshot().conversations.find((c) => c.id === conversationId)?.title,
    ).toBe("Charla B");

    // Borrado: la fila y sus mensajes dejan de existir en la base y en la
    // memoria.
    await runtime.deleteConversation(conversationId);
    expect(backend.conversations.has(conversationId)).toBe(false);
    expect(
      runtime.controller.getSnapshot().conversations.find((c) => c.id === conversationId),
    ).toBeUndefined();
    runtime.dispose();
  });

  it("un fallo de renombrado se declara y deja la memoria intacta", async () => {
    const { runtime, backend } = makeProtectedRuntime({
      renameReject: { code: "storageUnavailable", message: "base no disponible" },
    });
    runtime.start();
    await waitForStoredLoad(runtime, backend);
    await runtime.createConversation("Charla A");
    const conversationId = runtime.controller.getSnapshot().activeConversationId!;
    await expect(
      runtime.renameConversation(conversationId, "Charla B"),
    ).rejects.toMatchObject({ code: "storageUnavailable" });
    // La memoria NO cambió (la base tampoco: el rechazo fue antes de mutar).
    expect(
      runtime.controller.getSnapshot().conversations.find((c) => c.id === conversationId)?.title,
    ).toBe("Charla A");
    expect(backend.conversations.get(conversationId)!.record.title).toBe("Charla A");
    runtime.dispose();
  });

  it("las conversaciones almacenadas se hidratan al arrancar (superviven entre ejecuciones)", async () => {
    const { runtime, backend } = makeProtectedRuntime();
    runtime.start();
    await waitForStoredLoad(runtime, backend);
    await runtime.createConversation("Sesión 1");
    const firstId = runtime.controller.getSnapshot().activeConversationId!;
    await runtime.controller.setProfileId(FAKE_MANAGED_PROFILE_ID);
    await runtime.controller.sendMessage({ text: "hola" });
    await until(
      () => runtime.getSnapshot().turnConfirm?.phase === "confirmed",
      "turno confirmado",
    );
    runtime.dispose();

    // Reinicio sobre la MISMA base: el listado almacenado se carga e hidrata.
    // Se espera el efecto PROPIO de la hidratación del runtime reiniciado (la
    // entrada de historial de la conversación): el contador de llamadas del
    // backend lo comparte con la ejecución anterior, así que no sirve como
    // señal de que ESTE runtime ya leyó el listado.
    const restarted = restartOn(backend);
    restarted.start();
    // Se espera a que la hidratación se ASENTE (la entrada de historial deja
    // de estar `loading`): la entrada se crea en `loading` al despachar la
    // lectura, así que su sola existencia no garantiza el asentamiento.
    await until(
      () => {
        const entry = restarted.getSnapshot().history[firstId];
        return entry !== undefined && entry.status !== "loading";
      },
      "hidratación asentada",
    );
    const conversations = restarted.controller.getSnapshot().conversations;
    expect(conversations.some((c) => c.id === firstId)).toBe(true);
    // La conversación hidratada conserva sus mensajes (usuario + asistente
    // terminal): la base es la fuente de verdad.
    const hydrated = conversations.find((c) => c.id === firstId)!;
    expect(hydrated.messages).toHaveLength(2);
    restarted.dispose();
  });
});

/* ─────────────── Conversación que nace al enviar (T6, fase 5) ─────────────── */

describe("ProtectedWorkspaceRuntime — crear al enviar (T6, fase 5)", () => {
  const titles = (backend: { conversations: Map<string, { record: { title: string } }> }) =>
    [...backend.conversations.values()].map((item) => item.record.title);

  it("al arrancar no abre ninguna: la app enseña una conversación nueva", async () => {
    const { runtime, backend } = makeProtectedRuntime();
    runtime.start();
    await waitForStoredLoad(runtime, backend);
    await runtime.createConversation("Charla");
    runtime.dispose();
    const restarted = restartOn(backend);
    restarted.start();
    await until(
      () => restarted.controller.getSnapshot().conversations.length === 1,
      "lista hidratada",
    );
    await until(() => !restarted.getSnapshot().conversationsLoading, "lista asentada");
    expect(restarted.controller.getSnapshot().activeConversationId).toBeNull();
    restarted.dispose();
  });

  it("crear dice qué ha creado, o `null` si no lo ha hecho por estar ocupado", async () => {
    const { runtime, backend } = makeProtectedRuntime();
    runtime.start();
    await waitForStoredLoad(runtime, backend);
    const [first, second] = await Promise.all([
      runtime.createConversation("Una"),
      runtime.createConversation("Otra"),
    ]);
    expect(first).toBe(runtime.controller.getSnapshot().activeConversationId);
    expect(second).toBeNull();
    expect(titles(backend)).toEqual(["Una"]);
    runtime.dispose();
  });

  it("`ifNoneActive`: quien cambió de conversación mientras se creaba se queda donde está", async () => {
    const { runtime, backend } = makeProtectedRuntime();
    runtime.start();
    await waitForStoredLoad(runtime, backend);
    const first = await runtime.createConversation("Una");
    runtime.controller.setActiveConversation(null);
    const creating = runtime.createConversation("Nueva", { ifNoneActive: true });
    runtime.controller.setActiveConversation(first);
    const created = await creating;
    expect(created).not.toBeNull();
    expect(runtime.controller.getSnapshot().activeConversationId).toBe(first);
    // Y se puede enviar a la nueva sin que esté abierta.
    runtime.controller.setProfileId(FAKE_MANAGED_PROFILE_ID);
    await runtime.controller.sendMessage({ conversationId: created!, text: "hola" });
    await until(() => runtime.getSnapshot().turnConfirm?.phase === "confirmed", "turno confirmado");
    expect(backend.conversations.get(created!)!.messages).toHaveLength(2);
    expect(backend.conversations.get(first!)!.messages).toHaveLength(0);
    runtime.dispose();
  });

  it("releer la lista no vuelve a leer lo que ya está en memoria ni le cierra el envío", async () => {
    const { runtime, backend } = makeProtectedRuntime();
    runtime.start();
    await waitForStoredLoad(runtime, backend);
    runtime.controller.setProfileId(FAKE_MANAGED_PROFILE_ID);
    const created = await runtime.createConversation("Una");
    const reads = backend.callCount("protected_conversation_get");
    const loading = runtime.loadStoredConversations();
    await runtime.controller.sendMessage({ conversationId: created!, text: "hola" });
    await loading;
    await until(() => runtime.getSnapshot().turnConfirm?.phase === "confirmed", "turno confirmado");
    expect(backend.conversations.get(created!)!.messages).toHaveLength(2);
    // Solo la lectura con la que se verifica el turno ya cerrado.
    expect(backend.callCount("protected_conversation_get") - reads).toBeLessThanOrEqual(1);
    runtime.dispose();
  });

  it("guardar el título que pone la app: queda en la base; si falla, se declara", async () => {
    const { runtime, backend } = makeProtectedRuntime();
    runtime.start();
    await waitForStoredLoad(runtime, backend);
    const id = (await runtime.createConversation("Nueva conversación"))!;
    await runtime.saveTitle(id, "¿Cuántos planetas hay?");
    expect(titles(backend)).toEqual(["¿Cuántos planetas hay?"]);
    expect(runtime.getSnapshot().lastError).toBeNull();
    runtime.dispose();

    const failing = makeProtectedRuntime({
      renameReject: { code: "storageFailed", message: "disco lleno" },
    });
    failing.runtime.start();
    await waitForStoredLoad(failing.runtime, failing.backend);
    const other = (await failing.runtime.createConversation("Nueva conversación"))!;
    await failing.runtime.saveTitle(other, "¿Cuántos planetas hay?");
    expect(titles(failing.backend)).toEqual(["Nueva conversación"]);
    expect(failing.runtime.getSnapshot().lastError?.code).toBe("storageFailed");
    failing.runtime.dispose();
  });
});

/* ─────────────── Autoridad del documento (T0.I6-A / T0.I6-B) ─────────────── */

describe("ProtectedWorkspaceRuntime — sustitución del documento (T0.I6-A)", () => {
  it("una nueva generación del documento re-lee la verdad de la base: el turno huérfano queda candidato de recuperación y la puerta bloquea", async () => {
    // Protección frente a recargas/sustituciones del documento (T0.I6-A,
    // cerrada en T0.I6-B): el backend declara ahora `reloadInvalidates-
    // Authority: true` (el hook global de carga de página de Tauri observa
    // la recarga e invalida la autoridad terminalmente). La propiedad que
    // esta prueba verifica SIGUE siendo la protección de la base frente a
    // una nueva generación del documento: re-lee TODA la verdad de la base,
    // NO continua el turno fantasma de la generación anterior y declara el
    // turno huérfano como candidato de recuperación (conservando el parcial
    // realmente almacenado). La generación anterior (su contexto JS) muere
    // con el documento: sus promesas y su canal mueren con él.
    const { runtime, backend } = makeProtectedRuntime({ manualWorker: true });
    const conversationId = await startWithProfile(runtime);

    // Turno en vuelo en la generación A del documento (worker manual: la
    // prueba controla sus eventos).
    await runtime.controller.sendMessage({ text: "hola" });
    const requestId = backend.activeTurnRequestId;
    expect(requestId).not.toBeNull();
    // El persister del backend (dueño único del progreso) escribe el parcial
    // en la base DURANTE el streaming: se simula su efecto observable.
    backend.conversations.get(conversationId)!.messages
      .find((m) => m.role === "assistant")!
      .content = "parcial de la generación A";

    // SUSTITUCIÓN del documento: la generación A muere (el runtime se libera
    // como al cerrar/destruir la ventana; su contexto JS deja de existir).
    runtime.dispose();

    // El worker (independiente del documento) termina: su terminal se emite
    // por un canal muerto. La base queda con el asistente NO terminal.
    backend.emitTerminalForActiveTurn("completed");

    // Generación B del documento (misma ventana/backend): re-lee TODO de la
    // base. No continua el turno fantasma: lo DECLARA. El puente del
    // supervisor vuelve a alimentar el perfil en la nueva generación.
    const second = restartOn(backend);
    second.start();
    await waitForRoute(second);
    await waitForStoredLoad(second, backend);
    second.controller.setProfileId(FAKE_MANAGED_PROFILE_ID);
    await until(
      () => {
        const entry = second.getSnapshot().history[conversationId];
        return entry !== undefined && entry.status !== "loading";
      },
      "hidratación asentada",
    );
    // La lectura de verificación declara el turno interrumpido...
    expect(second.getSnapshot().history[conversationId]).toMatchObject({
      status: "needsReconciliation",
    });
    // ...y la puerta de historial bloquea nuevos turnos sobre esa
    // conversación hasta resolverlo.
    await expect(
      second.controller.sendMessage({ conversationId, text: "otro" }),
    ).rejects.toMatchObject({ code: "historyNeedsReconciliation" });
    // La generación B NO conoce el turno fantasma como propio: cero
    // confirmaciones programadas en su memoria.
    expect(second.getSnapshot().turnConfirm).toBeNull();
    // El parcial REALMENTE almacenado queda como candidato (se conserva).
    const candidate = second.getSnapshot().recovery.find(
      (item) => item.conversationId === conversationId,
    );
    expect(candidate).toBeDefined();
    expect(candidate?.content).toBe("parcial de la generación A");
    // Recuperación explícita: conserva el parcial y cierra con el desenlace
    // local declarado de la ruta.
    await second.recoverTurn(candidate!.messageId);
    const recovered = backend.row(conversationId, candidate!.messageId);
    expect(recovered.status).toBe("failed");
    expect(recovered.finishReason).toBe("interrupted");
    expect(recovered.content).toBe("parcial de la generación A");
    expect(second.getSnapshot().recovery).toHaveLength(0);
    second.dispose();
  });
});

/* ─────────────── Objetivo 5: integridad multimodelo ─────────────── */

describe("ProtectedWorkspaceRuntime — integridad multimodelo (continuación tras cambiar de motor/modelo)", () => {
  it("conserva la identidad histórica, el perfil por turno, las métricas independientes, el historial reenviado y la persistencia tras reiniciar", async () => {
    // Continuación de una conversación tras cambiar de motor o modelo
    // (evidencia de integración oficial: «cambio de modelo dentro de una
    // misma conversación»). El worker es manual: la prueba controla los
    // eventos de cada turno (modelo y métricas reales por turno).
    const { runtime, backend } = makeProtectedRuntime({ manualWorker: true });
    const conversationId = await startWithProfile(runtime);

    // ── Turno 1: perfil ANTIGUO + modelo A. ──
    runtime.controller.setProfileId("perfil-antiguo");
    await runtime.controller.sendMessage({ text: "pregunta antigua" });
    const requestId1 = backend.activeTurnRequestId;
    expect(requestId1).not.toBeNull();
    const channel1 = backend.lastChannelIndex;
    backend.emit(channel1, meta(requestId1!, 1, { model: "modelo-antiguo" }));
    backend.emit(channel1, delta(requestId1!, 2, "respuesta antigua"));
    backend.emit(channel1, metrics(requestId1!, 3, {
      usage: { promptTokens: 10, completionTokens: 20, totalTokens: 30 },
      timings: {
        promptMs: 1,
        promptPerSecond: 2,
        promptPerTokenMs: 3,
        predictedMs: 4,
        predictedPerSecond: 5,
        predictedPerTokenMs: 6,
      },
    }));
    backend.emitTerminalForActiveTurn("completed");
    await until(
      () => runtime.getSnapshot().turnConfirm?.phase === "confirmed",
      "turno 1 confirmado",
    );

    // Identidad histórica del turno 1 tal como quedó sellada (la base es la
    // verdad): se compara íntegra tras el turno 2.
    const assistantsBefore = backend.conversations
      .get(conversationId)!
      .messages.filter((m) => m.role === "assistant");
    expect(assistantsBefore).toHaveLength(1);
    const turn1 = { ...assistantsBefore[0]! };

    // ── Cambio de motor/modelo: el supervisor alimenta OTRO perfil (el del
    // servicio en ejecución) y el usuario elige otro modelo (la aplicación no
    // elige por su cuenta). ──
    runtime.controller.setProfileId("perfil-nuevo");
    runtime.controller.setSelectedModel("modelo-nuevo");

    // ── Turno 2: el historial almacenado se reenvía COMPLETO al nuevo
    // destino (usuario → asistente → usuario). ──
    await runtime.controller.sendMessage({ text: "pregunta nueva" });
    const beginCall = backend.lastCall("protected_turn_begin");
    const beginInput = beginCall.args.input as Record<string, unknown>;
    // Perfil y modelo del turno 2 (los verifica el backend contra el
    // supervisor y la lista viva del destino).
    expect(beginInput.profileId).toBe("perfil-nuevo");
    expect(beginInput.model).toBe("modelo-nuevo");
    // Historial enviado al nuevo modelo: completo y en orden cronológico.
    const history = beginInput.messages as Array<{
      role: string;
      content: string;
    }>;
    expect(history.map((m) => [m.role, m.content])).toEqual([
      ["user", "pregunta antigua"],
      ["assistant", "respuesta antigua"],
      ["user", "pregunta nueva"],
    ]);

    const requestId2 = backend.activeTurnRequestId;
    expect(requestId2).not.toBeNull();
    expect(requestId2).not.toBe(requestId1);
    const channel2 = backend.lastChannelIndex;
    backend.emit(channel2, meta(requestId2!, 1, { model: "modelo-nuevo" }));
    backend.emit(channel2, delta(requestId2!, 2, "respuesta nueva"));
    backend.emit(channel2, metrics(requestId2!, 3, {
      usage: { promptTokens: 30, completionTokens: 40, totalTokens: 70 },
      timings: {
        promptMs: 7,
        promptPerSecond: 8,
        promptPerTokenMs: 9,
        predictedMs: 10,
        predictedPerSecond: 11,
        predictedPerTokenMs: 12,
      },
    }));
    backend.emitTerminalForActiveTurn("completed");
    await until(
      () => {
        const confirm = runtime.getSnapshot().turnConfirm;
        return confirm !== null && confirm.phase === "confirmed";
      },
      "turno 2 confirmado",
    );

    // ── Verificaciones sobre la base (la fuente de verdad). ──
    const assistants = backend.conversations
      .get(conversationId)!
      .messages.filter((m) => m.role === "assistant");
    expect(assistants).toHaveLength(2);
    // (1) Identidad histórica INTACTA: cambiar el motor/modelo activo NO
    // modifica la respuesta antigua (ni contenido, ni perfil, ni modelo, ni
    // métricas, ni requestId, ni fechas).
    expect({ ...assistants[0] }).toEqual(turn1);
    expect(assistants[0]!.modelId).toBe("modelo-antiguo");
    expect(assistants[0]!.usage?.totalTokens).toBe(30);
    // (2) Métricas independientes por turno.
    expect(assistants[1]!.modelId).toBe("modelo-nuevo");
    expect(assistants[1]!.usage?.totalTokens).toBe(70);
    expect(assistants[1]!.timings?.predictedPerSecond).toBe(11);
    expect(assistants[0]!.timings?.predictedPerSecond).toBe(5);
    // (3) Perfil asociado a cada turno: el asistente nace con el perfil que
    // alimentaba su envío (el backend lo verifica al admitir).
    expect(assistants[0]!.profileId).toBe("perfil-antiguo");
    expect(assistants[1]!.profileId).toBe("perfil-nuevo");
    // (4) Identidad de petición por turno (requestId rastreado distinto).
    expect(assistants[0]!.requestId).toMatch(/^req-/);
    expect(assistants[1]!.requestId).toMatch(/^req-/);
    expect(assistants[0]!.requestId).not.toBe(assistants[1]!.requestId);

    // ── Persistencia tras reiniciar: la base sobrevive; la nueva generación
    // hidrata AMBOS turnos conservando su identidad histórica. ──
    runtime.dispose();
    const second = restartOn(backend);
    second.start();
    await waitForRoute(second);
    await until(
      () => {
        const entry = second.getSnapshot().history[conversationId];
        return entry !== undefined && entry.status !== "loading";
      },
      "hidratación asentada",
    );
    const hydrated = second.controller
      .getSnapshot()
      .conversations.find((c) => c.id === conversationId);
    expect(hydrated).toBeDefined();
    expect(hydrated!.messages).toHaveLength(4);
    // La respuesta antigua conserva su identidad histórica tras el reinicio.
    const oldAssistant = hydrated!.messages.find((m) => m.id === turn1.id);
    expect(oldAssistant).toMatchObject({
      content: "respuesta antigua",
      profileId: "perfil-antiguo",
    });
    expect(
      oldAssistant !== undefined && oldAssistant.role === "assistant"
        ? oldAssistant.meta?.model
        : null,
    ).toBe("modelo-antiguo");
    // La respuesta nueva también hidrata con su identidad.
    const newAssistant = hydrated!.messages.find((m) => m.id === assistants[1]!.id);
    expect(newAssistant).toMatchObject({ content: "respuesta nueva" });
    second.dispose();
  });

  it("ausencia de contaminación entre conversaciones: un turno en una conversación no toca la otra", async () => {
    const { runtime, backend } = makeProtectedRuntime({ manualWorker: true });
    runtime.start();
    await waitForRoute(runtime);
    runtime.controller.setProfileId(FAKE_MANAGED_PROFILE_ID);

    // Dos conversaciones: A (con turno completado) y B (con turno
    // completado). Se intercalan: el turno 2 de A no puede tocar la fila de
    // B ni su identidad.
    await runtime.createConversation("A");
    const conversationA = runtime.controller.getSnapshot().activeConversationId!;
    await runtime.controller.sendMessage({ text: "hola A" });
    let requestId = backend.activeTurnRequestId!;
    backend.emit(backend.lastChannelIndex, meta(requestId, 1));
    backend.emit(backend.lastChannelIndex, delta(requestId, 2, "respuesta A"));
    backend.emitTerminalForActiveTurn("completed");
    await until(
      () => runtime.getSnapshot().turnConfirm?.phase === "confirmed",
      "turno de A confirmado",
    );
    const rowA = {
      ...backend.conversations.get(conversationA)!.messages
        .filter((m) => m.role === "assistant")[0]!,
    };

    await runtime.createConversation("B");
    const conversationB = runtime.controller.getSnapshot().activeConversationId!;
    expect(conversationB).not.toBe(conversationA);
    await runtime.controller.sendMessage({ text: "hola B" });
    requestId = backend.activeTurnRequestId!;
    backend.emit(backend.lastChannelIndex, meta(requestId, 1));
    backend.emit(backend.lastChannelIndex, delta(requestId, 2, "respuesta B"));
    backend.emitTerminalForActiveTurn("completed");
    await until(
      () => {
        const confirm = runtime.getSnapshot().turnConfirm;
        return confirm !== null && confirm.phase === "confirmed";
      },
      "turno de B confirmado",
    );

    // La conversación A quedó INTACTA (ni su turno ni su identidad).
    const rowAAfter = backend.conversations
      .get(conversationA)!
      .messages.filter((m) => m.role === "assistant")[0]!;
    expect({ ...rowAAfter }).toEqual(rowA);
    // Y B lleva SU turno (sin la identidad de A).
    const rowB = backend.conversations
      .get(conversationB)!
      .messages.filter((m) => m.role === "assistant")[0]!;
    expect(rowB.content).toBe("respuesta B");
    expect(rowB.id).not.toBe(rowA.id);
    runtime.dispose();
  });
});

/* ─────────────── Decisión 93 (T3): solo cambia lo que se ENVÍA ─────────────── */

describe("ProtectedWorkspaceRuntime — historial enviado vs. base (decisión 93)", () => {
  it("una respuesta detenida no viaja al modelo, pero la base guarda todo igual y las métricas del recomendador no cambian", async () => {
    const { runtime, backend } = makeProtectedRuntime({ interFragmentTicks: 6 });
    const conversationId = await startWithProfile(runtime);
    // Turnos cerrados EN LA BASE (no basta con la llamada: el doble la
    // registra antes de aplicarla).
    const confirmedCount = () =>
      backend.conversations
        .get(conversationId)!
        .messages.filter(
          (m) => m.role === "assistant" && m.status !== null && isTerminalStoredStatus(m.status),
        )
        .length;

    // 1) Turno completo.
    await runtime.controller.sendMessage({ text: "uno" });
    await until(() => confirmedCount() === 1 && !backend.hasActiveTurn, "turno 1");

    // 2) Turno detenido a mitad.
    await runtime.controller.sendMessage({ text: "dos" });
    await until(
      () => (memoryAssistant(runtime, conversationId)?.content.length ?? 0) > 0,
      "parcial del turno 2",
    );
    runtime.controller.cancelActive();
    await until(() => confirmedCount() === 2 && !backend.hasActiveTurn, "turno 2 detenido");

    // 3) «Reintentar»: la misma pregunta.
    await runtime.controller.sendMessage({ text: "dos" });
    const sent = (backend.lastCall("protected_turn_begin").args.input as {
      messages: Array<{ role: string; content: string }>;
    }).messages;
    expect(sent.map((m) => [m.role, m.content])).toEqual([
      ["user", "uno"],
      ["assistant", FULL_PROTECTED_CONTENT],
      ["user", "dos"],
    ]);
    await until(() => confirmedCount() === 3 && !backend.hasActiveTurn, "turno 3");

    // La BASE guarda los 3 pares completos, el detenido con su trozo.
    const stored = backend.conversations.get(conversationId)!.messages;
    expect(stored.map((m) => [m.role, m.role === "user" ? m.content : m.status])).toEqual([
      ["user", "uno"],
      ["assistant", "completed"],
      ["user", "dos"],
      ["assistant", "cancelled"],
      ["user", "dos"],
      ["assistant", "completed"],
    ]);
    const cancelledRow = stored[3]!;
    expect(cancelledRow.content.length).toBeGreaterThan(0);
    expect(cancelledRow.content.length).toBeLessThan(FULL_PROTECTED_CONTENT.length);

    // Lo que la memoria tiene es lo que la base guarda (nada se omitió).
    const memory = runtime.controller
      .getSnapshot()
      .conversations.find((c) => c.id === conversationId)!.messages;
    expect(memory.map((m) => m.id)).toEqual(stored.map((m) => m.id));
    expect(memory.map((m) => m.content)).toEqual(stored.map((m) => m.content));

    // Métricas que lee el recomendador (`list_speed_samples`): asistente,
    // `completed` y con velocidad de escritura. Siguen siendo las 2 respuestas
    // completas, con la velocidad que informó el motor en cada una.
    const samples = stored.filter(
      (m) =>
        m.role === "assistant" &&
        m.status === "completed" &&
        m.timings?.predictedPerSecond != null,
    );
    expect(samples).toHaveLength(2);
    const memoryAssistants = memory.filter(
      (m) => m.role === "assistant" && m.phase === "completed",
    );
    expect(samples.map((m) => m.timings?.predictedPerSecond)).toEqual(
      memoryAssistants.map((m) => (m.role === "assistant" ? m.timings?.predictedPerSecond : null)),
    );
    expect(samples.map((m) => m.usage?.completionTokens)).toEqual([34, 34]);
    runtime.dispose();
  });
});
