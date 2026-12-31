import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { CrashScreen } from "./CrashScreen";
import { ExperimentalApp } from "./features/experimental/ExperimentalApp";
import { isExperimentalWindow } from "./lib/experimentalIpc";
import { PreferencesProvider, applyStoredMotion, applyStoredTheme } from "./lib/preferences";
import { I18nProvider } from "./i18n/I18nProvider";
import { EngineStatusProvider } from "./lib/engineStatus";
import { SupervisorStatusProvider } from "./lib/supervisorStatus";
import { ManagedEngineStatusProvider } from "./lib/managedEngineStatus";
import { installFileDropGuard } from "./features/workspace/attachments";
import { installReloadGuard } from "./lib/reloadGuard";
import "./styles/tokens.css";
import "./styles/global.css";
import "./styles/motion.css";

// T3 · fase 4: soltar un archivo fuera del chat no debe hacer que la ventana
// navegue hasta él; el chat sí lo acepta (lo gestiona antes y el guardia no
// actúa). Una sola vez, para toda la vida de la ventana.
installFileDropGuard(window);
// T16: ni F5 ni «Actualizar»: recargar deja el chat inservible.
installReloadGuard(window);

// T3b: el tema guardado (o el del sistema) se aplica antes del primer
// `render`, para no pintar un fotograma con el tema por defecto.
applyStoredTheme();
// T3b · fase 5: lo mismo con «Animaciones: reducidas».
applyStoredMotion();

const root = ReactDOM.createRoot(
  document.getElementById("root") as HTMLElement,
);

// T0.I3.3/T0.I4: la ventana experimental (etiqueta `experimental`, creada por
// Rust bajo la feature `experimental-ipc`) monta el árbol experimental
// (T0.I4): el AI Workspace real conectado a la ruta experimental protegida
// (SQLite temporal + motor de pruebas local), con el panel experimental como
// herramienta de diagnóstico en la navegación. La detección lee la etiqueta de
// la ventana desde `__TAURI_INTERNALS__` (sin comando de plugin ni capability);
// en la ventana de producción (y en el navegador puro) se renderiza la app
// habitual INTACTA: la ruta experimental no cambia el comportamiento de
// producción.
if (isExperimentalWindow()) {
  root.render(
    <React.StrictMode>
      <ExperimentalApp />
    </React.StrictMode>,
  );
} else {
  root.render(
    <React.StrictMode>
      <PreferencesProvider>
        {/* T3b · fase 4a: idioma de la interfaz (la ventana experimental
            no lo monta y sigue en español: D8). */}
        <I18nProvider>
          <CrashScreen>
            <EngineStatusProvider>
              <SupervisorStatusProvider>
                <ManagedEngineStatusProvider>
                  <App />
                </ManagedEngineStatusProvider>
              </SupervisorStatusProvider>
            </EngineStatusProvider>
          </CrashScreen>
        </I18nProvider>
      </PreferencesProvider>
    </React.StrictMode>,
  );
}
