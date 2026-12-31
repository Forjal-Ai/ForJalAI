/**
 * Pruebas de la derivación pura del estado del motor del AI Workspace
 * (Fase 2.1E.3B.5). Aquí no hay React ni IPC: se verifica que la
 * presentación nunca afirma más de lo que las fuentes verificadas dicen.
 */

import { describe, expect, it } from "vitest";
import type { EngineCheckResultDto } from "../../../lib/engine";
import type {
  ManagedEngineStatusDto,
  SupervisorStatusDto,
} from "../../../lib/supervisor";
import {
  deriveComposerContextState,
  deriveWorkspaceEngineView,
  isChatCompatible,
  isExternalReachable,
  isModelReadyNow,
  listChatModels,
  type ComposerContextInput,
  type WorkspaceEngineViewInput,
} from "../engine-state";
import { plainBlockReason } from "../plainText";
import { SPEED_TEST_RUN_ID } from "../../../lib/speedTest";
import { ui } from "../../../i18n/__tests__/englishKit";

/* ───────────────────────── Fábricas ───────────────────────── */

function supervisorStatus(
  overrides: Partial<SupervisorStatusDto> = {},
): SupervisorStatusDto {
  return {
    state: "stopped",
    generation: 1,
    pid: null,
    exitCode: null,
    uptimeMs: null,
    lastError: null,
    profileId: null,
    startRequests: 0,
    stopRequests: 0,
    restartRequests: 0,
    readyCount: 0,
    unexpectedTerminations: 0,
    active: false,
    ...overrides,
  };
}

function managed(
  overrides: Partial<ManagedEngineStatusDto> = {},
): ManagedEngineStatusDto {
  return {
    present: false,
    state: "stopped",
    generation: null,
    profileId: null,
    // Sin ejecución no hay motor que declarar (T1.7B): `null`, nunca un
    // motor inventado.
    engine: null,
    port: null,
    url: null,
    checkedAtMs: 0,
    httpStatus: null,
    identity: "notChecked",
    serviceVerified: false,
    models: [],
    errorCode: null,
    error: null,
    ...overrides,
  };
}

/** Modelo real de Basalt 0.5.7 (evidencia 2.1E.3B.5.1): cargado, despierto,
 *  texto ↔ texto. Las fábricas lo usan tal cual lo reporta `/v1/models`. */
const chatModel = {
  id: "Qwen3.8-Flash-Next UD-IQ2_XS",
  created: null,
  ownedBy: null,
  status: "loaded",
  asleep: false,
  contextTokens: 4096,
  inputModalities: ["text"],
  outputModalities: ["text"],
};

/** Modelo legítimo pero NO listo ahora: sirve para probar bloqueos. */
const unloadedModel = {
  ...chatModel,
  id: "modelo-sin-cargar",
  status: "not_loaded",
  asleep: null,
};

/** Modelo que no genera texto: incompatible para el chat. */
const imageModel = {
  ...chatModel,
  id: "generador-imagenes",
  outputModalities: ["image"],
};

function externalCheck(ok: boolean): EngineCheckResultDto {
  return {
    engine: "basalt",
    url: "http://127.0.0.1:8081",
    reachable: ok,
    httpStatus: ok ? 200 : null,
    identity: ok ? "verified" : "notChecked",
    models: [],
    checkedAtMs: 0,
    errorCode: ok ? null : "unreachable",
    error: ok ? null : ui("common.data.literal", { text: "conexión rechazada" }),
  };
}

function input(overrides: Partial<WorkspaceEngineViewInput> = {}): WorkspaceEngineViewInput {
  return {
    supervisorUnsupported: false,
    supervisorError: null,
    supervisorStatus: null,
    managed: null,
    managedError: null,
    enginePort: null,
    externalResult: null,
    selectedModelId: null,
    ...overrides,
  };
}

/* ─────────────────── isExternalReachable ─────────────────── */

describe("isExternalReachable", () => {
  it("exige puerto configurado y un engine_check sin error", () => {
    expect(isExternalReachable(null, externalCheck(true))).toBe(false);
    expect(isExternalReachable(8081, null)).toBe(false);
    expect(isExternalReachable(8081, externalCheck(false))).toBe(false);
    expect(isExternalReachable(8081, externalCheck(true))).toBe(true);
  });
});

