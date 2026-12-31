/**
 * T6 — Ninguna función se pierde al reorganizar: la tabla «antes → después»,
 * en código. Cada fila dice dónde está ahora la
 * función, en qué modo, y cómo se llega; la prueba monta la `App` REAL, hace
 * ese recorrido desde el menú y comprueba que el control está ahí.
 *
 * Crece con cada fase: ahora, el menú, Empezar (§2.2), Modelos (§2.3),
 * Motores (§2.4), Sistema (§2.5), Chat (§2.6) y Rendimiento (§3.5).
 */
import { StrictMode } from "react";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock, route } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  /** Con las conversaciones guardadas (la app de verdad) o solo en memoria. */
  route: { saved: false },
}));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
  Channel: class { constructor(readonly onmessage?: (message: unknown) => void) {} },
}));
vi.mock("../../lib/protectedWorkspaceStore", async (original) => {
  const store = await original<typeof import("../../lib/protectedWorkspaceStore")>();
  return {
    ...store,
    useProtectedWorkspaceMode: () => {
      const real = store.useProtectedWorkspaceMode();
      return route.saved ? real : { mode: "legacy", error: null };
    },
  };
});

import App from "../../App";
import { FakeBackend, SLOW, setPreferences } from "../../features/downloads/__tests__/fakeBackend";
import { I18nProvider } from "../../i18n/I18nProvider";
import catalogGolden from "../../lib/__tests__/fixtures/engine_catalog_get.golden.json";
import compatibilityGolden from "../../lib/__tests__/fixtures/engine_compatibility.golden.json";
import enginesListGolden from "../../lib/__tests__/fixtures/engines_list.golden.json";
import profilesListGolden from "../../lib/__tests__/fixtures/profiles_list.golden.json";
import systemFactsGolden from "../../lib/__tests__/fixtures/system_facts_get.golden.json";
import pendingGolden from "../../lib/__tests__/fixtures/model_downloads_pending.golden.json";
import profileCheckGolden from "../../lib/__tests__/fixtures/strata_profile_check.golden.json";
import liveGolden from "../../lib/__tests__/fixtures/system_live_get.golden.json";
import reportGolden from "../../lib/__tests__/fixtures/support_report_get.golden.json";
import performanceGolden from "../../lib/__tests__/fixtures/performance_report.golden.json";
import speedTestGolden from "../../lib/__tests__/fixtures/speed_test.golden.json";
import llamaCheckGolden from "../../lib/__tests__/fixtures/llama_profile_check.golden.json";
import { supervisorStatus } from "../../lib/__tests__/inferenceTestKit";
import { managedStatusFor, strataServiceFor } from "../../features/engine-studio/__tests__/engineHomeKit";
import { skill } from "../../features/skills/__tests__/fakeSkills";
import { NO_DIAGNOSIS, NO_LOGS } from "../../features/system/__tests__/systemKit";
import { ChatApp, openConversation } from "../../features/workspace/__tests__/chatAppKit";
import { EngineStatusProvider } from "../../lib/engineStatus";
import { LAST_LAUNCH_STORAGE_KEY } from "../../lib/lastLaunch";
import { ManagedEngineStatusProvider } from "../../lib/managedEngineStatus";
import type { PendingDownloadsDto } from "../../lib/modelDownloads";
import { PreferencesProvider } from "../../lib/preferences";
import { SPEED_TEST_RUN_ID } from "../../lib/speedTest";
import { SupervisorStatusProvider } from "../../lib/supervisorStatus";

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

let backend: FakeBackend;

