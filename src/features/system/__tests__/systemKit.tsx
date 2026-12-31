/**
 * Utilidades de las pruebas de Sistema y de «Iniciar…» (T6, fase 3): un
 * backend guionizado por comando (lo que la prueba no fija responde como un
 * equipo parado, con las salidas reales de Rust donde las hay) y el montaje
 * con los mismos proveedores que la app. Ningún motor real se consulta.
 */
import { StrictMode, type ReactNode } from "react";
import { render } from "@testing-library/react";
import { vi } from "vitest";
import roomGolden from "../../../lib/__tests__/fixtures/room.golden.json";
import liveGolden from "../../../lib/__tests__/fixtures/system_live_get.golden.json";
import reportGolden from "../../../lib/__tests__/fixtures/support_report_get.golden.json";
import systemFactsGolden from "../../../lib/__tests__/fixtures/system_facts_get.golden.json";
import { I18nProvider } from "../../../i18n/I18nProvider";
import { supervisorStatus } from "../../../lib/__tests__/inferenceTestKit";
import { EngineStatusProvider } from "../../../lib/engineStatus";
import { ManagedEngineStatusProvider } from "../../../lib/managedEngineStatus";
import { PreferencesProvider } from "../../../lib/preferences";
import type { StoredProfileDto } from "../../../lib/profiles";
import type { StrataProfileEnvelopeDto } from "../../../lib/strataService";
import type { SupervisorStatusDto } from "../../../lib/supervisor";
import { SupervisorStatusProvider } from "../../../lib/supervisorStatus";
import { managedStatusFor, strataServiceFor } from "../../engine-studio/__tests__/engineHomeKit";

export type Answer = (args: Record<string, unknown> | undefined) => unknown;

export const STOPPED = supervisorStatus({ state: "stopped", active: false, profileId: null, pid: null });

export function basaltProfile(id: string, name: string): StoredProfileDto {
  return {
    schemaVersion: 1,
    createdAtMs: 1_700_000_000_000,
    updatedAtMs: 1_700_000_000_000,
    profile: {
      id,
      name,
      exePath: "C:\\Basalt\\bin\\basalt.exe",
      pythonPath: null,
      modelPath: "D:\\modelos\\qwen.basalt",
      port: 8081,
      maxContext: 8192,
      gpu: { kind: "auto" },
      gpuMode: null,
      gpuShare: [],
      peerReserveMib: 0,
      kv: "fp8",
      kvResident: 0,
      expertCache: { mode: "auto" },
      vramReserveMib: 0,
      ramReserveMib: 0,
      residentExperts: false,
      parallel: 1,
      slotFullContext: false,
    },
  };
}

export function strataProfile(id: string, name: string): StrataProfileEnvelopeDto {
  return {
    schemaVersion: 1,
    createdAtMs: 1_700_000_000_000,
    updatedAtMs: 1_700_000_000_000,
    profile: {
      id,
      name,
      installRoot: "C:\\ficticio\\Strata",
      runConfig: "C:\\ficticio\\Strata\\hy4.json",
      family: "hy4-flash",
      model: "SQ-10",
      contextTokens: 32768,
      port: 8080,
    },
  };
}

/** Instalaciones de la app que usan los perfiles: dan la versión del motor. */
export const INSTALLATIONS = [
  {
    id: "inst-basalt",
    engineId: "basalt",
    exePath: "C:\\Basalt\\bin\\basalt.exe",
    version: "0.7.2",
    versionBasis: "known",
    platform: "windows",
    verification: "exeExists",
    compatibility: "unknown",
    source: "appInstallation",
  },
  {
    id: "inst-strata",
    engineId: "strata",
    exePath: "C:\\ficticio\\Strata\\bin\\strata.cmd",
    version: "0.2.29",
    versionBasis: "known",
    platform: "windows",
    verification: "exeExists",
    compatibility: "unknown",
    source: "appInstallation",
  },
];