/* ─────────────── Elegibilidad de modelo (2.1E.3B.5.1) ─────────────── */

describe("isChatCompatible", () => {
  it("declara compatible lo que no reporta modalidades (desconocido ≠ incompatible)", () => {
    expect(isChatCompatible({ ...chatModel, inputModalities: null, outputModalities: null })).toBe(
      true,
    );
  });

  it("requiere texto en entrada Y en salida cuando las declara", () => {
    expect(isChatCompatible(chatModel)).toBe(true);
    expect(isChatCompatible({ ...chatModel, inputModalities: ["image"] })).toBe(false);
    expect(isChatCompatible(imageModel)).toBe(false);
    expect(
      isChatCompatible({ ...chatModel, inputModalities: [], outputModalities: [] }),
    ).toBe(false);
  });
});

describe("isModelReadyNow", () => {
  it("exige cargado y no dormido", () => {
    expect(isModelReadyNow(chatModel)).toBe(true);
    expect(isModelReadyNow(unloadedModel)).toBe(false);
    expect(isModelReadyNow({ ...chatModel, asleep: true })).toBe(false);
    // `asleep` ausente = despierto: solo `true` declarado prueba el sueño.
    expect(isModelReadyNow({ ...chatModel, asleep: null })).toBe(true);
  });
});

describe("listChatModels", () => {
  it("solo deja pasar los elegibles (compatibles y listos ahora)", () => {
    const managedDto = managed({
      present: true,
      serviceVerified: true,
      models: [unloadedModel, imageModel, chatModel],
    });
    const eligible = listChatModels(managedDto);
    expect(eligible).toHaveLength(1);
    expect(eligible[0]?.id).toBe(chatModel.id);
  });

  it("sin modelos, lista vacía", () => {
    expect(listChatModels(managed({ models: [] }))).toEqual([]);
  });
});

/* ───────────────── deriveWorkspaceEngineView ───────────────── */

