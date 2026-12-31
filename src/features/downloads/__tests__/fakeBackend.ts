/**
 * Backend guionizado para las pruebas de descargas globales: guarda el estado
 * FUERA de la interfaz (como Rust), así que desmontar la app y volver a
 * montarla equivale a recargar la ventana. Los datos son los golden reales.
 */
import catalogGolden from "../../../lib/__tests__/fixtures/model_catalog.golden.json";
import inventoryGolden from "../../../lib/__tests__/fixtures/model_inventory.golden.json";
import strataCatalogGolden from "../../../lib/__tests__/fixtures/strata_model_catalog.golden.json";
import strataScanGolden from "../../../lib/__tests__/fixtures/strata_models_scan.golden.json";
import downloadsGolden from "../../../lib/__tests__/fixtures/model_downloads.golden.json";
import pendingGolden from "../../../lib/__tests__/fixtures/model_downloads_pending.golden.json";
import recommendGolden from "../../../lib/__tests__/fixtures/model_recommend_report.golden.json";
import dependenciesGolden from "../../../lib/__tests__/fixtures/engine_installation_dependencies.golden.json";
import splitGolden from "../../../lib/__tests__/fixtures/split_proposal.golden.json";
import { supervisorStatus } from "../../../lib/__tests__/inferenceTestKit";
import type {
  ActiveDownloadDto,
  DownloadTargetDto,
  ModelDownloadsDto,
  PendingDownloadsDto,
} from "../../../lib/modelDownloads";
import type { CandidateDto } from "../../../lib/recommender";
import type { StrataDownloadPhaseDto, StrataDownloadProgressDto } from "../../../lib/strataModels";
import type { SupervisorStatusDto } from "../../../lib/supervisor";

export const SQ10 = "strata:inkling-2-mini/SQ-10";
const ROOT = "C:\\ficticio\\engines\\strata\\0.2.34";
const PROFILE = "strata-sq10";
const samples = downloadsGolden as unknown as ModelDownloadsDto[];
/** Descarga de SQ-10 en curso, tal como la serializa Rust. */
const activeSample = samples[2]!.active!;

export function candidateOf(variantId: string): CandidateDto {
  const row = catalogGolden.rows.find((r) => r.candidate.variantId === variantId)!;
  return structuredClone(row.candidate) as unknown as CandidateDto;
}

type Pending = { resolve: (value: unknown) => void; reject: (reason: unknown) => void };

export class FakeBackend {
  downloads: ModelDownloadsDto = { active: null, last: null, flow: null };
  supervisor: SupervisorStatusDto = supervisorStatus({
    state: "stopped",
    active: false,
    profileId: null,
    pid: null,
  });
  /** `false` = el motor aún no está instalado. */
  strataInstalled = true;
  /** llama.cpp instalado por la app (por defecto, no). */
  llamaInstalled = false;
  /** Instalación del motor en curso (estado que da el backend). */
  installing = false;
  modelPresent = false;
  profiles: unknown[] = [];
  llamaProfiles: unknown[] = [];
  /** Resultados de pruebas de velocidad (T7). */
  speedTests: unknown[] = [];
  /** Al arrancar: `ready` (por defecto) o se queda `starting`. */
  startState: "ready" | "starting" = "ready";
  /** Rechazo del arranque (forma de `SupervisorCommandError`). */
  startError: { code: string; message: { code: string; params: Record<string, unknown> }; issues: [] } | null = null;
  /** A medias y espacio libre (T6): por defecto, nada a medias. */
  pendingDownloads = structuredClone(pendingGolden[1]!) as unknown as PendingDownloadsDto;
  pendingError: unknown = null;
  discardError: unknown = null;
  calls: { command: string; args: Record<string, unknown> | undefined }[] = [];
  /** La consulta de descargas llega tarde: sigue contando la última en curso. */
  staleStatus = false;
  private lastActive: ActiveDownloadDto | null = null;
  private channel: { onmessage?: (progress: StrataDownloadProgressDto) => void } | null = null;
  private pending: Pending | null = null;