/** Servicio de Strata en marcha con su ciclo de vida real (modelo y puerto). */
export function strataServiceRunning(generation = 2, profileId = "perfil-strata-1") {
  return {
    state: "ready",
    generation,
    engine: "strata",
    profileId,
    pid: 4242,
    exitCode: null,
    uptimeMs: 5_000,
    lastError: null,
    lifecycle: {
      events: [
        { event: "starting", profile: null, modelId: "Qwen3.8-Flash-Next", pid: 4242 },
        {
          event: "ready",
          instanceId: "inst-abc",
          pid: 4242,
          apiUrl: "http://127.0.0.1:8080",
          boundHost: "127.0.0.1",
          boundPort: 8080,
          modelId: "Qwen3.8-Flash-Next",
          modelState: "ready",
          apiState: "ready",
        },
      ],
      garbageLines: 0,
      truncatedLines: 0,
    },
    failure: null,
    startingDetail: null,
  };
}

export const NO_LOGS = {
  generation: 0,
  records: [],
  recordsInBuffer: 0,
  snapshotCapped: false,
  bufferDiscontinuity: false,
  droppedRecords: 0,
  clearedRecords: 0,
  truncatedRecords: 0,
};

export const NO_DIAGNOSIS = {
  generation: 0,
  findings: [],
  recordsAnalyzed: 0,
  recordsInBuffer: 0,
  snapshotCapped: false,
  bufferDiscontinuity: false,
  droppedRecords: 0,
  clearedRecords: 0,
  truncatedRecords: 0,
};

/** El estado del supervisor de la prueba (lo leen las respuestas por omisión). */
export interface Script {
  status: SupervisorStatusDto;
  basalt: StoredProfileDto[];
  strata: StrataProfileEnvelopeDto[];
  /** Motor de la ejecución para `managed_service_status` / `strata_service_status`. */
  engine: "basalt" | "strata";
  answers: Record<string, Answer>;
}

export function newScript(): Script {
  return { status: STOPPED, basalt: [], strata: [], engine: "basalt", answers: {} };
}

/** Responde a `invoke` con lo que fija la prueba y, si no, con lo de un
 *  equipo parado y las salidas reales de Rust. */
export function installBackend(invokeMock: ReturnType<typeof vi.fn>, script: Script): void {
  invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    const own = script.answers[command];
    if (own !== undefined) return own(args);
    switch (command) {
      case "supervisor_status":
        return script.status;
      case "profiles_list":
        return script.basalt;
      case "strata_profiles_list":
        return script.strata;
      case "engine_installations_scan":
        return { installations: INSTALLATIONS, warnings: [], scannedAtMs: 1_700_000_000_000, truncated: false };
      case "managed_service_status":
        return managedStatusFor(script.status, script.engine);
      case "strata_service_status":
        return strataServiceFor(script.status, script.engine);
      case "profiles_validate":
        return { ok: true, issues: [] };
      case "paths_check":
        return [];
      case "strata_profile_check":
        return { config: null, tuning: [], issues: [] };
      case "system_facts_get":
        return systemFactsGolden[0];
      case "managed_run_logs":
        return NO_LOGS;
      case "managed_run_diagnostics":
        return NO_DIAGNOSIS;
      case "system_live_get":
        return liveGolden[0];
      case "system_live_stop":
        return null;
      case "room_programs":
        return roomGolden.room;
      case "support_report_get":
        return reportGolden;
      default:
        throw new Error(`comando IPC no guionizado en la prueba: ${command}`);
    }
  });
}

export function callsOf(invokeMock: ReturnType<typeof vi.fn>, command: string): unknown[][] {
  return invokeMock.mock.calls.filter(([name]) => name === command);
}

/** Monta con los proveedores de la app, en el modo y el idioma dados. */
export function mountWithApp(
  node: ReactNode,
  userMode: "simple" | "advanced",
  language: "es" | "en" = "es",
): void {
  localStorage.setItem("law.preferences.v1", JSON.stringify({ userMode, language }));
  render(
    <StrictMode>
      <PreferencesProvider>
        <I18nProvider>
          <EngineStatusProvider>
            <SupervisorStatusProvider>
              <ManagedEngineStatusProvider>{node}</ManagedEngineStatusProvider>
            </SupervisorStatusProvider>
          </EngineStatusProvider>
        </I18nProvider>
      </PreferencesProvider>
    </StrictMode>,
  );
}
