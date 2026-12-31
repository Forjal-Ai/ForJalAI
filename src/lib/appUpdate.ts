/**
 * Versiones nuevas de ForJalAI (T16): espejo de `src-tauri/src/app_update.rs`. Rust decide si toca
 * preguntar, y nada se baja sin que lo pida el usuario.
 */
import { Channel, invoke } from "@tauri-apps/api/core";
import { BackendError, ContractShapeError, type BackendMessage } from "./contractError";
import { isNullableUiText, isUiText, type UiTextDto } from "./uiText";

export interface NewerDto {
  version: string;
  publishedAtMs: number | null;
  /** Lo que se baja. `null` = no se puede poner desde aquí: hay que bajarla de su página. */
  setupBytes: number | null;
}

export interface AppUpdateDto {
  current: string;
  /** `false` = no hay a quién preguntar todavía. */
  enabled: boolean;
  askedAtMs: number | null;
  /** Toca volver a preguntar. */
  outdated: boolean;
  newer: NewerDto | null;
  /** Por qué no se ha podido saber. */
  problem: UiTextDto | null;
}

export interface AppUpdateProgressDto {
  receivedBytes: number;
  totalBytes: number;
}

type Fields = Record<string, unknown>;
const isRecord = (value: unknown): value is Fields => typeof value === "object" && value !== null;
const isCount = (value: unknown): value is number =>
  typeof value === "number" && Number.isInteger(value) && value >= 0;
const isCountOrNull = (value: unknown): boolean => value === null || isCount(value);

export function isAppUpdate(value: unknown): value is AppUpdateDto {
  if (!isRecord(value)) return false;
  const { newer } = value;
  return (
    typeof value.current === "string" &&
    typeof value.enabled === "boolean" &&
    isCountOrNull(value.askedAtMs) &&
    typeof value.outdated === "boolean" &&
    isNullableUiText(value.problem) &&
    (newer === null ||
      (isRecord(newer) &&
        typeof newer.version === "string" &&
        newer.version !== "" &&
        isCountOrNull(newer.publishedAtMs) &&
        isCountOrNull(newer.setupBytes)))
  );
}

export function isAppUpdateProgress(value: unknown): value is AppUpdateProgressDto {
  return isRecord(value) && isCount(value.receivedBytes) && isCount(value.totalBytes);
}

/** `code` «cancelled»: lo ha parado el usuario, y no es un fallo. */
export class AppUpdateError extends BackendError {
  constructor(
    readonly code: string,
    message: BackendMessage,
  ) {
    super(message);
    this.name = "AppUpdateError";
  }
}

const checked = (response: unknown): AppUpdateDto => {
  if (!isAppUpdate(response)) throw new ContractShapeError("appUpdate");
  return response;
};

/** Lo que se sabe, sin preguntar a nadie. */
export const appUpdateGet = async (): Promise<AppUpdateDto> => checked(await invoke("app_update_get"));

/** Pregunta a GitHub si toca. `asked`: lo pide el usuario, así que toca. */
export const appUpdateCheck = async (asked: boolean): Promise<AppUpdateDto> =>
  checked(await invoke("app_update_check", { asked }));

/** La baja y se la da al instalador. Cuando acaba, ForJalAI ya se está cerrando. */
export async function appUpdateInstall(
  onProgress: (progress: AppUpdateProgressDto) => void,
): Promise<void> {
  const channel = new Channel<unknown>();
  channel.onmessage = (message) => {
    if (isAppUpdateProgress(message)) onProgress(message);
  };
  try {
    await invoke("app_update_install", { onProgress: channel });
  } catch (rejection) {
    if (isRecord(rejection) && typeof rejection.code === "string" && isUiText(rejection.message)) {
      throw new AppUpdateError(rejection.code, rejection.message);
    }
    throw rejection;
  }
}

export const appUpdateCancel = (): Promise<boolean> => invoke("app_update_cancel");