describe("deriveWorkspaceEngineView", () => {
  it("fuera de Tauri: solo app de escritorio, sin chat", () => {
    const view = deriveWorkspaceEngineView(input({ supervisorUnsupported: true }));
    expect(view.status).toBe("unsupported");
    expect(view.canChat).toBe(false);
    expect(view.blockReason).toContain("escritorio");
  });

  it("un error del supervisor manda sobre cualquier otra lectura", () => {
    const view = deriveWorkspaceEngineView(
      input({
        supervisorError: "supervisor_status no responde",
        supervisorStatus: supervisorStatus({ state: "ready", active: true }),
        managed: managed({ serviceVerified: true, models: [chatModel] }),
      }),
    );
    expect(view.status).toBe("error");
    expect(view.detail).toBe("supervisor_status no responde");
    expect(view.canChat).toBe(false);
  });

  it("sin primera lectura no afirma nada (unknown)", () => {
    const view = deriveWorkspaceEngineView(input());
    expect(view.status).toBe("unknown");
    expect(view.canChat).toBe(false);
    expect(view.blockReason).toContain("lectura terminada");
  });

  it("ejecución terminada en error se declara con su último error", () => {
    const view = deriveWorkspaceEngineView(
      input({
        supervisorStatus: supervisorStatus({
          state: "error",
          active: false,
          lastError: ui("common.data.literal", { text: "el binario no existe" }),
        }),
      }),
    );
    expect(view.status).toBe("error");
    expect(view.detail).toBe("el binario no existe");
    expect(view.canChat).toBe(false);
  });

  it.each(["starting", "ready", "stopping"] as const)("prueba de velocidad (%s): no se puede hablar con ese motor", (state) => {
    const view = deriveWorkspaceEngineView(
      input({
        supervisorStatus: supervisorStatus({ state, active: true, profileId: SPEED_TEST_RUN_ID }),
        managed: managed({ serviceVerified: true, models: [chatModel] }),
      }),
    );
    expect(view.status).toBe("speedTest");
    expect(view.canChat).toBe(false);
    expect(view.blockReason).toContain("Pruebas de velocidad");
    expect(plainBlockReason(view.status, view.canChat)).toBe(view.blockReason);
  });

  it("deteniendo: bloqueado, sin inventar el final", () => {
    const view = deriveWorkspaceEngineView(
      input({
        supervisorStatus: supervisorStatus({
          state: "stopping",
          active: true,
          profileId: "profile-a",
        }),
      }),
    );
    expect(view.status).toBe("stopping");
    expect(view.canChat).toBe(false);
    expect(view.profileId).toBe("profile-a");
  });

  it("sin motor gestionado ni externo: sin motor", () => {
    const view = deriveWorkspaceEngineView(input({ supervisorStatus: supervisorStatus() }));
    expect(view.status).toBe("noEngine");
    expect(view.canChat).toBe(false);
    expect(view.blockReason).toContain("Motores");
  });

  it("solo motor externo accesible: solo lectura, nunca chat", () => {
    const view = deriveWorkspaceEngineView(
      input({
        supervisorStatus: supervisorStatus(),
        enginePort: 8081,
        externalResult: externalCheck(true),
      }),
    );
    expect(view.status).toBe("externalOnly");
    expect(view.externalReachable).toBe(true);
    expect(view.canChat).toBe(false);
    expect(view.blockReason).toContain("solo lectura");
    expect(view.detail).toContain("http://127.0.0.1:8081");
  });

  it("externo con engine_check fallido sigue siendo «sin motor»", () => {
    const view = deriveWorkspaceEngineView(
      input({
        supervisorStatus: supervisorStatus(),
        enginePort: 8081,
        externalResult: externalCheck(false),
      }),
    );
    expect(view.status).toBe("noEngine");
    expect(view.externalReachable).toBe(false);
  });

  it("arrancando: bloqueado hasta que el backend confirme", () => {
    const view = deriveWorkspaceEngineView(
      input({
        supervisorStatus: supervisorStatus({
          state: "starting",
          active: true,
          profileId: "profile-a",
        }),
      }),
    );
    expect(view.status).toBe("starting");
    expect(view.canChat).toBe(false);
  });

  it("vivo pero sin consulta gestionada terminada: verificando", () => {
    const view = deriveWorkspaceEngineView(
      input({
        supervisorStatus: supervisorStatus({
          state: "ready",
          active: true,
          profileId: "profile-a",
        }),
      }),
    );
    expect(view.status).toBe("verifying");
    expect(view.canChat).toBe(false);
  });

  it("servicio no verificado con error declarado: no disponible", () => {
    const view = deriveWorkspaceEngineView(
      input({
        supervisorStatus: supervisorStatus({
          state: "ready",
          active: true,
          profileId: "profile-a",
        }),
        managed: managed({
          present: true,
          state: "ready",
          serviceVerified: false,
          errorCode: "unreachable",
          error: ui("common.data.literal", { text: "el servicio no respondió" }),
        }),
      }),
    );
    expect(view.status).toBe("unreachable");
    expect(view.detail).toBe("el servicio no respondió");
    expect(view.canChat).toBe(false);
  });

  it("«servicio disponible» ≠ «modelo listo»: sin ningún listo no hay chat", () => {
    const view = deriveWorkspaceEngineView(
      input({
        supervisorStatus: supervisorStatus({
          state: "ready",
          active: true,
          profileId: "profile-a",
        }),
        managed: managed({
          present: true,
          state: "ready",
          serviceVerified: true,
          // Hay modelos, pero ninguno puede generar ahora.
          models: [unloadedModel, imageModel],
        }),
      }),
    );
    expect(view.status).toBe("serviceReady");
    expect(view.label).toContain("sin modelo de chat");
    expect(view.canChat).toBe(false);
    expect(view.modelId).toBeNull();
    expect(view.chatModels).toEqual([]);
  });

  it("servicio verificado con un modelo listo y perfil vivo: chat habilitado", () => {
    const view = deriveWorkspaceEngineView(
      input({
        supervisorStatus: supervisorStatus({
          state: "ready",
          active: true,
          profileId: "profile-a",
          generation: 3,
        }),
        managed: managed({
          present: true,
          state: "ready",
          serviceVerified: true,
          models: [chatModel],
        }),
      }),
    );
    expect(view.status).toBe("modelReady");
    expect(view.canChat).toBe(true);
    expect(view.blockReason).toBeNull();
    expect(view.modelId).toBe(chatModel.id);
    expect(view.contextTokens).toBe(4096);
    expect(view.profileId).toBe("profile-a");
    expect(view.generation).toBe(3);
    expect(view.chatModels).toHaveLength(1);
  });

  it("modelo listo sin perfil vinculado sigue sin poder enviar", () => {
    const view = deriveWorkspaceEngineView(
      input({
        supervisorStatus: supervisorStatus({ state: "ready", active: true }),
        managed: managed({
          present: true,
          state: "ready",
          serviceVerified: true,
          models: [chatModel],
        }),
      }),
    );
    expect(view.status).toBe("modelReady");
    expect(view.canChat).toBe(false);
    expect(view.blockReason).toContain("perfil");
  });

  it("varios modelos listos sin elección: estado modelChoice y chat bloqueado", () => {
    // El frontend NO elige por su cuenta (decisión 34): presenta la elección.
    const segundo = { ...chatModel, id: "Modelo-B-Q4_K_M", contextTokens: 8192 };
    const view = deriveWorkspaceEngineView(
      input({
        supervisorStatus: supervisorStatus({
          state: "ready",
          active: true,
          profileId: "profile-a",
        }),
        managed: managed({
          present: true,
          state: "ready",
          serviceVerified: true,
          models: [chatModel, segundo, unloadedModel],
        }),
      }),
    );
    expect(view.status).toBe("modelChoice");
    expect(view.label).toContain("elige el modelo");
    expect(view.canChat).toBe(false);
    expect(view.modelId).toBeNull();
    expect(view.chatModels).toHaveLength(2); // los no elegibles no cuentan
    expect(view.blockReason).toContain("Elige");
  });

  it("varios modelos listos con elección válida: chat habilitado con ese id", () => {
    const segundo = { ...chatModel, id: "Modelo-B-Q4_K_M", contextTokens: 8192 };
    const view = deriveWorkspaceEngineView(
      input({
        supervisorStatus: supervisorStatus({
          state: "ready",
          active: true,
          profileId: "profile-a",
        }),
        managed: managed({
          present: true,
          state: "ready",
          serviceVerified: true,
          models: [chatModel, segundo],
        }),
        selectedModelId: segundo.id,
      }),
    );
    expect(view.status).toBe("modelReady");
    expect(view.canChat).toBe(true);
    expect(view.modelId).toBe(segundo.id);
    expect(view.contextTokens).toBe(8192);
  });

  it("elección que ya no está entre los elegibles vuelve a bloquear", () => {
    // La lista viva manda: una elección de otra generación o de un modelo
    // ya no listo no habilita nada.
    const segundo = { ...chatModel, id: "Modelo-B-Q4_K_M" };
    const view = deriveWorkspaceEngineView(
      input({
        supervisorStatus: supervisorStatus({
          state: "ready",
          active: true,
          profileId: "profile-a",
        }),
        managed: managed({
          present: true,
          state: "ready",
          serviceVerified: true,
          models: [chatModel, segundo],
        }),
        selectedModelId: "modelo-desaparecido",
      }),
    );
    expect(view.status).toBe("modelChoice");
    expect(view.canChat).toBe(false);
    expect(view.modelId).toBeNull();
  });
});

