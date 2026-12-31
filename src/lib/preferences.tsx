import {
  createContext,
  useContext,
  useEffect,
  useLayoutEffect,
  useMemo,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";
import { isLanguagePreference, type LanguagePreference } from "../i18n/language";

/**
 * Tema elegido (T3b): «Sistema» sigue a `prefers-color-scheme` en vivo;
 * «Noche» (`dark`) y «Día» (`light`) lo fijan. Los valores guardados antes de
 * T3b (`dark`/`light`) se respetan tal cual.
 */
export type Theme = "system" | "dark" | "light";

/** Tema que se pinta: el elegido, o el del sistema si se eligió «Sistema». */
export type ResolvedTheme = "dark" | "light";

/** Modo de usuario: sencillo (principiante) o avanzado. */
export type UserMode = "simple" | "advanced";

/**
 * Animaciones (T3b · fase 5; T6 · fase 5d). `system` hace lo que diga el
 * sistema (`prefers-reduced-motion`). `on` las muestra aunque el sistema las
 * tenga apagadas: Windows lo hace con «mejor rendimiento», que no es pedir
 * menos movimiento por salud. `off` las quita siempre.
 */
export type Animations = "system" | "on" | "off";

/** Lo que se pinta: `data-law-motion` en `<html>`. */
export type Motion = "full" | "reduced";

export interface Preferences {
  theme: Theme;
  /** Modo de ESTA sesión; al abrir la app vale lo que diga `startMode`. */
  userMode: UserMode;
  /** T3b · fase 5: «Modo al abrir» (Ajustes). */
  startMode: UserMode;
  /** «Animaciones» (Ajustes). */
  animations: Animations;
  /** Ya se preguntó si verlas con el sistema en contra: no se repite. */
  animationsAsked: boolean;
  /** T6 · fase 5d: arrancar el motor al abrir la app (Ajustes). */
  autoStart: boolean;
  /** Lo ha elegido el usuario. Hasta T10 (fase 2) venía apagado de fábrica y se guardaba así
   *  sin que nadie lo hubiera tocado: eso no cuenta. */
  autoStartChosen: boolean;
  /** T16: preguntar a GitHub si hay una versión nueva, y avisar (Ajustes). */
  checkUpdates: boolean;
  sidebarCollapsed: boolean;
  /** T3: lista de conversaciones del chat oculta (se recuerda la elección). */
  chatListHidden: boolean;
  /** T3b: panel «Detalles» del chat (Avanzado) cerrado (se recuerda). */
  chatDetailsHidden: boolean;
  /** T3b · fase 4a: idioma de la interfaz (por defecto, el del sistema). */
  language: LanguagePreference;
  /**
   * Puerto del motor Basalt en 127.0.0.1. `null` = sin configurar: la app no
   * comprueba ni asume ningún motor hasta que el usuario indique uno.
   */
  enginePort: number | null;
}

const STORAGE_KEY = "law.preferences.v1";

const DEFAULTS: Preferences = {
  theme: "system",
  userMode: "simple",
  startMode: "simple",
  animations: "system",
  animationsAsked: false,
  autoStart: true,
  autoStartChosen: false,
  checkUpdates: true,
  sidebarCollapsed: false,
  chatListHidden: false,
  chatDetailsHidden: false,
  language: "system",
  enginePort: null,
};

function isTheme(value: unknown): value is Theme {
  return value === "system" || value === "dark" || value === "light";
}

const LIGHT_QUERY = "(prefers-color-scheme: light)";

/** Tema del sistema; sin `matchMedia` (entornos sin ventana), Noche. */
export function systemTheme(): ResolvedTheme {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") return "dark";
  // Solo «claro» si el sistema lo dice; cualquier otra respuesta, Noche.
  return window.matchMedia(LIGHT_QUERY).matches ? "light" : "dark";
}

export function resolveTheme(theme: Theme): ResolvedTheme {
  return theme === "system" ? systemTheme() : theme;
}

function applyDocumentTheme(resolved: ResolvedTheme): void {
  document.documentElement.dataset.lawTheme = resolved;
}

/**
 * Aplica el tema guardado ANTES del primer `render` (desde `main.tsx`): sin
 * parpadeo del tema por defecto y sin script en línea en `index.html` (la CSP
 * no lo admite y no se toca).
 */
export function applyStoredTheme(): void {
  applyDocumentTheme(resolveTheme(loadPreferences().theme));
}

function isAnimations(value: unknown): value is Animations {
  return value === "system" || value === "on" || value === "off";
}

const REDUCED_QUERY = "(prefers-reduced-motion: reduce)";

function systemReducesMotion(): boolean {
  return typeof window.matchMedia === "function" && window.matchMedia(REDUCED_QUERY).matches;
}

function onSystemMotion(notify: () => void): () => void {
  if (typeof window.matchMedia !== "function") return () => undefined;
  const query = window.matchMedia(REDUCED_QUERY);
  query.addEventListener("change", notify);
  return () => query.removeEventListener("change", notify);
}

const resolveMotion = (animations: Animations, systemReduced: boolean): Motion =>
  animations === "off" || (animations === "system" && systemReduced) ? "reduced" : "full";

function applyDocumentMotion(motion: Motion): void {
  document.documentElement.dataset.lawMotion = motion;
}

/** Como `applyStoredTheme`: antes del primer `render`, sin un solo destello. */
export function applyStoredMotion(): void {
  applyDocumentMotion(resolveMotion(loadPreferences().animations, systemReducesMotion()));
}

function isUserMode(value: unknown): value is UserMode {
  return value === "simple" || value === "advanced";
}

/** Mismo rango que valida el backend Rust (1024–65535). */
function isEnginePort(value: unknown): value is number {
  return (
    typeof value === "number" &&
    Number.isInteger(value) &&
    value >= 1024 &&
    value <= 65_535
  );
}

function loadPreferences(): Preferences {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (raw === null) return DEFAULTS;
    const parsed: unknown = JSON.parse(raw);
    if (typeof parsed !== "object" || parsed === null) return DEFAULTS;
    const p = parsed as Partial<Preferences> & { motion?: unknown };
    // Antes de la fase 5 solo se guardaba el último modo usado: quien ya
    // tenía la app sigue abriéndola en él hasta que elija otra cosa.
    const lastMode = isUserMode(p.userMode) ? p.userMode : DEFAULTS.startMode;
    const startMode = isUserMode(p.startMode) ? p.startMode : lastMode;
    return {
      theme: isTheme(p.theme) ? p.theme : DEFAULTS.theme,
      userMode: startMode,
      startMode,
      // Hasta la fase 5d era `motion`, y su «full» también obedecía al sistema.
      animations: isAnimations(p.animations)
        ? p.animations
        : p.motion === "reduced"
          ? "off"
          : DEFAULTS.animations,
      animationsAsked:
        typeof p.animationsAsked === "boolean" ? p.animationsAsked : DEFAULTS.animationsAsked,
      autoStart:
        p.autoStartChosen === true && typeof p.autoStart === "boolean"
          ? p.autoStart
          : DEFAULTS.autoStart,
      autoStartChosen: p.autoStartChosen === true,
      checkUpdates: typeof p.checkUpdates === "boolean" ? p.checkUpdates : DEFAULTS.checkUpdates,
      sidebarCollapsed:
        typeof p.sidebarCollapsed === "boolean"
          ? p.sidebarCollapsed
          : DEFAULTS.sidebarCollapsed,
      chatListHidden:
        typeof p.chatListHidden === "boolean" ? p.chatListHidden : DEFAULTS.chatListHidden,
      chatDetailsHidden:
        typeof p.chatDetailsHidden === "boolean"
          ? p.chatDetailsHidden
          : DEFAULTS.chatDetailsHidden,
      language: isLanguagePreference(p.language) ? p.language : DEFAULTS.language,
      enginePort: isEnginePort(p.enginePort) ? p.enginePort : DEFAULTS.enginePort,
    };
  } catch {
    return DEFAULTS;
  }
}

