/**
 * Pruebas de la tarjeta «Este equipo» (T1.4B).
 *
 * Alcance: el sondeo bajo demanda se lanza contra el backend guionizado
 * (`system_facts_get` con SU booleano, nunca rutas), el MODO SENCILLO es
 * UNA frase resumen sin jerga (y nada más, salvo el botón y la fecha), el
 * modo avanzado conserva el detalle técnico, los avisos del sondeo solo se
 * muestran en avanzado y lo que no se puede afirmar se declara. Ninguna
 * prueba sondea hardware real: el IPC de Tauri se sustituye por un doble.
 */

import { StrictMode } from "react";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

// El puente IPC de Tauri se sustituye por un doble.
const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import { PreferencesProvider } from "../../../lib/preferences";
import { ThisMachineCard } from "../ThisMachineCard";
import type {
  CachedSystemFactsDto,
  SystemFactsDto,
} from "../../../lib/systemFacts";
import { ui } from "../../../i18n/__tests__/englishKit";

beforeAll(() => {
  // Detección de runtime de escritorio: sin esto la tarjeta se comporta
  // como «navegador» (sin backend que consultar).
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

/* ─────────────────── Backend IPC falso guionizado ─────────────────── */

/** Aviso del sondeo tal cual lo genera el backend (sin identificadores de
 *  tarea: los textos visibles no los llevan). */
const NOTA_TARJETAS_TEXTO =
  "Windows no ha dado la lista de tarjetas gráficas (0xC0000001)";
/** T3b 4b-3 (D6 A): el aviso viaja como texto con código (el real de Rust). */
const NOTA_TARJETAS = ui("probe.note.windowsCards", { status: "0xC0000001" });

/** Hechos de la máquina de referencia del proyecto (2× RTX 5060 Ti). */
function factsReferencia(): SystemFactsDto {
  return {
    os: "windows",
    osVersion: "10.0.26100",
    arch: "x64",
    cpuExtensions: ["avx2"],
    osName: "Windows",
    cpuModel: "AMD Ryzen 9 7900X 12-Core Processor",
    physicalCores: 12,
    logicalCores: 24,
    ramTotalBytes: 67_811_897_344,
    ramAvailableBytes: 21_444_153_344,
    ramSlots: null,
    diskFreeBytes: 703_344_259_072,
    gpus: [
      {
        index: 0,
        vendor: "nvidia",
        name: "NVIDIA GeForce RTX 5060 Ti",
        memoryKind: "vram",
        memoryTotalBytes: 17_103_323_136,
        memoryFreeBytes: 869_167_104,
        computeCapability: "12.0",
        architecture: null,
        driverVersion: "621.47",
        cudaDriverApi: 13,
        pciBus: "00000000:01:00.0",
        unknownReason: null,
      },
      {
        index: 1,
        vendor: "nvidia",
        name: "NVIDIA GeForce RTX 5060 Ti",
        memoryKind: "vram",
        memoryTotalBytes: 17_103_323_136,
        memoryFreeBytes: 950_829_056,
        computeCapability: "12.0",
        architecture: null,
        driverVersion: "621.47",
        cudaDriverApi: 13,
        pciBus: "00000000:03:00.0",
        unknownReason: null,
      },
    ],
    probeNotes: [NOTA_TARJETAS],
    nvidiaDetectionConclusive: true,
    // Candidatos de Python base (T1.4C): hallados con evidencia de archivo.
    pythonBase: [
      {
        exePath:
          "C:\\Users\\ficticio\\AppData\\Local\\Programs\\Python\\Python312\\python.exe",
        source: "knownDirectory",
        version: "3.12",
        versionEvidence: ui("common.data.literal", { text: "python312.dll junto al ejecutable" }),
      },
    ],
    pythonBaseExcluded: [],
    librarySearchDirectories: [
      "C:\\Program Files\\NVIDIA GPU Computing Toolkit\\CUDA\\v13.5\\bin",
    ],
  };
}

/** Hechos con fallo parcial declarado (equipo sin sondeo de GPU). */
function factsSinSondeoGpu(): SystemFactsDto {
  return {
    ...factsReferencia(),
    gpus: [],
    probeNotes: [NOTA_TARJETAS],
    nvidiaDetectionConclusive: false,
  };
}

let cachedFacts: CachedSystemFactsDto = {
  facts: factsReferencia(),
  probedAtMs: 1_700_000_000_000,
};

function installScript(): void {
  invokeMock.mockImplementation(async (command: string) => {
    if (command === "system_facts_get") return cachedFacts;
    throw new Error(`comando IPC no guionizado en la prueba: ${command}`);
  });
}

function mountCard() {
  return render(
    <StrictMode>
      <PreferencesProvider>
        <ThisMachineCard />
      </PreferencesProvider>
    </StrictMode>,
  );
}

function clickRedetect(): void {
  fireEvent.click(screen.getByRole("button", { name: /Volver a detectar/ }));
}

/** Texto visible completo de la tarjeta (para barridos de jerga). */
function cardText(): string {
  return document.body.textContent ?? "";
}

beforeEach(() => {
  invokeMock.mockReset();
  cachedFacts = { facts: factsReferencia(), probedAtMs: 1_700_000_000_000 };
  installScript();
  localStorage.clear();
});

afterEach(() => {
  cleanup();
});

describe("la RAM en un solo módulo (T12)", () => {
  const TIP = /es un solo módulo, y hay otra ranura libre/;
  const withSlots = (ramSlots: SystemFactsDto["ramSlots"]) => {
    cachedFacts = { facts: { ...factsReferencia(), ramSlots }, probedAtMs: 1 };
  };

  it("se dice cómo arreglarlo, y solo cuando se puede", async () => {
    withSlots({ modules: 1, empty: 1 });
    mountCard();
    expect(await screen.findByText(TIP)).toBeTruthy();
    cleanup();
    // Dos puestos, sin ranura libre, o sin saberlo: nada que decir.
    for (const slots of [{ modules: 2, empty: 2 }, { modules: 1, empty: 0 }, null]) {
      withSlots(slots);
      mountCard();
      await screen.findByText(/GB|GiB/);
      expect(screen.queryByText(TIP)).toBeNull();
      cleanup();
    }
  });
});

describe("ThisMachineCard", () => {
  it("al montar enseña lo de ahora (refresh=true), sin bucles", async () => {
    mountCard();
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("system_facts_get", {
        refresh: true,
      }),
    );
    // Toda llamada es un sondeo bajo demanda (nunca hay otra forma de
    // invocar): sin bucles ni sondeo periódico. El StrictMode de desarrollo
    // monta el efecto dos veces: se acota el número de llamadas, no el
    // montaje.
    expect(invokeMock.mock.calls.length).toBeLessThanOrEqual(2);
    for (const [, args] of invokeMock.mock.calls) {
      expect(args).toEqual({ refresh: true });
    }
    // La fecha de la última detección acompaña a la frase (y nada más).
    expect(screen.getByText(/Última detección:/)).toBeTruthy();
  });

  it("«Volver a detectar» sondea de nuevo (refresh=true)", async () => {
    mountCard();
    await screen.findByText(/Última detección:/);
    invokeMock.mockClear();
    clickRedetect();
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("system_facts_get", {
        refresh: true,
      }),
    );
  });

  it("el modo sencillo es UNA frase sin jerga para la máquina de referencia", async () => {
    mountCard();
    // 2× RTX 5060 Ti, 64 GB de RAM, Windows 11 (build ≥ 22000), disco en
    // GB decimales redondeados. La frase es el contenido COMPLETO del modo
    // sencillo (salvo el botón y la fecha).
    await waitFor(() =>
      expect(
        screen.getByText(
          "Tu equipo: Windows 11 · AMD Ryzen 9 7900X 12-Core Processor · " +
            "64 GB de memoria · 2 tarjetas gráficas NVIDIA GeForce RTX 5060 Ti " +
            "de 16 GB · 703 GB libres en disco.",
        ),
      ).toBeTruthy(),
    );
    // Barrido de jerga prohibida en TODO el modo sencillo (incluidos los
    // avisos del sondeo: no se muestran) e identificadores de tarea.
    for (const forbidden of [
      "VRAM",
      "GiB",
      "NVML",
      "0xC0000001",
      "compute capability",
      "driver",
      "API CUDA",
      "bus PCI",
      "catálogo:",
      "T1.",
      "limitación",
      "físicos",
    ]) {
      expect(cardText().toLowerCase()).not.toContain(forbidden.toLowerCase());
    }
    // Ni filas de detalle: el modo sencillo no lleva el `dl` avanzado.
    expect(document.querySelector("dl")).toBeNull();
  });

  it("deriva Windows 11 o Windows 10 del build (dato público de Microsoft)", async () => {
    // Build 19045 (Windows 10 22H2): «Windows 10».
    cachedFacts = {
      facts: { ...factsReferencia(), osVersion: "10.0.19045" },
      probedAtMs: 1_700_000_000_000,
    };
    mountCard();
    await waitFor(() =>
      expect(screen.getByText(/^Tu equipo: Windows 10 ·/)).toBeTruthy(),
    );
    cleanup();
    // Sin versión analizable: el nombre reportado, jamás un número derivado.
    cachedFacts = {
      facts: { ...factsReferencia(), osVersion: null },
      probedAtMs: 1_700_000_000_000,
    };
    mountCard();
    await waitFor(() =>
      expect(screen.getByText(/^Tu equipo: Windows ·/)).toBeTruthy(),
    );
  });

  it("sin GPU concluyente declara «no se ha encontrado» y sin sondeo «no hemos podido comprobar»", async () => {
    // Detección CONCLUYENTE sin GPUs: hecho definitivo, se declara.
    cachedFacts = {
      facts: { ...factsSinSondeoGpu(), nvidiaDetectionConclusive: true },
      probedAtMs: 1_700_000_000_000,
    };
    mountCard();
    await waitFor(() =>
      expect(
        screen.getByText(/no se ha encontrado tarjeta gráfica compatible/),
      ).toBeTruthy(),
    );
    cleanup();
    // Detección NO concluyente: la ausencia NO se afirma, se declara la duda.
    cachedFacts = { facts: factsSinSondeoGpu(), probedAtMs: 1_700_000_000_000 };
    mountCard();
    await waitFor(() =>
      expect(
        screen.getByText(/no hemos podido comprobar tu tarjeta gráfica/),
      ).toBeTruthy(),
    );
    // En ninguno de los dos casos se afirma que el equipo carece de GPU.
    expect(screen.queryByText(/no hay GPU/i)).toBeNull();
  });

  it("con GPUs distintas las enumera; con idénticas, agrupa con su número", async () => {
    const referencia = factsReferencia();
    cachedFacts = {
      facts: {
        ...referencia,
        gpus: [
          {
            ...referencia.gpus[0],
            name: "NVIDIA GeForce RTX 5060 Ti",
            memoryTotalBytes: 17_103_323_136,
          },
          {
            ...referencia.gpus[1],
            name: "NVIDIA GeForce RTX 4090",
            memoryTotalBytes: 25_769_803_776,
          },
        ],
      },
      probedAtMs: 1_700_000_000_000,
    };
    mountCard();
    await waitFor(() =>
      expect(
        screen.getByText(
          /1 tarjeta gráfica NVIDIA GeForce RTX 5060 Ti de 16 GB y 1 tarjeta gráfica NVIDIA GeForce RTX 4090 de 24 GB/,
        ),
      ).toBeTruthy(),
    );
  });

  it("los datos no disponibles se declaran en la frase (nunca se inventan)", async () => {
    cachedFacts = {
      facts: {
        ...factsReferencia(),
        cpuModel: null,
        ramTotalBytes: null,
        diskFreeBytes: null,
      },
      probedAtMs: 1_700_000_000_000,
    };
    mountCard();
    await waitFor(() =>
      expect(
        screen.getByText(
          "Tu equipo: Windows 11 · modelo de CPU no disponible · " +
            "memoria no disponible · 2 tarjetas gráficas NVIDIA GeForce RTX 5060 Ti " +
            "de 16 GB · espacio de disco no disponible.",
        ),
      ).toBeTruthy(),
    );
  });

  it("los avisos del sondeo se muestran SOLO en modo avanzado", async () => {
    // Modo sencillo: los avisos (con su jerga técnica) NO se muestran.
    mountCard();
    await waitFor(() =>
      expect(screen.getByText(/^Tu equipo: Windows 11/)).toBeTruthy(),
    );
    expect(screen.queryByText(/0xC0000001/)).toBeNull();
    expect(screen.queryByText(/limitaciones declaradas/)).toBeNull();
    cleanup();
    // Modo avanzado: el detalle técnico completo, con los avisos.
    localStorage.setItem(
      "law.preferences.v1",
      JSON.stringify({ userMode: "advanced" }),
    );
    mountCard();
    await waitFor(() =>
      expect(screen.getByText(/1 limitación declarada por la detección:/)).toBeTruthy(),
    );
    expect(screen.getByText(NOTA_TARJETAS_TEXTO)).toBeTruthy();
    // Formato es-ES (T1.8): coma decimal.
    expect(screen.getByText(/total: 63,2 GiB/)).toBeTruthy();
    expect(screen.getByText(/12 físicos · 24 lógicos/)).toBeTruthy();
    expect(screen.getAllByText(/VRAM: 15,9 GiB/).length).toBe(2);
    // Las dos GPUs comparten compute capability y driver: se afirman las dos.
    expect(screen.getAllByText(/compute capability 12\.0/).length).toBe(2);
    expect(screen.getAllByText(/driver 621\.47/).length).toBe(2);
    expect(screen.getByText(/bus PCI 00000000:01:00\.0/)).toBeTruthy();
  });

  it("el rechazo real del backend se declara: jamás hechos inventados", async () => {
    invokeMock.mockRejectedValue(new Error("comando no registrado"));
    mountCard();
    await waitFor(() =>
      expect(screen.getByRole("alert").textContent).toContain(
        "No se pudo sondear el equipo: comando no registrado",
      ),
    );
    // Sin sondeo válido no se muestra ningún dato del equipo.
    expect(screen.queryByText(/Última detección:/)).toBeNull();
  });

  it("en el navegador (sin runtime de Tauri) declara que no hay backend", async () => {
    const internals = (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
    delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
    try {
      mountCard();
      expect(
        screen.getByText(
          /La detección del equipo solo está disponible dentro de la aplicación de escritorio/,
        ),
      ).toBeTruthy();
      expect(invokeMock).not.toHaveBeenCalled();
    } finally {
      (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = internals;
    }
  });
});