beforeEach(() => {
  localStorage.clear();
  backend = new FakeBackend();
  invokeMock.mockReset();
  invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    switch (command) {
      case "engines_list":
        return enginesListGolden;
      case "engine_catalog_get":
        return { ...catalogGolden[1], engineId: args?.engineId };
      case "engine_compatibility": {
        // Basalt no compatible solo por la tarjeta; Strata, con versión nueva.
        const basalt = args?.engineId === "basalt";
        return { ...compatibilityGolden[basalt ? 2 : 0], engineId: args?.engineId };
      }
      case "system_facts_get":
        return systemFactsGolden[0];
      case "profiles_list":
        return profilesListGolden.basalt;
      case "strata_profiles_list":
        return profilesListGolden.strata;
      case "paths_check":
        return [];
      case "strata_profile_check":
        return profileCheckGolden[0];
      // Sistema (T6, fase 3).
      case "system_live_get":
        return liveGolden[0];
      case "system_live_stop":
        return null;
      case "support_report_get":
        return reportGolden;
      // Habilidades (T9, fase 1).
      case "skills_list":
        return [skill("acta-reunion")];
      // Rendimiento (T6, fase 4).
      case "performance_report":
        return performanceGolden[0];
      // Prueba de velocidad (T7, fase 3).
      case "llama_profile_check":
        return llamaCheckGolden.ok;
      case "managed_run_logs":
        return NO_LOGS;
      case "managed_run_diagnostics":
        return NO_DIAGNOSIS;
      case "managed_service_status": {
        // Con un motor en marcha, el servicio responde verificado.
        const managed = managedStatusFor(backend.supervisor, "basalt");
        return backend.supervisor.active
          ? { ...managed, port: 8081, url: "http://127.0.0.1:8081", httpStatus: 200, identity: "verified", serviceVerified: true }
          : managed;
      }
      case "strata_service_status":
        return strataServiceFor(backend.supervisor, "basalt");
      case "profiles_validate":
        return { ok: true, issues: [] };
      case "engine_check":
        return {
          engine: "basalt",
          url: `http://127.0.0.1:${String(args?.port)}`,
          reachable: true,
          httpStatus: 200,
          identity: "notChecked",
          models: [],
          checkedAtMs: 1_700_000_000_000,
          errorCode: null,
          error: null,
        };
      default:
        return backend.handle(command, args);
    }
  });
});
afterEach(() => {
  cleanup();
  backend.dropReplies();
});

type Mode = "simple" | "advanced";
const button = (name: string | RegExp) => () => screen.findByRole("button", { name }, SLOW);
/** Un botón que se puede pulsar. */
const enabled = (name: string) => async () => {
  const found = await screen.findByRole<HTMLButtonElement>("button", { name }, SLOW);
  if (found.disabled) throw new Error(`«${name}» está desactivado`);
  return found;
};
const text = (value: string | RegExp) => () => screen.findByText(value, undefined, SLOW);
/** Un texto que puede salir en más de una tarjeta (basta con uno). */
const some = (value: string) => async () => (await screen.findAllByText(value, undefined, SLOW))[0]!;
const card = (title: string) => () =>
  screen.findByText(title, { selector: ".law-card__title" }, SLOW);

/** Pasos dentro de la página. */
const press = (name: string | RegExp) => async () => {
  fireEvent.click(await screen.findByRole("button", { name }, SLOW));
};
const tab = (name: string) => async () => {
  fireEvent.click(await screen.findByRole("tab", { name }, SLOW));
};
const choose = (label: string, value: string) => async () => {
  fireEvent.change(await screen.findByRole("combobox", { name: label }, SLOW), { target: { value } });
};
/** Del menú a la recomendación de «Empezar». */
const begin = async () => {
  // «Empezar» también es el nombre de la página en el menú.
  const page = within(await screen.findByRole("main", undefined, SLOW));
  fireEvent.click(await page.findByRole("button", { name: "Empezar" }, SLOW));
};
const toRecommendation = [begin, press("Ver mi recomendación")];
/** Despliega la primera fila del Catálogo. */
const firstRow = async () => {
  const summary = (await screen.findAllByText("Criterios, medidas y fuentes", undefined, SLOW))[0]!;
  fireEvent.click(summary);
};
const withPending = () => {
  backend.pendingDownloads = structuredClone(pendingGolden[0]!) as unknown as PendingDownloadsDto;
};
const section = (title: string) => async () => {
  const region = await screen.findByRole("region", { name: title }, SLOW);
  fireEvent.click(within(region).getAllByRole("button")[0]!);
};
/** En Motores: elige el motor y abre una de sus pestañas. */
const engine = (id: "basalt" | "strata" | "llama-cpp", tabName: string) => async () => {
  await choose("Motor", id)();
  await tab(tabName)();
};
const strataVersions = engine("strata", "Versiones");
/** El perfil de Basalt de la lista, en marcha. */
const withBasaltRunning = () => {
  backend.supervisor = supervisorStatus({
    state: "ready",
    active: true,
    generation: 3,
    profileId: profilesListGolden.basalt[0]!.profile.id,
  });
};
/** Un puerto configurado en el que responde un motor que no abrió la app. */
const withExternalEngine = () => {
  const stored = JSON.parse(localStorage.getItem("law.preferences.v1") ?? "{}") as Record<string, unknown>;
  localStorage.setItem("law.preferences.v1", JSON.stringify({ ...stored, enginePort: 8090 }));
};
/** Hay un último perfil: el asistente espera a que se pida. */
const withLastProfile = () =>
  localStorage.setItem(
    LAST_LAUNCH_STORAGE_KEY,
    JSON.stringify({ engine: "strata", profileId: profilesListGolden.strata[0]!.profile.id }),
  );