interface PreferencesContextValue extends Preferences {
  /** Tema que se está pintando (el del sistema si `theme` es «system»). */
  resolvedTheme: ResolvedTheme;
  /** El sistema tiene las animaciones apagadas. */
  systemReducedMotion: boolean;
  setTheme: (theme: Theme) => void;
  /** Cambia el modo de esta sesión (selector de la cabecera). */
  setUserMode: (mode: UserMode) => void;
  /** Elige el modo de las próximas aperturas; no toca la sesión actual. */
  setStartMode: (mode: UserMode) => void;
  setAnimations: (animations: Animations) => void;
  setAutoStart: (autoStart: boolean) => void;
  setCheckUpdates: (checkUpdates: boolean) => void;
  toggleSidebar: () => void;
  setChatListHidden: (hidden: boolean) => void;
  setChatDetailsHidden: (hidden: boolean) => void;
  setLanguage: (language: LanguagePreference) => void;
  setEnginePort: (port: number | null) => void;
}

const PreferencesContext = createContext<PreferencesContextValue | null>(null);

export function PreferencesProvider({ children }: { children: ReactNode }) {
  const [prefs, setPrefs] = useState<Preferences>(loadPreferences);
  const [system, setSystem] = useState<ResolvedTheme>(systemTheme);
  const resolvedTheme: ResolvedTheme = prefs.theme === "system" ? system : prefs.theme;
  const systemReducedMotion = useSyncExternalStore(onSystemMotion, systemReducesMotion);
  const motion = resolveMotion(prefs.animations, systemReducedMotion);

  // «Sistema» sigue al sistema en vivo (solo mientras está elegido).
  useEffect(() => {
    if (prefs.theme !== "system") return;
    if (typeof window.matchMedia !== "function") return;
    const query = window.matchMedia(LIGHT_QUERY);
    const onChange = () => setSystem(systemTheme());
    onChange();
    query.addEventListener("change", onChange);
    return () => query.removeEventListener("change", onChange);
  }, [prefs.theme]);

  // El tema se aplica antes de pintar (sin parpadeo al cambiarlo).
  useLayoutEffect(() => {
    applyDocumentTheme(resolvedTheme);
  }, [resolvedTheme]);

  useLayoutEffect(() => {
    applyDocumentMotion(motion);
  }, [motion]);

  // Aplicar y persistir preferencias (localStorage del WebView2).
  useEffect(() => {
    document.documentElement.dataset.lawMode = prefs.userMode;
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(prefs));
    } catch {
      /* almacenamiento no disponible: la sesión sigue siendo usable */
    }
  }, [prefs]);

  const value = useMemo<PreferencesContextValue>(
    () => ({
      ...prefs,
      resolvedTheme,
      systemReducedMotion,
      setTheme: (theme) => setPrefs((prev) => ({ ...prev, theme })),
      setUserMode: (userMode) => setPrefs((prev) => ({ ...prev, userMode })),
      setStartMode: (startMode) => setPrefs((prev) => ({ ...prev, startMode })),
      // Elegir es también responder a la pregunta.
      setAnimations: (animations) =>
        setPrefs((prev) => ({ ...prev, animations, animationsAsked: true })),
      setAutoStart: (autoStart) =>
        setPrefs((prev) => ({ ...prev, autoStart, autoStartChosen: true })),
      setCheckUpdates: (checkUpdates) => setPrefs((prev) => ({ ...prev, checkUpdates })),
      toggleSidebar: () =>
        setPrefs((prev) => ({
          ...prev,
          sidebarCollapsed: !prev.sidebarCollapsed,
        })),
      setChatListHidden: (chatListHidden) => setPrefs((prev) => ({ ...prev, chatListHidden })),
      setChatDetailsHidden: (chatDetailsHidden) =>
        setPrefs((prev) => ({ ...prev, chatDetailsHidden })),
      setLanguage: (language) => setPrefs((prev) => ({ ...prev, language })),
      setEnginePort: (enginePort) => setPrefs((prev) => ({ ...prev, enginePort })),
    }),
    [prefs, resolvedTheme, systemReducedMotion],
  );

  return (
    <PreferencesContext.Provider value={value}>
      {children}
    </PreferencesContext.Provider>
  );
}

/** Acceso a preferencias; lanza si se usa fuera de PreferencesProvider. */
export function usePreferences(): PreferencesContextValue {
  const ctx = useContext(PreferencesContext);
  if (ctx === null) {
    throw new Error("usePreferences debe usarse dentro de PreferencesProvider");
  }
  return ctx;
}