  callsOf(command: string) {
    return this.calls.filter((call) => call.command === command).map((call) => call.args);
  }

  /** Una descarga en curso que esta interfaz no pidió. */
  beginDownload(percent: number): void {
    this.downloads = { ...this.downloads, last: null, active: this.at(percent) };
  }

  progress(percent: number): void {
    this.downloads = { ...this.downloads, active: this.at(percent) };
  }

  /** Lo que el instalador de Strata dice que hace (por el canal y al
   *  consultarlo). Sin `percent`, un paso que no baja nada; `writeSpeed` =
   *  lo que se mide que escribe en el disco. */
  installer(phase: StrataDownloadPhaseDto, percent: number | null = null, writeSpeed = 0): void {
    const active = this.at(percent ?? 0);
    active.strata!.phase = phase;
    active.strata!.writeSpeedBytesPerSec = writeSpeed;
    if (percent === null) {
      active.strata = { ...active.strata!, label: "", doneBytes: 0, totalBytes: 0 };
    }
    this.downloads = { ...this.downloads, active };
    this.lastActive = active;
    this.channel?.onmessage?.(structuredClone(active.strata!));
  }

  private at(percent: number): ActiveDownloadDto {
    const active = structuredClone(activeSample);
    active.strata!.totalBytes = 10_000_000_000;
    active.strata!.doneBytes = percent * 100_000_000;
    return active;
  }

  finishDownload(outcome: "completed" | "cancelled" | "failed" = "completed"): void {
    const target: DownloadTargetDto = activeSample.target;
    const error = {
      code: outcome === "cancelled" ? "cancelled" : "installerFailed",
      message: {
        code: outcome === "cancelled" ? "strataDownload.error.cancelled" : "modelDownload.error.unreachable",
        params: {},
      },
      detail: null,
    };
    this.downloads = {
      ...this.downloads,
      active: null,
      last: {
        target,
        outcome,
        code: outcome === "completed" ? null : error.code,
        message: outcome === "completed" ? null : error.message,
        finishedAtMs: 1,
      },
    };
    if (outcome === "completed") this.modelPresent = true;
    const pending = this.pending;
    this.pending = null;
    this.channel = null;
    if (outcome === "completed") {
      pending?.resolve({
        installationId: "app-strata",
        family: "inkling-2-mini",
        model: "SQ-10",
        contextTokens: 32768,
        runConfig: this.runConfig().path,
        finishedAtMs: 1,
      });
    } else pending?.reject(error);
  }

  /** La ventana se recargó: la respuesta del comando ya no llega a nadie. */
  dropReplies(): void {
    this.pending?.reject(new Error("la ventana se recargó"));
    this.pending = null;
    this.channel = null;
  }

  private runConfig() {
    return {
      ...strataScanGolden.runConfigs[0]!,
      tag: "sq-10",
      path: "C:\\ficticio\\Strata\\install\\strata-inkling-2-mini-sq-10.json",
      modelName: "Inkling 2 Mini SQ-10",
      gpu: null,
    };
  }

