/**
 * Idioma de la interfaz en React (T3b, fase 4a).
 *
 * `I18nProvider` lee la preferencia (`law.preferences.v1`), la resuelve
 * («Sistema» → idioma del equipo, en vivo) y pone `<html lang>`. `useI18n()`
 * da el idioma y su diccionario. Sin provider (pruebas que montan una
 * pantalla suelta, ventana experimental: D8) el idioma es el español, el de
 * siempre.
 */
import { createContext, useContext, useEffect, useLayoutEffect, useState, type ReactNode } from "react";
import { usePreferences } from "../lib/preferences";
import { ES, i18nFor, type I18n, type Messages } from "./index";
import { localeOf, resolveLanguage, type Language } from "./language";

export type { I18n } from "./index";

const I18nContext = createContext<I18n>(ES);

export function I18nProvider({ children }: { children: ReactNode }) {
  const { language: preference } = usePreferences();
  const [language, setLanguage] = useState<Language>(() => resolveLanguage(preference));

  useEffect(() => {
    setLanguage(resolveLanguage(preference));
    if (preference !== "system" || typeof window === "undefined") return undefined;
    const onChange = () => setLanguage(resolveLanguage("system"));
    window.addEventListener("languagechange", onChange);
    return () => window.removeEventListener("languagechange", onChange);
  }, [preference]);

  useLayoutEffect(() => {
    document.documentElement.lang = localeOf(language);
  }, [language]);

  // `i18nFor` devuelve objetos constantes: el valor solo cambia con el idioma.
  return <I18nContext.Provider value={i18nFor(language)}>{children}</I18nContext.Provider>;
}

export function useI18n(): I18n {
  return useContext(I18nContext);
}

/** Atajo: solo el diccionario. */
export function useT(): Messages {
  return useContext(I18nContext).t;
}
