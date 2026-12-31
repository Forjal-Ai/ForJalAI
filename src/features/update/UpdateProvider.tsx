/**
 * La versión nueva de ForJalAI, si la hay (T16). Vive por encima de las páginas: el aviso de la esquina
 * y la fila de Ajustes enseñan lo mismo, y cambiar de sección no corta la descarga.
 *
 * Pregunta al abrirse y al volver a la ventana, nunca con un reloj: en reposo no gasta nada. Cada
 * cuánto se le pregunta de verdad a GitHub lo decide Rust.
 */
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { useI18n } from "../../i18n/I18nProvider";
import {
  AppUpdateError,
  appUpdateCancel,
  appUpdateCheck,
  appUpdateGet,
  appUpdateInstall,
  type AppUpdateDto,
} from "../../lib/appUpdate";
import { errorText } from "../../lib/contractError";
import { isTauriRuntime } from "../../lib/engine";
import { usePreferences } from "../../lib/preferences";
import { useAnyTurn } from "../../lib/turnElsewhere";
import { useOptionalDownloads } from "../downloads/DownloadsProvider";

export type InstallStep =
  | { kind: "idle" }
  | { kind: "downloading"; received: number; total: number }
  /** El instalador ya está abierto, y ForJalAI se está cerrando. */
  | { kind: "closing" }
  | { kind: "failed"; message: string };

export interface AppUpdate {
  readonly about: AppUpdateDto;
  readonly checking: boolean;
  readonly step: InstallStep;
  /** Por qué no se puede actualizar en este momento: cortaría lo que hay a medias. */
  readonly wait: "answer" | "download" | null;
  readonly check: () => void;
  readonly install: () => void;
  readonly cancel: () => void;
}

const UpdateContext = createContext<AppUpdate | null>(null);

/** `null` = no hay a quién preguntar, o no se sabe. */
export const useAppUpdate = (): AppUpdate | null => useContext(UpdateContext);

export function UpdateProvider({ children }: { children: ReactNode }) {
  const i18n = useI18n();
  const { checkUpdates } = usePreferences();
  const answering = useAnyTurn();
  const downloading = useOptionalDownloads()?.active != null;
  const [about, setAbout] = useState<AppUpdateDto | null>(null);
  const [checking, setChecking] = useState(false);
  const [step, setStep] = useState<InstallStep>({ kind: "idle" });
  const latest = useRef({ about, busy: false, i18n });
  latest.current = { ...latest.current, about, i18n };

  const ask = useCallback(async (how: () => Promise<AppUpdateDto>) => {
    if (latest.current.busy) return;
    latest.current.busy = true;
    try {
      setAbout(await how());
    } catch {
      // Sin respuesta de Rust no hay nada que ofrecer: se queda lo que se sabía.
    } finally {
      latest.current.busy = false;
    }
  }, []);

  useEffect(() => {
    if (!isTauriRuntime()) return undefined;
    void ask(checkUpdates ? () => appUpdateCheck(false) : appUpdateGet);
    if (!checkUpdates) return undefined;
    const onFocus = () => {
      const { about: known } = latest.current;
      // Entre medias pueden haber pasado las horas que vale la respuesta.
      if (known?.enabled === true) void ask(() => appUpdateCheck(false));
    };
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, [ask, checkUpdates]);

  const check = useCallback(() => {
    setChecking(true);
    void ask(() => appUpdateCheck(true)).finally(() => setChecking(false));
  }, [ask]);

  const install = useCallback(() => {
    const total = latest.current.about?.newer?.setupBytes ?? 0;
    setStep({ kind: "downloading", received: 0, total });
    appUpdateInstall(({ receivedBytes, totalBytes }) =>
      setStep({ kind: "downloading", received: receivedBytes, total: totalBytes }),
    ).then(
      () => setStep({ kind: "closing" }),
      (error: unknown) =>
        setStep(
          error instanceof AppUpdateError && error.code === "cancelled"
            ? { kind: "idle" }
            : { kind: "failed", message: errorText(error, latest.current.i18n) },
        ),
    );
  }, []);

  const cancel = useCallback(() => void appUpdateCancel().catch(() => undefined), []);
  const wait = answering ? "answer" : downloading ? "download" : null;
  const value = useMemo(
    () => (about?.enabled === true ? { about, checking, step, wait, check, install, cancel } : null),
    [about, checking, step, wait, check, install, cancel],
  ) as AppUpdate | null;
  return <UpdateContext.Provider value={value}>{children}</UpdateContext.Provider>;
}
