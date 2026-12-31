import { useEffect, useState } from "react";
import { AppShell } from "./layout/AppShell";
import { PAGES, type PageId } from "./pages";
import {
  ConversationProvider,
  SupervisorInferenceBridge,
} from "./lib/inferenceStore";
import {
  ProtectedWorkspaceProvider,
  useProtectedWorkspaceMode,
} from "./lib/protectedWorkspaceStore";
import { resolveInitialPage } from "./lib/initialPage";
import { KeptStateProvider } from "./lib/keptState";
import { EngineSession } from "./lib/EngineSession";
import { useT } from "./i18n/I18nProvider";
import { DownloadsProvider, useDownloads } from "./features/downloads/DownloadsProvider";
import { DownloadIndicator } from "./features/downloads/DownloadIndicator";
import { useProjects } from "./lib/projectStore";
import { CrashPage } from "./CrashScreen";
import { ClosingNotice } from "./layout/ClosingNotice";
import { useAskedReport } from "./features/system/SupportReport";
import { UpdateNotice } from "./features/update/UpdateNotice";
import { UpdateProvider } from "./features/update/UpdateProvider";
import { usePermissionSection } from "./lib/turnElsewhere";
import { SpeedTestProvider } from "./features/performance/SpeedTestProvider";
import "./components/components.css";

/** Indicador de descarga del menú: lleva a Modelos › Descargas. */
function MenuDownloads({
  collapsed,
  navigate,
}: {
  collapsed: boolean;
  navigate: (id: PageId) => void;
}) {
  const { requestTab } = useDownloads();
  const open = () => {
    requestTab("downloads");
    navigate("model-studio");
  };
  return <DownloadIndicator collapsed={collapsed} onOpen={open} />;
}

/** Lo que el supervisor dice del motor, también para las conversaciones del
 *  proyecto abierto en Programar, que son otras: su respuesta sigue aunque se
 *  vaya a otra sección. */
function ProjectBridge() {
  const { runtime } = useProjects();
  if (runtime === null) return null;
  return (
    <ConversationProvider controller={runtime.controller}>
      <SupervisorInferenceBridge />
    </ConversationProvider>
  );
}

/** Los avisos de la esquina: se ve el primero, y al quitarlo, el siguiente. */
function Notices({ navigate }: { navigate: (id: PageId) => void }) {
  const [, askReport] = useAskedReport();
  return (
    <>
      <ClosingNotice
        onReport={() => {
          askReport(true);
          navigate("system");
        }}
      />
      <UpdateNotice />
    </>
  );
}

/** Secciones con su propia cabecera y todo el alto: el Chat y Programar. */
const CHAT_PAGES: readonly PageId[] = ["playground", "coding"];