/** Un perfil de llama.cpp con el reparto puesto a mano, y pruebas hechas. */
const withSpeedTests = () => {
  backend.llamaProfiles = [
    {
      schemaVersion: 1,
      createdAtMs: 1,
      updatedAtMs: 1,
      origin: "external",
      profile: {
        id: "llama_mio",
        name: "gpt-oss con una capa",
        exePath: "C:\\l\\llama-server.exe",
        modelPath: `D:\\m\\${speedTestGolden.results[0]!.model.file}`,
        port: 8080,
        tuning: speedTestGolden.results[0]!.a.tuning,
      },
    },
  ];
  backend.speedTests = speedTestGolden.results;
};

interface Row {
  /** Función de antes, como en la tabla del plan. */
  was: string;
  page: string;
  mode: Mode;
  before?: () => void;
  steps?: ReadonlyArray<() => Promise<void>>;
  /** Lo que tiene que estar (todo). */
  has: ReadonlyArray<() => Promise<HTMLElement>>;
}

const ROWS: readonly Row[] = [
  // §2.2 Empezar
  { was: "Tu equipo y cuestionario", page: "Empezar", mode: "simple", steps: [begin], has: [text("¿Para qué lo vas a usar?"), button("No sé, recomiéndame uno para todo")] },
  { was: "Recomendación con su porqué e «Instalar y empezar»", page: "Empezar", mode: "simple", steps: toRecommendation, has: [text("Lo mejor para ti"), button("Empezar a conversar")] },
  { was: "Cambiar respuestas", page: "Empezar", mode: "simple", steps: [...toRecommendation, press("Cambiar")], has: [text("¿Para qué lo vas a usar?")] },
  { was: "Ver otras opciones", page: "Empezar", mode: "simple", steps: toRecommendation, has: [async () => (await screen.findAllByRole("button", { name: "Empezar con esta" }, SLOW))[1]!] },
  { was: "Todas las opciones (Avanzado): la lista", page: "Empezar", mode: "advanced", steps: [...toRecommendation, press("Ver todas las opciones")], has: [text("Ordenado para:"), text("Mejor para ti"), text("36 de 51 modelos")] },
  { was: "Todas las opciones: puesto, motor, velocidades, criterios y ficha", page: "Modelos", mode: "advanced", steps: [tab("Catálogo"), firstRow], has: ["Puesto", "Resultado", "Velocidad", "Puntos por usos", "Ficha del modelo", "Encaje en memoria"].map((label) => async () => (await screen.findAllByText(label, undefined, SLOW))[0]!) },
  { was: "Reglas del recomendador y modelos que la app no ofrece", page: "Modelos", mode: "advanced", steps: [tab("Catálogo")], has: [text("Reglas del recomendador"), text("Modelos que la app no ofrece")] },
  // §2.3 Modelos
  { was: "Mis modelos y sus carpetas", page: "Modelos", mode: "simple", steps: [tab("Mis modelos")], has: [button("Añadir carpeta…")] },
  { was: "Catálogo de modelos", page: "Modelos", mode: "simple", steps: [tab("Catálogo")], has: [async () => (await screen.findAllByRole("button", { name: "Instalar y empezar" }, SLOW))[0]!] },
  { was: "Descargas en curso", page: "Modelos", mode: "simple", steps: [tab("Descargas")], has: [text("No hay descargas en curso")] },
  { was: "(nuevo) Ordenar el catálogo para otro uso", page: "Modelos", mode: "simple", steps: [tab("Catálogo"), press("Cambiar")], has: [button("Ordenar el catálogo")] },
  { was: "(nuevo) Descargas a medias y espacio libre", page: "Modelos", mode: "simple", before: withPending, steps: [tab("Descargas")], has: [text("A medias"), button("Continuar"), async () => (await screen.findAllByRole("button", { name: "Descartar…" }, SLOW))[0]!, text("Espacio libre")] },
  // §2.4 Motores
  { was: "Tu motor: volver a arrancar", page: "Chat", mode: "simple", before: withLastProfile, has: [text("Tu motor · parado"), button(/^Cargar /)] },
  { was: "Elegir modelo según lo que vas a hacer", page: "Motores", mode: "simple", has: [button(/^Elegir modelo/)] },
  { was: "Actualizar un motor", page: "Motores", mode: "simple", steps: [choose("Motor", "strata")], has: [button("Actualizar a 0.7.1")] },
  { was: "Catálogo de versiones: lista, consulta e instalación", page: "Motores", mode: "simple", steps: [strataVersions], has: [text("Versiones de Strata"), button("Actualizar")] },
  { was: "Detalle de compatibilidad y evidencias", page: "Motores", mode: "advanced", steps: [strataVersions], has: [text("Requisitos del manifiesto")] },
  { was: "Instalaciones locales: preparar", page: "Motores", mode: "simple", steps: [strataVersions], has: [button("Preparar")] },
  { was: "Instalaciones locales: desinstalar, en dos pasos", page: "Motores", mode: "simple", steps: [strataVersions, press("Desinstalar")], has: [button("Confirmar desinstalación")] },
  { was: "Instalaciones locales: comprobar dependencias", page: "Motores", mode: "advanced", steps: [strataVersions], has: [button("Comprobar dependencias")] },
  { was: "Usar una instalación o un modelo ajenos", page: "Motores", mode: "advanced", steps: [engine("strata", "Perfiles"), press("Añadir motor o modelo externo…")], has: [card("Crear o editar un perfil")] },
  { was: "(nuevo) Instalar un motor no compatible", page: "Motores", mode: "simple", steps: [choose("Motor", "basalt"), press("Instalar de todos modos…")], has: [button("Instalar de todos modos")] },
  { was: "Asistente «Configurar y arrancar»", page: "Motores", mode: "simple", before: withLastProfile, steps: [press(/^Configurar un modelo con/)], has: [text("Configurar y arrancar")] },
  { was: "Lista de perfiles, detalle y borrado", page: "Motores", mode: "advanced", steps: [engine("strata", "Perfiles"), press(/UD-Q4_K_XL/)], has: [card("Perfiles guardados"), async () => (await screen.findAllByRole("button", { name: /Eliminar…/ }, SLOW))[0]!] },
  { was: "Editor de perfiles", page: "Motores", mode: "advanced", steps: [engine("strata", "Perfiles"), press("Nuevo perfil")], has: [card("Crear o editar un perfil")] },
  { was: "(nuevo) Editor de perfiles para cada motor", page: "Motores", mode: "advanced", steps: [engine("strata", "Perfiles"), press("Nuevo perfil")], has: [async () => screen.findByRole("combobox", { name: "Instalación de Strata" }, SLOW)] },
  { was: "(nuevo) Editor de perfiles de Basalt", page: "Motores", mode: "advanced", steps: [engine("basalt", "Perfiles"), press("Nuevo perfil")], has: [async () => screen.findByRole("textbox", { name: "Ejecutable del motor (basalt.exe)" }, SLOW)] },
  { was: "Iniciar con un perfil concreto, y la comprobación previa", page: "Motores", mode: "advanced", steps: [engine("strata", "Perfiles"), press(/UD-Q4_K_XL/)], has: [button("Iniciar…"), text("Los perfiles de Strata se comprueban al arrancar.")] },
  { was: "«Este equipo» y volver a detectar", page: "Sistema", mode: "simple", has: [card("Este equipo"), button(/Volver a detectar/)] },
  { was: "(nuevo) Configurar y arrancar un modelo de llama.cpp, sin salir de Motores", page: "Motores", mode: "simple", before: () => void (backend.llamaInstalled = true), steps: [choose("Motor", "llama-cpp"), press("Continuar")], has: [text("Paso 2 de 3"), button("Descargar otro modelo…"), button("Atrás")] },
  { was: "(nuevo) Reparto propuesto de llama.cpp", page: "Motores", mode: "advanced", before: withSpeedTests, steps: [engine("llama-cpp", "Perfiles"), press(/gpt-oss-20b/), press("Editar…"), press("Proponer reparto")], has: [button("Comparar cuál va más rápido"), button("Usar la propuesta sin medir"), text("Lo que no se sabe")] },
  { was: "(nuevo) Reparto propuesto, desde la lista de perfiles", page: "Motores", mode: "advanced", before: withSpeedTests, steps: [engine("llama-cpp", "Perfiles"), press(/gpt-oss-20b/), press("Proponer reparto…")], has: [async () => screen.findByRole("region", { name: "Reparto entre la tarjeta y la RAM" }, SLOW), button("Proponer reparto")] },
  // §2.5 Supervisor y diagnóstico → Sistema
  { was: "(nuevo) El equipo en vivo", page: "Sistema", mode: "simple", has: [async () => screen.findByRole("region", { name: "Cómo está" }, SLOW), text("NVIDIA GeForce RTX 3060"), async () => screen.findByRole("region", { name: "Cuánto sitio queda" }, SLOW), text("Memoria del equipo"), async () => screen.findByRole("region", { name: "Qué está trabajando" }, SLOW), text("Procesador")] },
  { was: "Hacer sitio, en Sistema", page: "Sistema", mode: "simple", has: [button("Volver a mirar")] },
  { was: "Estado del motor, desde cuándo funciona, último fallo", page: "Sistema", mode: "simple", before: withBasaltRunning, steps: [tab("Diagnóstico")], has: [text(/está listo desde hace/)] },
  { was: "Detener y reiniciar, en Motores", page: "Motores", mode: "simple", before: withBasaltRunning, has: [button(/Detener/)] },
  { was: "Detener y reiniciar, en Sistema", page: "Sistema", mode: "simple", before: withBasaltRunning, steps: [tab("Diagnóstico")], has: [button(/Detener/), button(/Reiniciar/)] },
  { was: "Generación, PID, código de salida, contadores, puerto", page: "Sistema", mode: "advanced", before: withBasaltRunning, steps: [tab("Diagnóstico"), section("Detalles técnicos")], has: [card("Supervisor de procesos"), some("Generación"), some("PID gestionado"), some("Último código de salida"), some("Terminaciones inesperadas"), some("Puerto del lanzamiento")] },
  { was: "Servicio gestionado y modelos cargados", page: "Sistema", mode: "advanced", steps: [tab("Diagnóstico"), section("Detalles técnicos")], has: [card("Motor gestionado (esta app)"), card("Modelos cargados")] },
  { was: "Motor externo respondiendo en el puerto configurado", page: "Sistema", mode: "simple", before: withExternalEngine, steps: [tab("Diagnóstico")], has: [text(/Hay otro motor en marcha que no abrió ForJalAI/)] },
  { was: "Comprobaciones del diagnóstico de la ejecución", page: "Sistema", mode: "simple", steps: [tab("Diagnóstico")], has: [async () => screen.findByRole("list", { name: "Cómo está todo" }, SLOW), button("Volver a comprobar")] },
  { was: "Registros del motor", page: "Sistema", mode: "advanced", steps: [tab("Registros")], has: [card("Registros de la ejecución"), button(/Volver a leer/)] },
  { was: "(nuevo) Copiar informe para soporte", page: "Sistema", mode: "simple", steps: [tab("Diagnóstico"), press("Copiar informe para soporte…")], has: [async () => screen.findByRole("region", { name: "Informe para soporte" }, SLOW), button("Copiar el informe")] },
  // §2.6 Chat
  { was: "(nuevo) Escribir nada más entrar, sin crear una conversación", page: "Chat", mode: "simple", has: [async () => { const box = await screen.findByRole<HTMLTextAreaElement>("textbox", { name: "Mensaje" }, SLOW); if (box.disabled) throw new Error("no se puede escribir"); return box; }, enabled("Adjuntar archivos de texto o código"), enabled("Resume un texto")] },
  { was: "(nuevo) Cambiar de modelo desde el chat", page: "Chat", mode: "simple", before: withBasaltRunning, steps: [press("Motor y modelo")], has: [async () => screen.findByRole("group", { name: "Tus modelos" }, SLOW), enabled("Añadir otro modelo")] },
  { was: "(nuevo) Cargar el último modelo desde el chat", page: "Chat", mode: "simple", before: withLastProfile, has: [text("Tu motor · parado"), button(/^Cargar /), button("Elegir otro")] },
  { was: "Conversaciones: nueva y ocultar la lista", page: "Chat", mode: "simple", has: [button("Nueva conversación"), button("Ocultar conversaciones")] },
  { was: "Línea de cada respuesta en Avanzado: en Detalles", page: "Chat", mode: "advanced", has: [async () => screen.findByRole("region", { name: "Última respuesta" }, SLOW), text("Contexto usado"), button("Reiniciar")] },
  // T8, fase 2: Programar
  { was: "(nuevo) Abrir un proyecto, en una carpeta o en un .zip", page: "Programar", mode: "simple", has: [enabled("Abrir una carpeta…"), enabled("Abrir un .zip…")] },
  // T9, fase 1: Habilidades
  { was: "(nuevo) Ver, añadir y escribir habilidades", page: "Habilidades", mode: "simple", has: [button("Ver «acta-reunion»"), enabled("Añadir"), enabled("Escribir una"), button("Más acciones para «acta-reunion»")] },
  { was: "(nuevo) Añadir habilidades de una carpeta, de un .zip o de otros programas", page: "Habilidades", mode: "simple", steps: [press("Añadir")], has: [button("Desde una carpeta…"), button("Desde un .zip…"), button(/^Las de otros programas/)] },
  { was: "(nuevo) Escribir una habilidad con un ejemplo", page: "Habilidades", mode: "simple", steps: [press("Escribir una")], has: [enabled("Empezar con un ejemplo"), button("Guardar")] },
  { was: "(nuevo) Cargar el último modelo al abrir la app", page: "Ajustes", mode: "simple", has: [async () => screen.findByRole("switch", { name: "Arrancar el motor al abrir" }, SLOW)] },
  // §3.5 Rendimiento
  { was: "(nuevo) Velocidad de cada modelo en este equipo", page: "Rendimiento", mode: "simple", has: [card("Resumen"), card("Velocidad habitual por modelo"), async () => screen.findByRole("listitem", { name: "gpt-oss 20B" }, SLOW)] },
  { was: "(nuevo) Velocidad por perfil", page: "Rendimiento", mode: "advanced", has: [text("Por perfil"), text("gpt-oss con una capa")] },
  { was: "(nuevo) Cifras de cada conversación y exportarlas", page: "Rendimiento", mode: "simple", steps: [press("Exportar CSV…")], has: [async () => screen.findByRole("table", undefined, SLOW), button("Elegir dónde guardarlo…")] },
  // T7, fase 3: ya no está anunciada, se puede hacer.
  { was: "(nuevo) Prueba de velocidad y sus resultados", page: "Pruebas de velocidad", mode: "simple", before: withSpeedTests, has: [enabled("Hacer una prueba de velocidad"), async () => screen.findByRole("region", { name: "Resultados de las pruebas" }, SLOW), button(/^Usar el más rápido en/)] },
  { was: "(nuevo) Comparar con otros ajustes y ver los detalles", page: "Pruebas de velocidad", mode: "advanced", before: withSpeedTests, steps: [choose("Con qué compararla", "other")], has: [text(/^Cambia solo lo que quieras fijar/), some("Detalles de la prueba")] },
];