  handle = async (command: string, args?: Record<string, unknown>): Promise<unknown> => {
    this.calls.push({ command, args });
    switch (command) {
      case "model_downloads_status":
        return structuredClone(
          this.staleStatus ? { ...this.downloads, active: this.lastActive } : this.downloads,
        );
      case "model_downloads_dismiss":
        this.downloads = { ...this.downloads, last: null };
        return null;
      case "install_flow_set": {
        const candidate = args!.candidate as CandidateDto;
        this.downloads = {
          ...this.downloads,
          flow: {
            target: { ...candidate, modelName: candidate.modelName, label: candidate.label },
            candidate: structuredClone(candidate),
            paused: args!.paused as boolean,
          },
        };
        return null;
      }
      case "install_flow_clear":
        this.downloads = { ...this.downloads, flow: null };
        return null;
      case "model_catalog":
        return catalogGolden;
      case "model_downloads_pending":
        if (this.pendingError !== null) throw structuredClone(this.pendingError);
        return structuredClone(this.pendingDownloads);
      case "basalt_model_download_discard":
        if (this.discardError !== null) throw structuredClone(this.discardError);
        this.pendingDownloads.partials = this.pendingDownloads.partials.filter(
          (item) => item.packId !== args!.packId,
        );
        return true;
      case "model_recommend":
        return recommendGolden;
      case "system_facts_get":
        throw { code: "probeFailed", message: "sin sondeo en la prueba" };
      case "model_inventory":
        return inventoryGolden;
      case "supervisor_status":
        return this.supervisor;
      case "engine_install_status":
        return {
          inProgress: this.installing,
          engineId: this.installing ? "strata" : null,
          version: null,
          startedAtMs: null,
          progress: null,
        };
      case "engine_prepare_status":
        return { inProgress: false, installationId: null, startedAtMs: null, progress: null };
      case "engine_installations_scan":
        return {
          installations: [
            { shown: this.strataInstalled, engineId: "strata", exePath: `${ROOT}\\bin\\strata.cmd`, version: "0.2.34" },
            { shown: this.llamaInstalled, engineId: "llama-cpp", exePath: "C:\\l\\llama-server.exe", version: "1.2.0" },
          ]
            .filter(({ shown }) => shown)
            .map(({ engineId, exePath, version }) => ({
              id: `app-${engineId}`,
              engineId,
              exePath,
              version,
              versionBasis: "known",
              platform: "windows",
              verification: "exeExists",
              compatibility: "supported",
              source: "appInstallation",
            })),
          warnings: [],
          scannedAtMs: 1,
          truncated: false,
        };
      case "engine_installation_dependencies":
        return dependenciesGolden;
      case "strata_model_catalog":
        return strataCatalogGolden;
      case "strata_models_scan":
        return { ...strataScanGolden, runConfigs: this.modelPresent ? [this.runConfig()] : [] };
      case "strata_model_download":
        this.beginDownload(0);
        this.channel = args!.onProgress as typeof this.channel;
        return new Promise((resolve, reject) => {
          this.pending = { resolve, reject };
        });
      case "strata_model_download_cancel":
        this.finishDownload("cancelled");
        return true;
      case "strata_model_cards":
        return {};
      case "profiles_list":
        return [];
      case "llama_profiles_list":
        return this.llamaProfiles;
      case "llama_split_propose":
        return splitGolden.better;
      case "speed_test_status":
        return { running: null, last: null };
      case "speed_test_results":
        return this.speedTests;
      case "strata_profiles_list":
        return this.profiles;
      case "strata_profiles_create": {
        const envelope = {
          schemaVersion: 1,
          createdAtMs: 1,
          updatedAtMs: 1,
          profile: { ...(args!.profile as object), id: PROFILE },
        };
        this.profiles = [envelope];
        return envelope;
      }
      case "strata_service_start":
        if (this.startError !== null) throw structuredClone(this.startError);
        this.supervisor = supervisorStatus({
          state: this.startState,
          active: true,
          profileId: PROFILE,
          pid: 7,
        });
        return this.supervisor;
      case "supervisor_stop":
        this.supervisor = supervisorStatus({
          state: "stopped",
          active: false,
          profileId: PROFILE,
          pid: null,
        });
        return this.supervisor;
      default:
        throw new Error(`comando IPC no guionizado en la prueba: ${command}`);
    }
  };
}

/** Espera larga de una aserción que depende del sondeo (1/s). */
export const SLOW = { timeout: 4_000 };

export function setPreferences(language: "es" | "en", userMode: "simple" | "advanced" = "simple") {
  localStorage.setItem(
    "law.preferences.v1",
    JSON.stringify({ theme: "dark", userMode, sidebarCollapsed: false, language }),
  );
}