function App() {
  // T0.I6/T0.I6-A/T0.I6-C — El modo de trabajo lo DECLARA el backend en su
  // estado (la variable de entorno de arranque es del proceso Rust; el
  // frontend no la lee). Desde T0.I6-C la ruta protegida es el
  // comportamiento PREDDETERMINADO: un arranque normal la declara activa sin
  // variables de entorno. Una sola consulta por carga de app (single-flight
  // de módulo, StrictMode-safe): mientras no resuelve, se exhibe un estado de
  // comprobación real (no se monta ninguna arquitectura a ciegas).
  // Fail-closed (T0.I6-A): un fallo de la detección NO selecciona
  // silenciosamente la arquitectura antigua: se exhibe el error declarado con
  // su explicación y se bloquean las operaciones incompatibles hasta un
  // reinicio explícito de la aplicación.
  const { mode, error } = useProtectedWorkspaceMode();
  const t = useT();
  /** Una aplicación espera permiso en esa sección (T9, fase 2c). */
  const waiting = usePermissionSection();
  // T2 (ajuste 1) — Pantalla inicial: «Empezar» sin perfiles ni nada en
  // marcha; si no, Engine Studio. Una sola lectura al montar; un fallo
  // lleva a Engine Studio (nunca bloquea). Una navegación del usuario
  // anterior a la respuesta manda.
  const [activeId, setActiveId] = useState<PageId | null>(null);
  useEffect(() => {
    let active = true;
    void resolveInitialPage().then((initial) => {
      if (active) setActiveId((current) => current ?? initial);
    });
    return () => {
      active = false;
    };
  }, []);
  const activePage =
    PAGES.find((page) => page.id === activeId) ?? PAGES[0];
  const Page = activePage.component;

  if (mode === "detecting" || activeId === null) {
    return (
      <div className="law-boot">
        {mode === "detecting" ? t.shell.checkingMode : t.shell.opening}
      </div>
    );
  }

  if (mode === "error") {
    // T0.I6-A — Inicialización fallida (fail-closed): ni la arquitectura
    // antigua ni la protegida se montan a ciegas. Se declara el rechazo real
    // (código + mensaje si los trae) y se ofrece volver a abrir ForJalAI.
    const reason = [error?.code ?? null, error?.message ?? null].filter((part) => part !== null);
    return <CrashPage message={[t.shell.bootError, ...reason].join(" ")} />;
  }

  // El provider de conversaciones y el puente con el supervisor viven AQUÍ
  // (no dentro de la página) para que las conversaciones y el turno en
  // vuelo sobrevivan a la navegación. Ambos providers del supervisor ya
  // envuelven a `App` en `main.tsx`. Montar esto no lanza inferencias ni
  // consulta el motor: el singleton del controlador solo escucha el canal.
  // T5 (fase 4) — Las descargas y «Instalar y empezar» también: una página
  // nunca es dueña de una descarga. Tampoco de una prueba de velocidad (T7).
  // Y lo que quedó a medias en una página, en `KeptStateProvider` (T6, 5b).
  const shell = (
    <KeptStateProvider>
    <EngineSession />
    <DownloadsProvider chatOpen={CHAT_PAGES.includes(activePage.id)}>
      <SpeedTestProvider>
      <UpdateProvider>
        <AppShell
          items={PAGES.map(({ id, icon, foot }) => ({
            id,
            label: t.nav[id],
            icon,
            foot,
            // Donde ya se está, lo dice la tarjeta.
            ...(waiting === id && activePage.id !== id
              ? { alert: t.apps.waitingIn(t.nav[id]) }
              : {}),
          }))}
          activeId={activePage.id}
          fill={CHAT_PAGES.includes(activePage.id)}
          focus={CHAT_PAGES.includes(activePage.id)}
          onNavigate={(id) => {
            // AppShell entrega ids conocidos de la lista PAGES.
            setActiveId(id as PageId);
          }}
          notices={<Notices navigate={setActiveId} />}
          indicatorAfter="model-studio"
          indicator={(collapsed) => <MenuDownloads collapsed={collapsed} navigate={setActiveId} />}
        >
          <Page navigate={setActiveId} />
        </AppShell>
      </UpdateProvider>
      </SpeedTestProvider>
    </DownloadsProvider>
    </KeptStateProvider>
  );

  if (mode === "protected") {
    // T0.I6/T0.I6-C — Ruta protegida oficial (comportamiento predeterminado):
    // el mismo AI Workspace (misma vista y mismas páginas) cableado al runtime
    // protegido (gateway de turnos + SQLite de producción + destino resuelto
    // desde el backend). El puente del supervisor alimenta el perfil del turno
    // (el destino lo verifica el backend al admitir) y cierra como
    // `disconnected` los turnos en vuelo si el motor se detiene.
    return (
      <ProtectedWorkspaceProvider>
        <SupervisorInferenceBridge />
        <ProjectBridge />
        {shell}
      </ProtectedWorkspaceProvider>
    );
  }

  return (
    <ConversationProvider>
      <SupervisorInferenceBridge />
      {shell}
    </ConversationProvider>
  );
}

export default App;