async function open(row: Row): Promise<void> {
  setPreferences("es", row.mode);
  row.before?.();
  render(
    <StrictMode>
      <PreferencesProvider>
        <I18nProvider>
          <EngineStatusProvider>
            <SupervisorStatusProvider>
              <ManagedEngineStatusProvider>
                <App />
              </ManagedEngineStatusProvider>
            </SupervisorStatusProvider>
          </EngineStatusProvider>
        </I18nProvider>
      </PreferencesProvider>
    </StrictMode>,
  );
  const menu = within(await screen.findByRole("navigation"));
  fireEvent.click(menu.getByRole("button", { name: row.page }));
  for (const step of row.steps ?? []) await step();
}

/** Lo que se puede hacer con una conversación guardada (T8, fase 1), en los dos
 *  modos. */
describe.each(["simple", "advanced"] as const)("una conversación abierta, en %s", (mode) => {
  afterEach(() => {
    route.saved = false;
  });

  it.each<[string, () => Promise<unknown>]>([
    ["cuánto piensa el modelo", button(/^Piensa: /)],
    ["sus instrucciones", button("Instrucciones")],
    ["cambiar una pregunta", some("Editar y reenviar")],
    ["pedir otra respuesta", some("Contestar otra vez")],
    ["que conteste otro modelo", some("Contestar con…")],
    ["guardarla en un archivo", async () => {
      fireEvent.click(await screen.findByRole("button", { name: "Más acciones para Una" }, SLOW));
      return screen.findByRole("button", { name: "Guardar la conversación Una" });
    }],
  ])("%s", async (_, find) => {
    route.saved = true;
    const app = new ChatApp(invokeMock, { create: () => ({ toJSON: () => "" }) });
    setPreferences("es", mode);
    app.seed("a", "Una", 2);
    await app.open();
    await openConversation("Una");
    expect(await find()).toBeTruthy();
    app.close();
  });
});

