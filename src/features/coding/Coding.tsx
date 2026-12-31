/**
 * Programar (T8, fases 2 y 3): preguntar por un proyecto y pedir cambios. Es el
 * Chat con otra barra lateral y otras conversaciones: escribir, «Piensa»,
 * cambiar de modelo, versiones y «Detener» son las mismas piezas.
 */
import { useEffect, useMemo, useState } from "react";
import { FileArchive, FolderOpen, FolderPlus, LoaderCircle } from "lucide-react";
import { ForjalLogo } from "../../brand/ForjalLogo";
import { Button } from "../../components";
import { ModeSelector } from "../../layout/ModeSelector";
import { ThemeSelector } from "../../layout/ThemeSelector";
import { errorText } from "../../lib/contractError";
import { isTauriRuntime } from "../../lib/engine";
import { useConversationSnapshot } from "../../lib/inferenceStore";
import { getProjectStore, useProjects } from "../../lib/projectStore";
import { ProtectedWorkspaceProvider } from "../../lib/protectedWorkspaceStore";
import { useI18n } from "../../i18n/I18nProvider";
import type { PageId } from "../../pages";
import { Workspace, type WorkspaceProject } from "../workspace/Workspace";
import { NewProject } from "./NewProject";
import { ProjectSidebar, RecentProjects } from "./ProjectSidebar";
import "../workspace/workspace.css";
import "./coding.css";

function ChooseProject() {
  const i18n = useI18n();
  const t = i18n.t.coding;
  const { known, opening, error, unlisted } = useProjects();
  const store = getProjectStore();
  const desktop = isTauriRuntime();
  const [naming, setNaming] = useState(false);
  return (
    <div className="law-workspace law-chat law-chat--no-sidebar">
      <div className="law-chat__main law-chat__main--welcome">
        <header className="law-chat__header">
          <h2 className="law-chat__title">{t.title}</h2>
          <div className="law-chat__header-actions">
            <ModeSelector />
            <ThemeSelector compact />
          </div>
        </header>
        <div className="law-coding__choose">
          <ForjalLogo size={56} />
          <h2 className="law-welcome__title law-spark-line">{t.chooseTitle}</h2>
          <p className="law-coding__lead">{desktop ? t.chooseText : t.desktopOnly}</p>
          <div className="law-coding__open">
            <Button
              variant="primary"
              disabled={!desktop || opening}
              onClick={() => void store.choose(false, i18n)}
            >
              <FolderOpen size={16} aria-hidden="true" />
              {t.openFolder}
            </Button>
            <Button disabled={!desktop || opening} onClick={() => void store.choose(true, i18n)}>
              <FileArchive size={16} aria-hidden="true" />
              {t.openZip}
            </Button>
            <Button
              disabled={!desktop || opening}
              aria-expanded={naming}
              onClick={() => setNaming(!naming)}
            >
              <FolderPlus size={16} aria-hidden="true" />
              {t.create.open}
            </Button>
          </div>
          {naming && <NewProject disabled={!desktop || opening} />}
          {opening && (
            <p className="law-coding__status" role="status">
              <LoaderCircle size={16} className="law-steps__spin" aria-hidden="true" />
              {t.opening}
            </p>
          )}
          {error !== null && (
            <p className="law-workspace__error" role="alert">
              {errorText(error, i18n)}
            </p>
          )}
          {known !== null && (known.length > 0 || unlisted !== null) && (
            <section className="law-coding__recent" aria-label={t.recent}>
              <h3 className="law-projects__title">{t.recent}</h3>
              <RecentProjects
                projects={known}
                disabled={opening}
                onOpen={(id) => void store.open(id)}
              />
            </section>
          )}
        </div>
      </div>
    </div>
  );
}

/** Vuelve a comparar los cambios con el disco cuando puede haber algo nuevo: al
 *  abrir una conversación, al acabar una respuesta y al volver a la ventana (se
 *  habrá tocado un archivo en otro programa). En reposo, nada. */
function useCheckedChanges() {
  const store = getProjectStore();
  const { conversations, activeConversationId, activeRequestId } = useConversationSnapshot();
  const messages = conversations.find(({ id }) => id === activeConversationId)?.messages ?? [];
  const some = messages.some(
    (message) => message.role === "assistant" && (message.changes ?? []).length > 0,
  );
  const settled = some && activeRequestId === null;
  useEffect(() => {
    if (!settled) return;
    const check = () => void store.checkChanges();
    check();
    window.addEventListener("focus", check);
    return () => window.removeEventListener("focus", check);
  }, [store, settled, activeConversationId]);
}

function OpenProject({
  project,
  navigate,
}: {
  project: WorkspaceProject;
  navigate: (id: PageId) => void;
}) {
  useCheckedChanges();
  return <Workspace navigate={navigate} project={project} />;
}

export function Coding({ navigate }: { navigate: (id: PageId) => void }) {
  const { current, runtime, folders } = useProjects();
  const store = getProjectStore();
  const empty = folders[""]?.items?.length === 0;
  useEffect(() => {
    void store.load();
  }, [store]);
  const project = useMemo<WorkspaceProject | null>(
    () =>
      current === null
        ? null
        : {
            id: current.id,
            empty,
            problem: current.problem,
            retry: () => void store.open(current.id),
            sidebar: (parts) => <ProjectSidebar {...parts} />,
          },
    [current, empty, store],
  );
  if (project === null || runtime === null) return <ChooseProject />;
  return (
    <ProtectedWorkspaceProvider key={project.id} runtime={runtime}>
      <OpenProject navigate={navigate} project={project} />
    </ProtectedWorkspaceProvider>
  );
}
