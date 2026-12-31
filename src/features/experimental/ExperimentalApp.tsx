/**
 * Árbol de la aplicación de la ventana experimental (T0.I4).
 *
 * **Infraestructura experimental, NO producción.** La ventana experimental
 * (etiqueta `experimental`, creada por Rust bajo la feature `experimental-ipc`)
 * monta este árbol en vez del panel experimental suelto: el AI Workspace real
 * (`Workspace`) conectado a la ruta experimental protegida
 * (`ExperimentalWorkspaceProvider` → runtime → gateway → SQLite temporal +
 * motor de pruebas local), más el panel experimental como herramienta de
 * diagnóstico reachable desde la navegación.
 *
 * Decisiones de composición (declaradas):
 * - **Navegación reducida**: solo «AI Workspace» y «Panel experimental». Las
 *   demás pantallas dependen de comandos de producción
 *   (`engine_check`, `profiles_*`, `supervisor_*`, `managed_service_status`,
 *   `storage_*`, `basalt_chat_*`) que en esta compilación NO están registrados:
 *   mostrarlas sería prometer backends que no existen. Se declara en la
 *   documentación; la compilación normal no se toca.
 * - **Providers de producción montados pero SIN consultas automáticas**
 *   (`autoQuery={false}`, T0.I4): `Workspace` llama sus hooks
 *   incondicionalmente, así que los providers deben existir; pero en modo
 *   experimental deriva la vista del estado declarado de la ruta
 *   (`deriveExperimentalEngineView`) e ignora sus valores. Sus consultas
 *   automáticas al arrancar (`engine_check`, `supervisor_status`,
 *   `managed_service_status`) consultarían comandos que en esta compilación
 *   ni siquiera están registrados: solo producirían rechazos ruidosos sin
 *   información. Con `autoQuery={false}` no se consulta nada; los valores
 *   quedan en su estado inicial veraz («sin lectura») y la vista
 *   experimental no los consume.
 * - **`SupervisorInferenceBridge` NO se monta**: el controlador experimental
 *   no se alimenta del supervisor (su perfil lo declara la ruta); el puente
 *   de producción sería un consumidor de un backend inexistente.
 * - El runtime experimental es un singleton de módulo (una sola instancia por
 *   carga de app; StrictMode-safe: `start()` es idempotente).
 */

import { useState } from "react";
import { MessageSquare, Stethoscope } from "lucide-react";
import { AppShell, type NavItem } from "../../layout/AppShell";
import { EngineStatusProvider } from "../../lib/engineStatus";
import { ManagedEngineStatusProvider } from "../../lib/managedEngineStatus";
import { PreferencesProvider } from "../../lib/preferences";
import { SupervisorStatusProvider } from "../../lib/supervisorStatus";
import { ExperimentalWorkspaceProvider } from "../../lib/experimentalWorkspaceStore";
import { Workspace } from "../workspace/Workspace";
import { ExperimentalPanel } from "./ExperimentalPanel";

/** Navegación de la ventana experimental: AI Workspace (interfaz principal) y
 *  el panel experimental (herramienta de diagnóstico de la ruta). */
const EXPERIMENTAL_NAV: NavItem[] = [
  { id: "playground", label: "AI Workspace", icon: MessageSquare },
  { id: "experimental-panel", label: "Panel experimental", icon: Stethoscope },
];

type ExperimentalPageId = "playground" | "experimental-panel";

export function ExperimentalApp() {
  // La página inicial es el AI Workspace: es la interfaz principal de pruebas
  // de esta compilación (el panel queda como diagnóstico accesible).
  const [activeId, setActiveId] = useState<ExperimentalPageId>("playground");

  return (
    <PreferencesProvider>
      {/* Providers de producción SIN consultas automáticas: en esta
          compilación sus comandos no están registrados (T0.I4). */}
      <EngineStatusProvider autoQuery={false}>
        <SupervisorStatusProvider autoQuery={false}>
          <ManagedEngineStatusProvider autoQuery={false}>
            <ExperimentalWorkspaceProvider>
              <AppShell
                items={EXPERIMENTAL_NAV}
                activeId={activeId}
                fill={activeId === "playground"}
                focus={activeId === "playground"}
                onNavigate={(id) => setActiveId(id as ExperimentalPageId)}
              >
                {activeId === "experimental-panel" ? (
                  <ExperimentalPanel />
                ) : (
                  // `Workspace` solo navega a Engine Studio (botón oculto en
                  // modo experimental): el `navigate` tolera cualquier id.
                  <Workspace navigate={() => undefined} />
                )}
              </AppShell>
            </ExperimentalWorkspaceProvider>
          </ManagedEngineStatusProvider>
        </SupervisorStatusProvider>
      </EngineStatusProvider>
    </PreferencesProvider>
  );
}
