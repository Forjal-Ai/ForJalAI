/**
 * Idioma en React (T3b, fase 4a): sin provider, español; «Sistema» sigue el
 * idioma del equipo (también si cambia); la elección se recuerda; \`<html
 * lang>\` sigue al idioma; Ajustes cambia el idioma al momento y el menú
 * también se traduce.
 */
import { StrictMode } from "react";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { I18nProvider, useT } from "../I18nProvider";
import { PreferencesProvider } from "../../lib/preferences";
import { SettingsPage } from "../../features/settings/SettingsPage";
import { AppShell } from "../../layout/AppShell";
import { MessagesSquare, Cog } from "lucide-react";

const STORAGE_KEY = "law.preferences.v1";

function setSystemLanguages(languages: string[]): void {
  Object.defineProperty(navigator, "languages", { configurable: true, get: () => languages });
  Object.defineProperty(navigator, "language", { configurable: true, get: () => languages[0] ?? "" });
}

function Probe() {
  const t = useT();
  return <p data-testid="probe">{t.chat.newConversation}</p>;
}

function mount(children = <Probe />) {
  return render(
    <StrictMode>
      <PreferencesProvider>
        <I18nProvider>{children}</I18nProvider>
      </PreferencesProvider>
    </StrictMode>,
  );
}

beforeEach(() => {
  localStorage.clear();
  document.documentElement.lang = "es";
  setSystemLanguages(["en-US"]);
});

afterEach(() => {
  cleanup();
  localStorage.clear();
});

describe("I18nProvider", () => {
  it("sin provider, español (pantallas sueltas y ventana experimental)", () => {
    render(<Probe />);
    expect(screen.getByTestId("probe").textContent).toBe("Nueva conversación");
  });

  it("por defecto «Sistema»: equipo en inglés → inglés y <html lang=en-US>", () => {
    mount();
    expect(screen.getByTestId("probe").textContent).toBe("New conversation");
    expect(document.documentElement.lang).toBe("en-US");
  });

  it("«Sistema» con el equipo en español → español", () => {
    setSystemLanguages(["es-MX", "en-US"]);
    mount();
    expect(screen.getByTestId("probe").textContent).toBe("Nueva conversación");
    expect(document.documentElement.lang).toBe("es-ES");
  });

  it("«Sistema» sigue un cambio de idioma del equipo en vivo", () => {
    mount();
    expect(screen.getByTestId("probe").textContent).toBe("New conversation");
    setSystemLanguages(["es-ES"]);
    act(() => {
      window.dispatchEvent(new Event("languagechange"));
    });
    expect(screen.getByTestId("probe").textContent).toBe("Nueva conversación");
  });

  it("una elección guardada manda sobre el equipo", () => {
    localStorage.setItem(STORAGE_KEY, JSON.stringify({ language: "es" }));
    mount();
    expect(screen.getByTestId("probe").textContent).toBe("Nueva conversación");
    setSystemLanguages(["fr-FR"]);
    act(() => {
      window.dispatchEvent(new Event("languagechange"));
    });
    expect(screen.getByTestId("probe").textContent).toBe("Nueva conversación");
  });

  it("un valor guardado no válido vuelve a «Sistema»", () => {
    localStorage.setItem(STORAGE_KEY, JSON.stringify({ language: "fr" }));
    mount();
    expect(screen.getByTestId("probe").textContent).toBe("New conversation");
  });
});

describe("Ajustes → Idioma", () => {
  it("cambia el idioma al momento, lo recuerda y deja lo demás de las preferencias", () => {
    localStorage.setItem(STORAGE_KEY, JSON.stringify({ userMode: "advanced", theme: "dark" }));
    mount(<SettingsPage />);
    // Equipo en inglés: la página sale en inglés.
    const group = screen.getByRole("group", { name: "Language" });
    expect(within(group).getByRole("button", { name: /System/ }).getAttribute("aria-pressed")).toBe("true");

    fireEvent.click(within(group).getByRole("button", { name: "Español" }));
    expect(screen.getByRole("group", { name: "Idioma" })).toBeTruthy();
    expect(screen.getByText("Forja tu IA en casa.")).toBeTruthy();
    expect(document.documentElement.lang).toBe("es-ES");
    const saved = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? "{}");
    expect(saved.language).toBe("es");
    expect(saved.userMode).toBe("advanced");
    expect(saved.theme).toBe("dark");

    fireEvent.click(screen.getByRole("button", { name: "English" }));
    expect(screen.getByText("Forge your AI at home.")).toBeTruthy();
    expect(JSON.parse(localStorage.getItem(STORAGE_KEY) ?? "{}").language).toBe("en");
  });

  it("los nombres de los idiomas van en su propio idioma", () => {
    mount(<SettingsPage />);
    expect(screen.getByRole("button", { name: "Español" }).getAttribute("lang")).toBe("es");
    expect(screen.getByRole("button", { name: "English" }).getAttribute("lang")).toBe("en");
  });
});

describe("menú en inglés", () => {
  it("controles del menú y de la cabecera traducidos", () => {
    localStorage.setItem(STORAGE_KEY, JSON.stringify({ language: "en" }));
    mount(
      <AppShell
        items={[
          { id: "playground", label: "Chat", icon: MessagesSquare },
          { id: "settings", label: "Settings", icon: Cog },
        ]}
        activeId="settings"
        onNavigate={() => undefined}
      >
        <p>contenido</p>
      </AppShell>,
    );
    expect(screen.getByRole("navigation", { name: "Main sections" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Collapse menu" })).toBeTruthy();
    expect(screen.getByRole("group", { name: "User mode" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Simple" })).toBeTruthy();
    expect(screen.getByRole("group", { name: "Theme" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Theme: Night" })).toBeTruthy();
  });
});