describe("antes → después: cada función sigue a mano", () => {
  it.each(ROWS.map((row) => [row.was, row] as const))("%s", async (_, row) => {
    await open(row);
    for (const find of row.has) expect(await find()).toBeTruthy();
  });

  it("con una prueba de velocidad en marcha, cada pantalla dice qué es y lleva a ella", async () => {
    const testing = () => {
      backend.supervisor = supervisorStatus({ state: "ready", active: true, generation: 4, profileId: SPEED_TEST_RUN_ID });
    };
    await open({ was: "", page: "Sistema", mode: "advanced", before: testing, steps: [tab("Diagnóstico"), section("Detalles técnicos")], has: [] });
    await screen.findByText("El motor está haciendo una prueba de velocidad y se parará al acabar.", undefined, SLOW);
    await screen.findByText("Prueba de velocidad", undefined, SLOW);
    const menu = within(screen.getByRole("navigation"));
    fireEvent.click(menu.getByRole("button", { name: "Motores" }));
    await screen.findByText(/Está ocupado con una prueba de velocidad/, undefined, SLOW);
    // No es un motor con el que hablar, ni el último perfil usado.
    expect(screen.queryByRole("button", { name: "Abrir chat" })).toBeNull();
    expect(localStorage.getItem(LAST_LAUNCH_STORAGE_KEY)).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Ver la prueba" }));
    await screen.findByText("Comprueba qué configuración va más rápida en este equipo.", undefined, SLOW);
  });

  it("lo único que se retira es buscar instalaciones ajenas en el disco", async () => {
    await open({ was: "", page: "Motores", mode: "advanced", steps: [strataVersions], has: [] });
    expect(screen.queryByRole("button", { name: "Buscar instalaciones" })).toBeNull();
    expect(screen.queryByText("Instalaciones locales")).toBeNull();
    // La búsqueda de la app nunca pide carpetas del usuario.
    const scans = invokeMock.mock.calls.filter(([command]) => command === "engine_installations_scan");
    await waitFor(() => expect(scans.length).toBeGreaterThan(0));
    for (const [, args] of scans) expect(args).toEqual({ userDirectories: null });
  });
});