/* ─────────── Estado contextual del campo de escritura (T0.I6-A) ─────────── */

describe("deriveComposerContextState — indicación contextual junto al composer", () => {
  /** Entrada base neutral (rama anterior sin ruta: todas las fuentes en
   *  reposo). Cada prueba superpone SOLO lo que verifica. */
  function composerInput(
    overrides: Partial<ComposerContextInput> = {},
  ): ComposerContextInput {
    return {
      routeError: null,
      routeDocument: null,
      storageAvailable: null,
      storageError: null,
      conversationsLoading: false,
      startupRecoveryState: null,
      supervisorState: "stopped",
      supervisorActive: false,
      modelWatching: false,
      canChat: false,
      turnActive: false,
      cancelling: false,
      ...overrides,
    };
  }

  it("motor detenido: lo distingue del resto de situaciones", () => {
    const state = deriveComposerContextState(composerInput());
    expect(state.kind).toBe("engineStopped");
    expect(state.label).toContain("Motor detenido");
    // El motivo completo lo aporta la explicación de bloqueo existente: la
    // indicación contextual sólo distingue la situación (sin repetir texto).
    expect(state.detail).toBeNull();
  });

  it("motor iniciándose (starting y stopping): transición del supervisor", () => {
    expect(
      deriveComposerContextState(
        composerInput({ supervisorState: "starting", supervisorActive: true }),
      ).kind,
    ).toBe("engineStarting");
    expect(
      deriveComposerContextState(
        composerInput({ supervisorState: "stopping", supervisorActive: true }),
      ).kind,
    ).toBe("engineStarting");
  });

  it("modelo cargándose: el motor lo declara (vigilancia), sin porcentajes", () => {
    const state = deriveComposerContextState(
      composerInput({
        supervisorState: "ready",
        supervisorActive: true,
        modelWatching: true,
      }),
    );
    expect(state.kind).toBe("modelLoading");
    expect(state.label).toContain("cargándose");
    // Ningún porcentaje inventado: la etiqueta no contiene cifras.
    expect(state.label).not.toMatch(/\d/);
  });

  it("modelo disponible: el chat puede enviar", () => {
    const state = deriveComposerContextState(
      composerInput({
        supervisorState: "ready",
        supervisorActive: true,
        canChat: true,
      }),
    );
    expect(state.kind).toBe("modelReady");
  });

  it("generación activa: hay un turno en vuelo", () => {
    const state = deriveComposerContextState(
      composerInput({
        supervisorState: "ready",
        supervisorActive: true,
        canChat: true,
        turnActive: true,
      }),
    );
    expect(state.kind).toBe("generationActive");
  });

  it("cancelación solicitada: la parada es local (el motor no la confirma)", () => {
    const state = deriveComposerContextState(
      composerInput({
        supervisorState: "ready",
        supervisorActive: true,
        canChat: true,
        turnActive: true,
        cancelling: true,
      }),
    );
    expect(state.kind).toBe("cancellationRequested");
    expect(state.detail).toContain("local");
  });

  it("recuperación de conversaciones: carga del listado o arranque en curso", () => {
    expect(
      deriveComposerContextState(
        composerInput({ conversationsLoading: true }),
      ).kind,
    ).toBe("conversationsRecovering");
    expect(
      deriveComposerContextState(
        composerInput({ startupRecoveryState: "running" }),
      ).kind,
    ).toBe("conversationsRecovering");
  });

  it("almacenamiento no disponible: se declara con su código real", () => {
    const state = deriveComposerContextState(
      composerInput({
        routeDocument: "active",
        storageAvailable: false,
        storageError: {
          code: "storageOccupied",
          message: "la base está ocupada por otra instancia",
        },
      }),
    );
    expect(state.kind).toBe("storageUnavailable");
    expect(state.detail).toContain("storageOccupied");
  });

  it("error de inicialización: rechazo de la ruta o autoridad invalidada", () => {
    expect(
      deriveComposerContextState(
        composerInput({
          routeError: { code: "authorityInvalidated", message: "documento" },
        }),
      ).kind,
    ).toBe("initError");
    expect(
      deriveComposerContextState(
        composerInput({ routeDocument: "invalidated" }),
      ).kind,
    ).toBe("initError");
  });

  it("prioridad honesta: los bloqueos de la ruta mandan sobre el motor", () => {
    // Con autoridad invalidada NO se afirma «modelo disponible» ni
    // «generación activa»: el bloqueo de la ruta es terminal.
    const state = deriveComposerContextState(
      composerInput({
        routeDocument: "invalidated",
        supervisorState: "ready",
        supervisorActive: true,
        canChat: true,
        turnActive: true,
      }),
    );
    expect(state.kind).toBe("initError");
  });

  it("sin lectura terminada no hay afirmación (checking)", () => {
    const state = deriveComposerContextState(
      composerInput({ supervisorState: null, supervisorActive: null }),
    );
    expect(state.kind).toBe("checking");
  });
});
