/**
 * AI Workspace — primera GUI conversacional real (Fase 2.1E.3B.5).
 *
 * Composición pura: todo el estado viene de las capas ya existentes
 * (supervisor, servicio gestionado, `engine_check`, controlador de
 * conversaciones). Esta pieza no consulta Tauri, no sondea y no lanza nada
 * por sí sola: deriva la presentación con `deriveWorkspaceEngineView` (lógica
 * pura) y actúa sobre el controlador por su API pública.
 *
 * Reglas que garantiza esta vista:
 * - El envío solo se habilita con `canChat`: servicio gestionado verificado,
 *   modelo resuelto y perfil vivo. «Servicio disponible» ≠ «listo para
 *   chatear»: si no hay ningún modelo listo, o si hay varios y falta la
 *   elección del usuario, se declara tal cual (decisión 34).
 * - La lista de modelos es la que reporta el motor: aquí no se inventa ni se
 *   fija ningún id. Con varios elegibles hay un selector real; con uno solo
 *   se muestra directo; con ninguno, el chat se bloquea honestamente.
 * - Ningún dato se inventa: métricas y contexto ausentes se muestran como
 *   «no disponible». El razonamiento del motor se muestra separado y plegado.
 * - El contenido del motor se pinta como texto plano (ver `MessageItem`).
 * - Los borradores (texto, adjuntos y motivo del fallo) viven en memoria por
 *   conversación, por encima de las páginas (`useDrafts`); las conversaciones
 *   se persisten en la base de la ruta (desde T0.I6 la ruta protegida es el
 *   comportamiento predeterminado; en la rama anterior de compatibilidad son
 *   solo de sesión).
 *
 * Diseño (T3, fase 2): barra de conversaciones a la izquierda
 * (`ConversationSidebar`), cabecera de la conversación, columna de lectura
 * centrada con su propio desplazamiento (`useFollowBottom`: se sigue el texto
 * solo si el usuario está abajo; si no, «Ir al final») y composer fijo abajo.
 * Lo técnico (perfil, contexto, generación, rendimiento, avisos informativos
 * de la ruta) vive en «Detalles», visible en Avanzado y en la ventana
 * experimental (que es una herramienta de pruebas); en Sencillo no aparece.
 *
 * Conversación nueva (T6, fase 5): sin conversación activa se escribe igual,
 * en una pantalla en blanco. «Nueva conversación» y Ctrl+N la abren sin crear
 * nada (`startNew`); la conversación nace al enviar, ya con el título de su
 * primera pregunta, y solo entonces se envía a ESA (`submit`). La ventana
 * experimental conserva lo de antes: crea con el botón y luego escribe
 * (decisión D4 de T3: si la activa está vacía y sin borrador, no crea otra).
 *
 * Composer (T3, fase 3): el campo crece con el texto hasta el 40 % del alto
 * de la ventana; debajo, el chip con el estado, el motor y el modelo (o el
 * selector si hay varios) y «Enviar»/«Detener»; sin motor en marcha, un
 * aviso llano con accesos a «Empezar» y «Tu motor».
 *
 * Sencillo sin jerga (T3, fase 5): los textos técnicos de la máquina de
 * estados se sustituyen por los de `plainText.ts` (mismo estado, otras
 * palabras); el detalle técnico queda para Avanzado y la ventana
 * experimental.
 *
 * Rediseño (T3b, fase 3): una sola cabecera (lista, título, Sencillo/
 * Avanzado, tema y «Detalles»); «Detalles» pasa a ser un panel lateral
 * derecho (`DetailsPanel`) que se recuerda; conversación nueva con logo,
 * pregunta, modelo y 4 sugerencias que rellenan el cuadro (`ChatWelcome`);
 * Ctrl+N hace lo mismo que el botón «Nueva conversación». La versión del
 * motor (Avanzado) sale de `useKnownProfiles`, que lee perfiles e
 * instalaciones una vez al montar, sin sondeo (D4 de T3b).
 *
 * Programar (T8, fase 2) es esta misma pantalla con un `project`: sus propias
 * conversaciones, otra barra lateral y la condición de que el modelo sepa pedir
 * archivos. Lo que hace el modelo con ellos lo decide Rust.
 */

import {
  useEffect,
  useLayoutEffect,
  Fragment,
  useMemo,
  useRef,
  useState,
  type ComponentProps,
  type DragEvent,
  type KeyboardEvent,
  type ReactNode,
} from "react";
import {
  ArrowDown,
  LoaderCircle,
  Paperclip,
  Pencil,
  MessagesSquare,
  PanelLeftOpen,
  PanelRight,
  Plus,
  Power,
} from "lucide-react";
import { Badge, Button, EmptyState } from "../../components";
import { ModeSelector } from "../../layout/ModeSelector";
import { ThemeSelector } from "../../layout/ThemeSelector";
import { useEngineStatus } from "../../lib/engineStatus";
import {
  useExperimentalWorkspaceOptional,
  useExperimentalWorkspaceSnapshotOptional,
} from "../../lib/experimentalWorkspaceStore";
import {
  useProtectedWorkspaceOptional,
  useProtectedWorkspaceSnapshotOptional,
} from "../../lib/protectedWorkspaceStore";
import type {
  WorkspaceIntegrationCore,
  WorkspaceIntegrationSnapshot,
  WorkspaceRouteStatus,
} from "../../lib/workspaceIntegration";
import {
  isTerminalPhase,
  type AssistantMessageDto,
  type ConversationDto,
  type UserMessageDto,
} from "../../lib/inferenceController";
import {
  useConversationController,
  useConversationSnapshot,
} from "../../lib/inferenceStore";
import { useManagedEngineStatus } from "../../lib/managedEngineStatus";
import { useKeptState } from "../../lib/keptState";
import { usePreferences } from "../../lib/preferences";
import { errorText } from "../../lib/contractError";
import { exportConversation } from "../../lib/conversationFile";
import { useSupervisorStatus } from "../../lib/supervisorStatus";
import { expectedStart } from "../../lib/startTimes";
import type { TurnAppsDto } from "../../lib/apps";
import type { SkillPlace, TurnSkillsDto } from "../../lib/skills";
import { useThinking } from "../../lib/thinking";
import { usePermissionSection, useTurnElsewhere } from "../../lib/turnElsewhere";
import { uiText, type UiTextDto } from "../../lib/uiText";
import { formatElapsed } from "../../lib/performance";
import { isUntitled, titleFromQuestion } from "../../lib/conversationTitle";
import type { PageId } from "../../pages";
import {
  applyProtectedRouteGate,
  COMPOSER_CONTEXT_VARIANT,
  deriveComposerContextState,
  deriveExperimentalEngineView,
  deriveWorkspaceEngineView,
  WORKSPACE_STATUS_VARIANT,
} from "./engine-state";
import {
  composerHeight,
  composerMaxHeight,
  deriveEngineChip,
  deriveEngineNotice,
} from "./composer";
import { useMoreRoom } from "../coding/useMoreRoom";
import { AppChip, AppsMenu } from "../apps/AppsMenu";
import { firstAppIn, useAppPicker } from "../apps/useAppPicker";
import { useAppsScreen, useSkillsTab } from "../apps/useAppsScreen";
import { PowersMenu } from "../coding/Powers";
import { SkillChips, SkillsMenu } from "../skills/SkillsMenu";
import { useSkillsScreen } from "../skills/SkillsPage";
import { withoutSlash } from "../skills/slash";
import { loadedIn, useSkillPicker, type PickerRow } from "../skills/useSkillPicker";
import { useSlash, type SlashItem } from "../skills/useSlash";
import { ComposerBox } from "./ComposerBox";
import { ConversationSidebar } from "./ConversationSidebar";
import { Instructions } from "./Instructions";
import { LoadFailure } from "./LoadFailure";
import { EngineChipMenu } from "./EngineChipMenu";
import { ThinkingMenu } from "./ThinkingMenu";
import { ModelList } from "./ModelList";
import { choiceOf, useModelSwitch } from "./useModelSwitch";
import { useHeld } from "./useHeld";
import { SummaryNote } from "./SummaryNote";
import { TechnicalFacts } from "./TechnicalFacts";
import { useAutoStart } from "./useAutoStart";
import { useCompaction } from "./useCompaction";
import { useDiskMemory } from "./useDiskMemory";
import { useQueuedSend } from "./useQueuedSend";
import { VersionNotice } from "./VersionNotice";
import { YourEngine } from "./YourEngine";
import {
  MAX_MESSAGE_CHARS,
  attachmentsChars,
  formatMessage,
  formatSize,
  splitMessage,
} from "./attachments";
import { isFile, isImage } from "../../lib/attachments";
import { asDraftFile, draftImages, fitWhole, isReading, readyFiles } from "./files";
import { canLoadNow, isOnItsWay, needsDecision } from "./sight";
import { namedPaste } from "./picture";
import { useAttach } from "./useAttach";
import { useSight } from "./useSight";
import {
  plainBlockReason,
  plainComposerLabel,
  plainRouteGate,
  rejectionReason,
  turnBadgeLabel,
} from "./plainText";
import { MessageItem, RETRYABLE_PHASES } from "./MessageItem";
import type { MessageActions } from "./MessageActions";
import { ChatSuggestions, ChatWelcome } from "./ChatWelcome";
import { DetailsPanel } from "./DetailsPanel";
import {
  canRestartFromChat,
  MAX_CONVERSATION_MESSAGES,
  canCompact,
  contextCut,
  contextIsFull,
  contextUsage,
  conversationIsFull,
  pastResponses,
} from "./details";
import {
  EMPTY_DRAFT,
  NEW_CHAT,
  newAttachmentId,
  useDrafts,
  useSendLock,
  type Draft,
} from "./useDrafts";
import { useFollowBottom } from "./useFollowBottom";
import { useI18n } from "../../i18n/I18nProvider";
import { numberFormat } from "../../i18n/format";
import "./workspace.css";

/** Lo que cambia cuando las conversaciones son de un proyecto. */
export interface WorkspaceProject {
  readonly id: string;
  /** No hay nada en él todavía. */
  readonly empty: boolean;
  /** Por qué no se puede leer; sus conversaciones se ven igual. */
  readonly problem: UiTextDto | null;
  /** Volver a intentar abrirlo. */
  readonly retry: () => void;
  readonly sidebar: (parts: {
    conversations: ReactNode;
    busy: boolean;
    onHide: () => void;
  }) => ReactNode;
}

export interface WorkspaceProps {
  navigate: (id: PageId) => void;
  project?: WorkspaceProject;
}

/*
 * Avisos de la vigilancia de carga (2.1E.3B.6.5.1; textos en el diccionario,
 * `chat.modelWatch*`). Son declaraciones de OBSERVACIÓN, no fallos: mientras
 * el motor declare `loading` la interfaz vuelve a consultar sola, y si el
 * plazo se agota se dice tal cual (el modelo puede seguir cargando y
 * «Actualizar» reabre la comprobación). En ambos casos el chat permanece
 * bloqueado hasta que exista un modelo elegible.
 */

/** Último mensaje asistente de una conversación (el turno ocupa el final). */
function lastAssistant(
  conversation: ConversationDto | null,
): AssistantMessageDto | null {
  if (conversation === null) return null;
  for (let i = conversation.messages.length - 1; i >= 0; i -= 1) {
    const message = conversation.messages[i];
    if (message.role === "assistant") return message;
  }
  return null;
}

/** Una pregunta de una conversación. */
interface QuestionRef {
  readonly conversationId: string;
  readonly questionId: string;
}
/** «Contestar con…»: la pregunta y el modelo al que espera (T8, fase 1c). */
interface AnswerWith extends QuestionRef {
  readonly profileId: string;
  readonly model: string;
}

/** Lo que esta pregunta dice de las habilidades; nada, si no dice nada. */
const skillsOf = ({ calls, skills }: Pick<Draft, "calls" | "skills">): { skills?: TurnSkillsDto } =>
  calls.length + skills.length === 0 ? {} : { skills: { switchOn: skills, call: calls } };

/** Y de las aplicaciones. */
const appsOf = ({ app, apps }: Pick<Draft, "app" | "apps">): { apps?: TurnAppsDto } =>
  app === null && apps.length === 0 ? {} : { apps: { switchOn: apps, call: app } };

const NO_MESSAGES: ConversationDto["messages"] = [];

/** Borrador de la pregunta que se está cambiando. No choca con ninguna
 *  conversación: los ids son UUID. */
const editKey = (questionId: string): string => `editar:${questionId}`;

/** Lo que hace falta de un «pegar», venga del cuadro o de la ventana. */
type PasteLike = Pick<globalThis.ClipboardEvent, "clipboardData" | "preventDefault">;

export function Workspace({ navigate, project }: WorkspaceProps) {
  const {
    userMode,
    enginePort,
    chatListHidden,
    setChatListHidden,
    chatDetailsHidden,
    setChatDetailsHidden,
  } = usePreferences();
  const advanced = userMode === "advanced";
  // T3b · fase 4a: idioma activo (español sin provider: ventana experimental).
  const i18n = useI18n();
  const { language } = i18n;
  const t = i18n.t.chat;
  const supervisor = useSupervisorStatus();
  const managed = useManagedEngineStatus();
  const engine = useEngineStatus();
  const controller = useConversationController();
  const snapshot = useConversationSnapshot();
  // T0.I4: integración con la ruta experimental. `null` en la rama anterior
  // (no hay provider): la derivación, las operaciones y el diseño de esta
  // vista no cambian allí.
  const experimental = useExperimentalWorkspaceOptional();
  const experimentalSnapshot = useExperimentalWorkspaceSnapshotOptional();
  // T0.I6: integración con la ruta protegida oficial (misma vista cableada
  // al núcleo compartido de integración). `null` en la rama anterior.
  const protectedRoute = useProtectedWorkspaceOptional();
  const protectedSnapshot = useProtectedWorkspaceSnapshotOptional();
  // Vista unificada de la ruta (experimental o protegida): las operaciones
  // son idénticas (mismo núcleo `WorkspaceIntegrationCore`); la derivación
  // de la vista del motor discrimina por identidad de ruta.
  const route: WorkspaceIntegrationCore<WorkspaceRouteStatus> | null =
    experimental ?? protectedRoute;
  const routeSnapshot:
    | WorkspaceIntegrationSnapshot<WorkspaceRouteStatus>
    | null = experimentalSnapshot ?? protectedSnapshot;
  // Etiqueta de la base para los textos de estado (la ruta experimental
  // conserva sus textos históricos; la protegida declara la suya).
  // T3: lo técnico se muestra en Avanzado y en la ventana experimental (una
  // herramienta de pruebas: sus textos de ruta son su razón de ser).
  const technical =
    advanced || (route !== null && route.routeKind === "experimental");
  const baseLabel =
    route === null
      ? t.baseGeneric
      : route.routeKind === "experimental"
        ? t.baseTemporary
        : t.baseProduction;

  const experimentalRoute = route !== null && route.routeKind === "experimental";

  /** Lo que está a medio escribir, por conversación (sobrevive a cambiar de
   *  sección). Sin conversación activa, el de la conversación nueva. */
  const drafts = useDrafts();
  /** Lo de un proyecto no se mezcla con lo del Chat ni con lo de otro. */
  const scope = project === undefined ? "" : `${project.id}:`;
  const newKey = `${scope}${NEW_CHAT}`;
  const ownKey = snapshot.activeConversationId ?? newKey;
  /** «Editar y reenviar» (T8, fase 1c): mientras tanto, el cuadro es de esa
   *  pregunta; lo que se estaba escribiendo espera en su sitio. */
  const [editing, setEditing] = useKeptState<QuestionRef | null>(`${scope}chat.editing`, null);
  const edited =
    editing === null || editing.conversationId !== snapshot.activeConversationId
      ? null
      : (snapshot.conversations
          .find(({ id }) => id === editing.conversationId)
          ?.messages.find(({ id }) => id === editing.questionId) ?? null);
  const draftKey = edited === null ? ownKey : editKey(edited.id);
  const draft = drafts.of(draftKey);
  const sending = useSendLock();
  const [dropActive, setDropActive] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  /** «Guardar conversación…» (T8, fase 1b): el diálogo abierto, o dónde ha
   *  quedado el último archivo. */
  const [file, setFile] = useState<{ saving: boolean; path: string | null }>({
    saving: false,
    path: null,
  });
  const forgetFile = (): void =>
    setFile((current) => (current.path === null ? current : { ...current, path: null }));
  /** Elección de modelo del usuario (2.1E.3B.5.1); `null` = sin elegir. */
  const [selectedModelId, setSelectedModelIdState] = useState<string | null>(null);
  /** Edición de título en curso (renombrado persistente, T0.I5): id de la
   *  conversación que se renombra + borrador. `null` = sin edición. */
  const [renamingId, setRenamingId] = useState<string | null>(null);
  const [renameDraft, setRenameDraft] = useState("");
  /** Confirmación de borrado en curso (T0.I5): id de la conversación cuyo
   *  borrado se está confirmando. `null` = sin confirmación. */
  const [deletingId, setDeletingId] = useState<string | null>(null);
  /** Barra de conversaciones visible (T3): preferencia recordada. */
  const sidebarOpen = !chatListHidden;
  /** Panel «Detalles» abierto (solo existe en modo técnico; T3b: se recuerda). */
  const detailsOpen = !chatDetailsHidden;
  const composerRef = useRef<HTMLTextAreaElement | null>(null);
  const fileInputRef = useRef<HTMLInputElement>(null);

  /** Única vía para cambiar la elección: refleja en la vista y en el
   *  controlador (que es quien la envía al backend). */
  const setSelectedModel = (modelId: string | null): void => {
    setSelectedModelIdState(modelId);
    controller.setSelectedModel(modelId);
  };

  // El ciclo de vida del motor invalida la elección: otra generación (o una
  // parada) puede servir otra lista de modelos (decisión 34).
  useEffect(() => {
    setSelectedModelIdState(null);
    controller.setSelectedModel(null);
  }, [snapshot.supervisorGeneration, controller]);

  // T6 · fase 5d — Cambiar de modelo sin salir del chat. Lee las
  // configuraciones guardadas cuando hacen falta: en Avanzado, siempre (de ahí
  // sale la versión del motor); en Sencillo, al abrir el menú o sin modelo.
  const models = useModelSwitch({
    enabled: !experimentalRoute && !supervisor.unsupported,
    // En Programar hace falta el perfil: su contexto y cómo guarda la conversación.
    eager: advanced || project !== undefined,
    engine: managed.result?.engine ?? null,
  });
  const [menuOpen, setMenuOpen] = useState(false);

  const engineView = useMemo(() => {
    // T0.I4: en modo experimental la vista se deriva del ESTADO DECLARADO de
    // la ruta (las fuentes de producción no existen en esta compilación); el
    // diseño de la zona es el mismo.
    if (experimental !== null) {
      return deriveExperimentalEngineView(
        experimentalSnapshot?.route ?? null,
        experimentalSnapshot?.routeError ?? null,
      );
    }
    const productionView = deriveWorkspaceEngineView(
      {
      supervisorUnsupported: supervisor.unsupported,
      supervisorError: supervisor.error,
      supervisorStatus: supervisor.status,
      managed: managed.result,
      managedError: managed.error,
      enginePort,
      externalResult: engine.result,
      selectedModelId,
      },
      i18n,
    );
    // T0.I6 — ruta protegida: la vista del motor la derivan las fuentes
    // reales de producción (en el modo protegido sus comandos SÍ están
    // registrados); el estado declarado de la ruta se superpone como puerta
    // honesta (autoridad de sesión + almacenamiento de producción: sin
    // degradación silenciosa a un modo sin persistencia).
    if (protectedRoute !== null) {
      return applyProtectedRouteGate(
        productionView,
        protectedSnapshot?.route ?? null,
        protectedSnapshot?.routeError ?? null,
        i18n,
      );
    }
    return productionView;
  }, [
    experimental,
    experimentalSnapshot,
    protectedRoute,
    protectedSnapshot,
    supervisor.unsupported,
    supervisor.error,
    supervisor.status,
    managed.result,
    managed.error,
    enginePort,
    engine.result,
    selectedModelId,
    i18n,
  ]);

  const switching = models.pending !== null;
  /** En Programar hace falta además poder leer el proyecto, y un modelo que sepa
   *  pedir archivos: lo dice el motor. */
  const unreadable = project !== undefined && project.problem !== null;
  const cannotRead = project !== undefined && engineView.canChat && engineView.tools !== true;
  /** Desde que se elige otro modelo, el que se va ya no recibe mensajes. */
  const view = useMemo(
    () => (switching || unreadable || cannotRead ? { ...engineView, canChat: false } : engineView),
    [engineView, switching, unreadable, cannotRead],
  );

  const activeConversation =
    snapshot.conversations.find((c) => c.id === snapshot.activeConversationId) ??
    null;
  const activeAssistant = lastAssistant(activeConversation);

  /** Cuánto se le pide al modelo que piense (T8, fase 1a). Viaja con cada
   *  pregunta. */
  const thinking = useThinking(view.profileId, view.thinking);
  /** Se le pidió que no pensara y ha pensado: la opción no vale para ese modelo. */
  const thoughtAnyway =
    activeAssistant?.thinking === "off" &&
    activeAssistant.phase === "completed" &&
    // Al reabrir una conversación antigua ya no es noticia.
    activeAssistant.clientEndedAtMs !== null &&
    (activeAssistant.reasoningContent ?? "").trim() !== "";
  const { ignoredOff } = thinking;
  const thinker = thoughtAnyway ? activeAssistant.profileId : null;
  useEffect(() => {
    if (thinker !== null) ignoredOff(thinker);
  }, [thinker, ignoredOff]);
  /** Desde dónde leyó el modelo la última pregunta que se le envió. */
  const cut = useMemo(
    () =>
      activeConversation === null
        ? null
        : contextCut(activeConversation.messages, activeConversation.summaries),
    [activeConversation],
  );
  const compaction = useCompaction(controller, view.profileId, selectedModelId, i18n);
  /** Ya no caben otra pregunta y su respuesta. */
  const isFull =
    activeConversation !== null &&
    conversationIsFull(
      activeConversation.messages.length + (activeConversation.hiddenMessages ?? 0),
    );

  /** Un solo turno en vuelo en toda la app: cualquier fase no terminal lo
   *  indica, tanto si vive en la conversación activa como en otra. */
  const turnActive = snapshot.conversations.some((conversation) =>
    conversation.messages.some(
      (message) => message.role === "assistant" && !isTerminalPhase(message.phase),
    ),
  );

  /** El modelo está contestando en la otra sección: aquí se espera. */
  const elsewhere = useTurnElsewhere(controller);

  /** Memoria en disco (T12): se guarda la conversación que se deja y se recupera esta. */
  const memory = useDiskMemory({
    enabled: protectedRoute !== null,
    engine: engineView.canChat ? snapshot.supervisorGeneration : null,
    conversationId: snapshot.activeConversationId,
    answering: turnActive || elsewhere,
    detailed: technical && detailsOpen,
  });

  /** Habilidades (T9, fase 1b): del proyecto entero, o de cada conversación. */
  const skillPlace: SkillPlace | null =
    project !== undefined
      ? { kind: "project", id: project.id }
      : snapshot.activeConversationId === null
        ? null
        : { kind: "conversation", id: snapshot.activeConversationId };
  const skills = useSkillPicker({
    enabled: protectedRoute !== null,
    place: skillPlace,
    draft,
    change: (next) => drafts.change(draftKey, next),
    messages: activeConversation?.messages ?? NO_MESSAGES,
    answering: turnActive,
  });
  /** Las que llamó el usuario para esa respuesta y siguen encendidas: al repetir la
   *  pregunta se vuelven a llamar. */
  const calledFor = (answer: ConversationDto["messages"][number] | undefined): string[] =>
    answer === undefined
      ? []
      : loadedIn([answer], true).filter((name) =>
          [...skills.own, ...skills.fromProject].some((row) => row.on && row.name === name),
        );
  const [, setSkillsScreen] = useSkillsScreen();
  /** Aplicaciones (T9, fase 2c): encendidas en la conversación o, en Programar, solo la
   *  que se elige para cada pregunta. */
  const apps = useAppPicker({
    enabled: protectedRoute !== null,
    inProject: project !== undefined,
    conversationId: snapshot.activeConversationId,
    draft,
    change: (next) => drafts.change(draftKey, next),
    answering: turnActive,
  });
  /** La que eligió el usuario para esa respuesta, si sigue valiendo. */
  const calledAppFor = (answer: ConversationDto["messages"][number] | undefined): string | null => {
    if (answer?.role !== "assistant") return null;
    const id = answer.calledApp ?? (project === undefined ? null : firstAppIn(answer.steps));
    return apps.rows.some((row) => row.usable && row.app.id === id) ? id : null;
  };
  const [, setSkillsTab] = useSkillsTab();
  const [, setAppsScreen] = useAppsScreen();
  const toSkills = (name?: string): void => {
    setSkillsTab("skills");
    if (name !== undefined) setSkillsScreen({ kind: "view", name });
    navigate("skills");
  };
  const toApps = (id?: string): void => {
    setSkillsTab("apps");
    setAppsScreen(id === undefined ? { kind: "list" } : { kind: "app", id, adding: false });
    navigate("skills");
  };
  const calling = (use: () => void) => (caret: number) => {
    use();
    setText(withoutSlash(draft.text, caret));
  };
  const skillItem = (row: PickerRow): SlashItem => ({
    key: `${row.kind}:${row.path ?? ""}:${row.name}`,
    name: row.name,
    text: row.on ? row.description : `${i18n.t.skills.picker.slashOff} · ${row.description}`,
    pick: calling(() => skills.use(row)),
  });
  const slash = useSlash({
    text: draft.text,
    items: [
      // Las del proyecto se encienden mirándolas antes, en su panel.
      ...skills.own.filter((row) => !row.touched && !row.called),
      ...skills.fromProject.filter((row) => row.on && !row.called),
    ]
      .map(skillItem)
      .concat(
        apps.allowed && engineView.tools !== false
          ? apps.rows
              .filter((row) => row.usable && !row.called)
              .map((row) => ({
                key: `app:${row.app.id}`,
                name: row.slash,
                text: row.app.ready === null ? row.name : i18n.t.apps.ready[row.app.ready].what,
                tag: i18n.t.apps.picker.slashTag,
                pick: calling(() => apps.use(row)),
              }))
          : [],
      ),
  });

  /** Una aplicación espera permiso: en la conversación que se ve, en otra de aquí, o en la
   *  otra sección. */
  const waitingIn = controller.waitingPermissionIn;
  const waitingHere = waitingIn !== null && waitingIn === snapshot.activeConversationId;
  const waitingSection = usePermissionSection();
  const waitingAway =
    waitingIn !== null && !waitingHere
      ? {
          text: i18n.t.apps.waitsInOther,
          go: () => {
            const there = snapshot.conversations.find(({ id }) => id === waitingIn);
            if (there !== undefined) selectConversation(there);
          },
        }
      : waitingSection !== null && waitingIn === null
        ? {
            text:
              waitingSection === "coding" ? i18n.t.apps.waitsInCoding : i18n.t.apps.waitsInChat,
            go: () => navigate(waitingSection),
          }
        : null;

  /** Cancelación sin confirmación (`requestUnknown`) visible en la sesión. */
  const cancelUncertain = snapshot.conversations.some((conversation) =>
    conversation.messages.some(
      (message) => message.role === "assistant" && message.cancelUncertain,
    ),
  );

  /** Cancelación SOLICITADA (fase `cancelling`) visible en la sesión: la
   *  parada es local y el motor no la confirma (contrato heredado). */
  const cancelRequested = snapshot.conversations.some((conversation) =>
    conversation.messages.some(
      (message) => message.role === "assistant" && message.phase === "cancelling",
    ),
  );

  // Puerta de la ruta protegida: si bloquea, el problema no es del motor
  // (no se muestra el aviso del motor) y Sencillo la explica en llano.
  const routeGate =
    protectedRoute !== null
      ? plainRouteGate(
          protectedSnapshot?.route ?? null,
          (protectedSnapshot?.routeError ?? null) !== null,
          i18n,
        )
      : null;
  /** El modelo está en camino: lo que se envíe ahora saldrá al estar listo. */
  const engineComing =
    !experimentalRoute &&
    !view.canChat &&
    routeGate === null &&
    !models.testing &&
    (switching ||
      view.status === "starting" ||
      view.status === "verifying" ||
      managed.modelWatching);
  /** Más sitio para leer (Programar): mientras se calcula, el modelo está parado. */
  const room = useMoreRoom({
    enabled: project !== undefined && !unreadable && !cannotRead,
    technical,
    contextTokens: engineView.canChat && !switching ? engineView.contextTokens : null,
    current: models.current,
    blocked: turnActive || elsewhere || switching || models.testing,
    use: models.use,
    openEngines: () => navigate("engine-studio"),
  });
  /** No hay motor en marcha, pero sí modelos que cargar. */
  const unloaded =
    !room.holding &&
    (view.status === "noEngine" || view.status === "externalOnly") && models.profiles.length > 0;
  /** El que se cargaría al enviar: el que se ha parado solo o el último usado. */
  const loadable =
    engineComing || routeGate !== null || room.holding || unreadable
      ? null
      : models.failure !== null
        ? models.failure.died
          ? models.failure.choice
          : null
        : unloaded && models.suggested !== null
          ? choiceOf(models.suggested)
          : null;
  useAutoStart(models, view.status === "noEngine" && loadable !== null);
  const loadingId = models.pending?.profileId ?? supervisor.status?.profileId ?? null;
  const usualMs = useMemo(
    () => (engineComing && loadingId !== null ? expectedStart(loadingId) : null),
    [engineComing, loadingId],
  );
  /** Lo que lleva; al parar el anterior todavía no ha empezado. */
  const elapsedMs = switching ? 0 : (supervisor.status?.uptimeMs ?? 0);
  /** Entre que se para un motor y se acepta el otro no hay ninguno en marcha,
   *  pero «detenido» no es lo que está pasando. */
  const switchLabel = !switching
    ? null
    : models.replacing
      ? t.models.changing
      : (technical ? i18n.t.engineView : i18n.t.plain).composer.engineStarting;

  // T0.I6-A — Estado contextual del campo de escritura: la indicación junto
  // al composer distingue la situación real del motor/ruta con las fuentes
  // existentes (supervisor, servicio gestionado, snapshot del controlador y
  // estado declarado de la ruta). Se actualiza automáticamente con ellas; no
  // inventa porcentajes de progreso.
  const composerContext = useMemo(
    () =>
      deriveComposerContextState({
        routeError: routeSnapshot?.routeError ?? null,
        routeDocument: routeSnapshot?.route?.document ?? null,
        storageAvailable:
          routeSnapshot?.route !== undefined && routeSnapshot.route !== null
            ? routeSnapshot.route.storageAvailable
            : null,
        storageError: routeSnapshot?.route?.storageError ?? null,
        conversationsLoading: routeSnapshot?.conversationsLoading ?? false,
        startupRecoveryState:
          routeSnapshot?.route?.startupRecovery.state ?? null,
        supervisorState: supervisor.status?.state ?? null,
        supervisorActive: supervisor.status?.active ?? null,
        modelWatching: managed.modelWatching,
        canChat: view.canChat,
        turnActive,
        cancelling: cancelRequested,
      }, i18n),
    [
      routeSnapshot,
      supervisor.status,
      managed.modelWatching,
      view.canChat,
      turnActive,
      cancelRequested,
      i18n,
    ],
  );

  const refreshAll = (): void => {
    if (route !== null) {
      // T0.I4/T0.I5/T0.I6: se relee el estado declarado de la ruta, se
      // recarga el listado almacenado (hidratación de verificación) y se
      // verifica el historial de la conversación activa. En la ruta
      // protegida las fuentes reales del motor TAMBIÉN están disponibles
      // (sus comandos siguen registrados), así que también se relee.
      void Promise.allSettled([
        route.refreshStatus(),
        route.loadStoredConversations(),
        snapshot.activeConversationId !== null
          ? route.refreshHistory(snapshot.activeConversationId)
          : Promise.resolve(),
        ...(protectedRoute !== null
          ? [supervisor.refresh(), managed.refresh(), engine.refresh()]
          : []),
      ]);
      return;
    }
    void Promise.allSettled([
      supervisor.refresh(),
      managed.refresh(),
      engine.refresh(),
    ]);
  };

  /** «Nueva conversación» y Ctrl+N (T6, fase 5): enseñan la conversación
   *  nueva, con lo que tuviera a medio escribir, sin crear nada. */
  const startNew = (): void => {
    setActionError(null);
    forgetFile();
    if (!experimentalRoute) {
      controller.setActiveConversation(null);
      composerRef.current?.focus();
      return;
    }
    // Ventana experimental: el botón crea. T3 · D4: con la conversación activa
    // vacía y sin borrador no se crea otra (se acumularían conversaciones
    // vacías): se enfoca el campo.
    if (
      activeConversation !== null &&
      activeConversation.messages.length === 0 &&
      draft.text.trim() === ""
    ) {
      composerRef.current?.focus();
      return;
    }
    // T0.I4: creación en la base de la ruta bajo la autoridad interna de Rust
    // (el usuario nunca aporta identificadores: los genera la integración).
    void route.createConversation(t.newConversation).catch((rejection) => {
      setActionError(t.createFailed(rejectionReason(rejection, i18n)));
    });
  };

  /** Crea la conversación a la que se va a enviar, ya con su título. `null`:
   *  no se ha creado (la app está con otra operación). */
  const createTitled = async (title: string): Promise<string | null> =>
    route !== null
      ? route.createConversation(title, {
          ifNoneActive: true,
          instructions: draft.instructions,
        })
      : controller.createConversation({ title }).id;

  /** Selección de conversación: con ruta activa verifica además en segundo
   *  plano el historial persistido (solo lectura). */
  const selectConversation = (conversation: ConversationDto): void => {
    forgetFile();
    if (route !== null) {
      try {
        route.selectConversation(conversation.id);
        setActionError(null);
      } catch (rejection) {
        setActionError(rejectionReason(rejection, i18n));
      }
      return;
    }
    controller.setActiveConversation(conversation.id);
  };

  /** Recuperación de un turno interrumpido (T0.I4/T0.I6): acción explícita
   *  sobre un candidato declarado por la última lectura de la base. */
  const recoverTurn = (messageId: string): void => {
    if (route === null) return;
    void route.recoverTurn(messageId).catch((rejection) => {
      setActionError(t.recoverFailed(rejectionReason(rejection, i18n)));
    });
  };

  const deleteConversation = (conversation: ConversationDto): void => {
    if (route !== null) {
      // T0.I5/T0.I6: borrado persistente CON CONFIRMACIÓN previa (la UI
      // pregunta; el runtime borra la fila en la base y solo entonces la
      // memoria). La exclusividad frente a inferencias activas la protege el
      // runtime (rechazo declarado) y el botón (deshabilitado con turno en
      // curso).
      const id = conversation.id;
      void route
        .deleteConversation(id)
        .then(() => {
          setActionError(null);
          setDeletingId(null);
          drafts.drop(id);
        })
        .catch((rejection) => {
          setActionError(t.deleteFailed(conversation.title, rejectionReason(rejection, i18n)));
          setDeletingId(null);
        });
      return;
    }
    try {
      controller.deleteConversation(conversation.id);
      drafts.drop(conversation.id);
      setActionError(null);
    } catch (rejection) {
      setActionError(t.deleteFailed(conversation.title, rejectionReason(rejection, i18n)));
    }
  };

  /** Renombrado persistente (T0.I5/T0.I6): confirma la edición en curso. El
   *  runtime renombra la fila en la base y solo entonces la memoria; un
   *  rechazo se declara y la edición permanece abierta. */
  const commitRename = (): void => {
    if (route === null || renamingId === null) return;
    const trimmed = renameDraft.trim();
    if (trimmed === "") {
      setActionError(t.renameEmpty);
      return;
    }
    const id = renamingId;
    void route
      .renameConversation(id, trimmed)
      .then(() => {
        setActionError(null);
        setRenamingId(null);
        setRenameDraft("");
      })
      .catch((rejection) => {
        setActionError(t.renameFailed(rejectionReason(rejection, i18n)));
      });
  };

  const cancelRename = (): void => {
    setRenamingId(null);
    setRenameDraft("");
    setActionError(null);
  };

  const saveToFile = async (conversation: ConversationDto): Promise<void> => {
    setActionError(null);
    setFile({ saving: true, path: null });
    let path: string | null = null;
    try {
      path = await exportConversation(conversation.id, i18n);
    } catch (rejection) {
      setActionError(errorText(rejection, i18n));
    }
    setFile({ saving: false, path });
  };

  /** Instrucciones de la conversación que se ve. Las de una nueva esperan a su
   *  primera pregunta: nacen con ella. */
  const instructions = activeConversation === null ? draft.instructions : (activeConversation.system ?? "");
  const saveInstructions = async (text: string): Promise<void> => {
    if (activeConversation === null) {
      drafts.change(ownKey, (current) => ({ ...current, instructions: text }));
      return;
    }
    let reason: string = t.createBusy;
    try {
      if ((await protectedRoute?.setInstructions(activeConversation.id, text)) === true) return;
    } catch (rejection) {
      reason = rejectionReason(rejection, i18n);
    }
    throw new Error(t.instructions.failed(reason));
  };

  const setText = (text: string): void => {
    drafts.change(draftKey, (current) => ({ ...current, text, error: null }));
  };
  const sayWhy = (key: string, rejection: unknown): void => {
    // El mismo motivo que se lee bajo una respuesta fallida.
    const reason = rejectionReason(rejection, i18n);
    drafts.change(key, (current) => ({ ...current, error: t.sendFailed(reason) }));
  };

  /**
   * Entrega lo escrito a una conversación que ya existe. En cuanto el mensaje
   * está en ella, el cuadro queda libre: lo que se escriba mientras el motor
   * acepta el envío es ya otro mensaje. Si no llega a empezar, lo escrito
   * sigue en su sitio, con el motivo; si falla después, la pregunta está en la
   * conversación con «Reintentar».
   *
   * `replaces`: es otra versión de esa pregunta. Si se rechaza, se sigue
   * cambiando, con lo escrito y el motivo.
   */
  const deliver = async (
    conversationId: string,
    sent: Draft,
    title: string,
    replaces?: string,
  ): Promise<void> => {
    const key = replaces === undefined ? conversationId : editKey(replaces);
    const conversation = controller
      .getSnapshot()
      .conversations.find((item) => item.id === conversationId);
    const current = conversation?.title ?? title;
    // El título sale de la PRIMERA pregunta y solo sustituye uno que puso la
    // app: ni el del usuario, ni el de una conversación que ya tiene preguntas.
    // La ventana experimental no lo guarda.
    const automatic =
      (conversation?.messages.length ?? 0) === 0 &&
      (isUntitled(current) || current === sent.autoTitle);
    const kept = automatic ? title : current;
    const delivery = controller.sendMessage({
      conversationId,
      text: formatMessage(sent.text.trim(), sent.attachments, language),
      files: readyFiles(sent.files),
      ...(experimentalRoute ? {} : { title: kept, thinking: thinking.level }),
      ...(replaces === undefined ? {} : { replaces }),
      ...skillsOf(sent),
      ...appsOf(sent),
    });
    sending.release();
    /** El cuadro ya está libre para otro mensaje. */
    const cleared = replaces === undefined && controller.hasActiveTurnFor(conversationId);
    if (replaces !== undefined) {
      setEditing(null);
    } else if (cleared) {
      // Lo tecleado mientras se comprobaba el motor es ya el mensaje siguiente.
      drafts.change(conversationId, ({ text, files, instructionsEdit, skills, apps }) => ({
        ...EMPTY_DRAFT,
        instructionsEdit,
        // Hasta que Rust las guarde, siguen siendo las encendidas.
        skills,
        apps,
        text: text.startsWith(sent.text) ? text.slice(sent.text.length) : "",
        files: files.filter((file) => !sent.files.includes(file)),
      }));
      if (route !== null && !experimentalRoute && kept !== current) {
        void route.saveTitle(conversationId, kept);
      }
    }
    try {
      await delivery;
      if (replaces !== undefined) drafts.drop(key);
    } catch (rejection) {
      // No ha empezado: lo escrito vuelve al cuadro, con lo que se haya tecleado después.
      if (cleared) {
        drafts.change(key, ({ text, files, instructionsEdit }) => ({
          ...sent,
          instructionsEdit,
          text: [sent.text, text].filter((part) => part.trim() !== "").join("\n"),
          files: [...sent.files, ...files],
        }));
      }
      sayWhy(key, rejection);
      if (replaces !== undefined) setEditing({ conversationId, questionId: replaces });
    }
  };

  /** ¿Sigue ahí el motor? Con el modelo listo nadie lo sondea, y puede haberse
   *  parado solo. Si no se puede saber, lo dirá el envío. */
  const stillRunning = async (): Promise<boolean> =>
    experimentalRoute || (await supervisor.refresh())?.active !== false;

  /** Envía lo escrito. Sin conversación activa, primero la crea y luego envía
   *  a esa, aunque mientras tanto se haya abierto otra. */
  const submit = async (): Promise<void> => {
    if (!canSend || !sending.take(draftKey)) return;
    if (!(await stillRunning())) {
      // No se crea ni se envía nada: espera a que vuelva a estar cargado.
      sending.release();
      queued.queue();
      return;
    }
    const title = titleFromQuestion(draft.text, [
      ...readyFiles(draft.files),
      ...draft.attachments,
    ]);
    if (snapshot.activeConversationId !== null) {
      await deliver(snapshot.activeConversationId, draft, title, edited?.id);
      return;
    }
    drafts.change(newKey, (current) => ({ ...current, error: null }));
    let created: string | null;
    try {
      created = await createTitled(title);
      if (created === null) throw new Error(t.createBusy);
    } catch (rejection) {
      sending.release();
      const error = t.createFailed(rejectionReason(rejection, i18n));
      drafts.change(newKey, (current) => ({ ...current, error }));
      return;
    }
    // Lo escrito se va con su conversación: si el envío falla, está ahí.
    const moved: Draft = { ...draft, error: null, autoTitle: title };
    drafts.change(created, () => moved);
    drafts.drop(newKey);
    await deliver(created, moved, title);
  };

  const attaching = useAttach({
    drafts,
    draftKey,
    draft,
    contextTokens: view.contextTokens,
    canRead: protectedRoute !== null,
  });
  /** Lee, valida y añade archivos a lo que se está escribiendo. */
  const addFiles = (files: readonly File[]): void => {
    if (files.length === 0) return;
    if (canAttach) attaching.add(files);
    else if (experimentalRoute) {
      drafts.change(draftKey, (current) => ({ ...current, notices: [t.attachNoConversation] }));
    }
  };

  /** Una captura pegada, o archivos copiados en el Explorador. Si lo copiado también es texto,
   *  como unas celdas de Excel, manda el texto. */
  const onPaste = (event: PasteLike): void => {
    const { clipboardData } = event;
    const files = Array.from(clipboardData?.files ?? []);
    if (files.length === 0 || clipboardData?.getData("text/plain") !== "") return;
    event.preventDefault();
    composerRef.current?.focus();
    addFiles(files.map((file, at) => namedPaste(file, draft.files.length + at + 1, i18n)));
  };
  // Y si el cuadro no tiene el foco, como nada más abrir el Chat, también.
  const pasteAnywhere = useRef(onPaste);
  pasteAnywhere.current = onPaste;
  useEffect(() => {
    const onWindowPaste = (event: globalThis.ClipboardEvent): void => {
      const writing =
        event.target instanceof Element &&
        event.target.closest("input, textarea, [contenteditable]") !== null;
      if (!writing && !event.defaultPrevented) pasteAnywhere.current(event);
    };
    window.addEventListener("paste", onWindowPaste);
    return () => window.removeEventListener("paste", onWindowPaste);
  }, []);

  const hasFiles = (event: DragEvent<HTMLElement>): boolean =>
    Array.from(event.dataTransfer.types).includes("Files");
  const onDragOver = (event: DragEvent<HTMLElement>): void => {
    if (!hasFiles(event)) return;
    // Se anula siempre: si no, el WebView abriría el archivo en la ventana.
    event.preventDefault();
    const accepted = canAttach || experimentalRoute;
    event.dataTransfer.dropEffect = accepted ? "copy" : "none";
    if (accepted && !dropActive) setDropActive(true);
  };
  const onDragLeave = (event: DragEvent<HTMLElement>): void => {
    const next = event.relatedTarget;
    if (next instanceof Node && event.currentTarget.contains(next)) return;
    setDropActive(false);
  };
  const onDrop = (event: DragEvent<HTMLElement>): void => {
    if (!hasFiles(event)) return;
    event.preventDefault();
    setDropActive(false);
    addFiles(Array.from(event.dataTransfer.files));
  };

  // T3 · fase 4 — «Reintentar» (D2): solo la ÚLTIMA respuesta, solo si se
  // canceló, falló o se desconectó (no viaja al modelo) y solo si justo
  // antes está la pregunta. Reenvía exactamente esa pregunta como turno
  // nuevo; la respuesta anterior queda visible y el borrador no se toca.
  const retryTarget = (() => {
    if (activeConversation === null) return null;
    const messages = activeConversation.messages;
    const last = messages[messages.length - 1];
    const previous = messages[messages.length - 2];
    if (last === undefined || previous === undefined) return null;
    if (last.role !== "assistant" || previous.role !== "user") return null;
    if (!RETRYABLE_PHASES.has(last.phase)) return null;
    // Repetirla daría lo mismo: no cabe. Lo demás sí: si se sabe cuánto le cabe, se resume.
    if (last.error?.code === "questionTooLong") return null;
    if (last.error?.code === "contextFull" && view.contextTokens === null) return null;
    return {
      assistantId: last.id,
      question: previous,
      calls: calledFor(last),
      app: calledAppFor(last),
    };
  })();
  /** Vuelve a hacer una pregunta tal cual: detrás de todo, o como otra versión
   *  de `replaces`. */
  const repeat = async (
    conversationId: string,
    question: UserMessageDto,
    { calls, app }: Pick<Draft, "calls" | "app">,
    replaces?: string,
  ): Promise<void> => {
    if (!view.canChat || turnActive || elsewhere || !sending.take(conversationId)) return;
    const running = await stillRunning();
    sending.release();
    // Si se ha parado, ya hay un aviso que ofrece cargarlo.
    if (!running) return;
    drafts.change(conversationId, (current) => ({ ...current, error: null }));
    controller
      .sendMessage({
        conversationId,
        text: question.content,
        files: question.files,
        thinking: thinking.level,
        ...(replaces === undefined ? {} : { replaces }),
        ...skillsOf({ calls, skills: [] }),
        ...appsOf({ app, apps: [] }),
      })
      .catch((rejection: unknown) => sayWhy(conversationId, rejection));
  };
  const retry = (): void => {
    if (activeConversation === null || retryTarget === null) return;
    const { question } = retryTarget;
    if (loadsToSee({ conversationId: activeConversation.id, questionId: question.id })) return;
    void repeat(activeConversation.id, question, retryTarget);
  };

  // T8 · fase 1c — Versiones de una pregunta.
  const questionOf = ({ conversationId, questionId }: QuestionRef): UserMessageDto | null => {
    const found = snapshot.conversations
      .find(({ id }) => id === conversationId)
      ?.messages.find(({ id }) => id === questionId);
    return found?.role === "user" ? found : null;
  };
  /** La respuesta que se ve debajo de una pregunta. */
  const answerTo = (ref: QuestionRef): ConversationDto["messages"][number] | undefined => {
    const messages =
      snapshot.conversations.find(({ id }) => id === ref.conversationId)?.messages ?? NO_MESSAGES;
    return messages[messages.findIndex(({ id }) => id === ref.questionId) + 1];
  };
  /** La pregunta lleva imágenes y el modelo ve, pero no se ha cargado para eso: se carga, y
   *  luego contesta. */
  const loadsToSee = (ref: QuestionRef): boolean => {
    if (questionOf(ref)?.files?.some(isImage) !== true) return false;
    if (view.sees === true || models.current === null || !vision.open()) return false;
    answerWith.hold({ ...choiceOf(models.current), ...ref });
    return true;
  };
  const answerAgain = (ref: QuestionRef): void => {
    const question = questionOf(ref);
    if (question === null || loadsToSee(ref)) return;
    const answer = answerTo(ref);
    const again = { calls: calledFor(answer), app: calledAppFor(answer) };
    void repeat(ref.conversationId, question, again, question.id);
  };
  const startEditing = (questionId: string): void => {
    if (activeConversation === null) return;
    const ref = { conversationId: activeConversation.id, questionId };
    const question = questionOf(ref);
    if (question === null) return;
    const { text, attachments } = splitMessage(question.content);
    // Lo que se dejó a medio cambiar sigue ahí; tras «Cancelar», ya no.
    drafts.change(editKey(questionId), (current) =>
      current === EMPTY_DRAFT
        ? {
            ...EMPTY_DRAFT,
            text,
            calls: calledFor(answerTo(ref)),
            app: calledAppFor(answerTo(ref)),
            attachments: attachments.map(({ name, content }) => ({
              id: newAttachmentId(),
              name,
              sizeBytes: new TextEncoder().encode(content).length,
              content,
            })),
            files: (question.files ?? []).map(asDraftFile),
          }
        : current,
    );
    setEditing(ref);
    composerRef.current?.focus();
  };
  const stopEditing = (): void => {
    if (edited !== null) drafts.drop(editKey(edited.id));
    setEditing(null);
    composerRef.current?.focus();
  };
  const showVersion = (questionId: string): void => {
    if (activeConversation === null || protectedRoute === null) return;
    setActionError(null);
    protectedRoute
      .showVersion(activeConversation.id, questionId)
      .then((shown) => {
        if (!shown) setActionError(t.versions.showFailed(t.createBusy));
      })
      .catch((rejection: unknown) =>
        setActionError(t.versions.showFailed(rejectionReason(rejection, i18n))),
      );
  };
  /** Se va a enseñar la lista de modelos: qué hay, y cuáles ven. */
  const askModels = (): void => {
    models.ask();
    vision.ask();
  };
  /** La pregunta con el menú de «Contestar con…» abierto. */
  const [modelsFor, setModelsFor] = useState<string | null>(null);
  const doing: MessageActions = {
    edit: startEditing,
    again: (questionId) => {
      if (activeConversation !== null) {
        answerAgain({ conversationId: activeConversation.id, questionId });
      }
    },
    show: showVersion,
    models: (questionId) => {
      if (questionId !== null) askModels();
      setModelsFor(questionId);
    },
  };
  const latestDoing = useRef(doing);
  latestDoing.current = doing;
  /** Siempre el mismo objeto: los mensajes que no cambian no se repintan. */
  const messageActions = useMemo<MessageActions>(
    () => ({
      edit: (id) => latestDoing.current.edit(id),
      again: (id) => latestDoing.current.again(id),
      show: (id) => latestDoing.current.show(id),
      models: (id) => latestDoing.current.models(id),
    }),
    [],
  );

  const onKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>): void => {
    if (slash.onKeyDown(event)) return;
    const lastCall = draft.calls[draft.calls.length - 1];
    if (event.key === "Backspace" && draft.text === "" && lastCall !== undefined) {
      skills.drop(lastCall);
      return;
    }
    if (event.key === "Backspace" && draft.text === "" && apps.called !== null) {
      apps.drop();
      return;
    }
    if (event.key !== "Enter" || event.shiftKey) return;
    // IME: mientras se compone un carácter (pinyin, eñes…) Enter confirma
    // el candidato, no envía. `keyCode 229` cubre navegadores antiguos.
    if (event.nativeEvent.isComposing || event.keyCode === 229) return;
    event.preventDefault();
    onSend();
  };

  // T3 · fase 4: lo que viajaría, para no ofrecer un envío que el backend
  // rechazaría por largo (32 000 caracteres por mensaje).
  const outgoingLength = useMemo(
    () => formatMessage(draft.text.trim(), draft.attachments, language).length,
    [draft.text, draft.attachments, language],
  );
  const messageTooLong = outgoingLength > MAX_MESSAGE_CHARS;
  /** Un archivo sin acabar de leer: el envío lo espera. */
  const filesPending = isReading(draft.files);
  const pastImages = (activeConversation?.messages ?? NO_MESSAGES).some(
    (message) => message.role === "user" && message.files?.some(isImage) === true,
  );
  const chip = deriveEngineChip(
    {
      engineKind: managed.result?.engine ?? null,
      experimental: experimentalRoute,
      modelId: view.modelId,
    },
    i18n,
  );
  const wait = useRef<() => void>(() => undefined);
  /** ¿Puede ver el modelo las imágenes? (T13) */
  const vision = useSight({
    scope,
    enabled: protectedRoute !== null,
    attached: draftImages(draft.files).length,
    before: pastImages,
    models,
    loaded:
      engineView.canChat && !switching && engineView.profileId !== null
        ? { profileId: engineView.profileId, model: chip.modelName ?? engineView.profileId }
        : null,
    sees: engineView.canChat && !switching && engineView.sees === true,
    offered: loadable,
    idle:
      !turnActive &&
      !elsewhere &&
      !engineComing &&
      !models.testing &&
      compaction.running === null &&
      sending.held === null,
    onWait: () => wait.current(),
    onReadLetters: () => {
      for (const file of draft.files) {
        attaching.readLettersOf(file, snapshot.activeConversationId);
      }
    },
  });
  const { sight } = vision;
  /** El modelo no sabe buscar en los archivos, y no le caben enteros: hay que decirlo. */
  const filesTooLong =
    protectedRoute !== null &&
    view.canChat &&
    view.tools !== true &&
    !fitWhole(
      [
        ...(activeConversation?.messages ?? NO_MESSAGES).flatMap((message) =>
          message.role === "user" ? (message.files ?? []) : [],
        ),
        ...readyFiles(draft.files),
      ].filter(isFile),
      view.contextTokens,
    );

  /** Pantalla de conversación nueva: aún no existe, pero ya se puede escribir. */
  const isNew = activeConversation === null && !experimentalRoute;
  const welcomeKind =
    project === undefined ? "chat" : project.empty ? "emptyProject" : "project";
  /** Se está creando la conversación de lo que hay escrito. */
  const creating = isNew && sending.held === newKey;
  /** Se escribe aunque el motor no esté listo (solo «Enviar» espera), salvo
   *  que la app no pueda guardar lo que se envíe. La ventana experimental, solo
   *  con el motor listo y una conversación abierta, como siempre. */
  const canWrite = experimentalRoute
    ? view.canChat && activeConversation !== null
    : view.status !== "unsupported" &&
      composerContext.kind !== "initError" &&
      composerContext.kind !== "storageUnavailable" &&
      !unreadable;
  const canAttach = experimentalRoute ? activeConversation !== null : canWrite && !creating;

  /** El modelo que se esperaba no ha podido cargarse. */
  const lost = models.failure !== null && !models.failure.died;
  /** «Contestar con…»: la pregunta espera a que ese modelo esté listo. Si no
   *  arranca, no se crea nada. */
  const answerWith = useHeld<AnswerWith>(`${scope}chat.answerWith`, {
    wanted: (item) => controller.hasConversation(item.conversationId),
    coming: engineComing,
    ready: (item) =>
      view.canChat &&
      view.profileId === item.profileId &&
      !turnActive &&
      !elsewhere &&
      sending.held === null,
    lost,
    act: answerAgain,
  });

  // El botón de envío solo se habilita con texto real o algún adjunto: el
  // espacio en blanco no constituye un mensaje (submit() lo recorta igualmente).
  const complete =
    // Primero contesta lo que se le ha pedido al modelo que viene.
    answerWith.item === null &&
    (activeConversation !== null || isNew) &&
    canWrite &&
    !turnActive &&
    !elsewhere &&
    compaction.running === null &&
    sending.held === null &&
    draft.reading === 0 &&
    (draft.text.trim() !== "" || draft.attachments.length + draft.files.length > 0) &&
    !messageTooLong &&
    !isFull;
  const canSend = view.canChat && complete && !filesPending && sight.kind === "fine";

  // T6 · fase 5d — Con el modelo en camino, o los archivos leyéndose (T13), también se
  // envía: el mensaje sale solo en cuanto esté listo. Y sin ninguno, enviar carga el último
  // que se usó.
  const queued = useQueuedSend({
    scope,
    key: draftKey,
    draft,
    coming: engineComing || filesPending || isOnItsWay(sight),
    ready: canSend,
    // Era para el modelo que no ha podido cargarse, no para el que haya.
    lost,
    send: () => void submit(),
  });
  // Hay un mensaje esperando y ningún motor en camino: se carga el suyo.
  const toLoad = queued.waiting && canLoadNow(sight) ? loadable : null;
  const load = useRef(models.use);
  load.current = models.use;
  useEffect(() => {
    if (toLoad !== null) {
      void load.current(toLoad, { images: vision.wanted, onExplained: queued.cancel });
    }
    // Una vez por modelo: `toLoad` es otro objeto en cada pintado.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [toLoad?.profileId]);
  const canQueue =
    complete &&
    !canSend &&
    !needsDecision(sight) &&
    (engineComing ||
      loadable !== null ||
      (view.canChat && (filesPending || isOnItsWay(sight))));
  wait.current = () => {
    // Con solo la imagen aún no hay pregunta: saldrá cuando se envíe.
    if (complete && draft.text.trim() !== "" && !queued.waiting) queued.queue();
  };
  const onSend = (): void => {
    if (!canSend && !canQueue) return;
    // El foco vuelve al cuadro: en el botón, otro Intro pulsaría «Detener».
    composerRef.current?.focus();
    forgetFile();
    if (canSend) void submit();
    else if (!queued.waiting) {
      queued.queue();
      // Las imágenes son de antes: hasta ahora no hacía falta que las viera.
      vision.open();
    }
  };

  const metrics = activeAssistant;

  /** Candidatos de recuperación de la conversación activa (T0.I4/T0.I6):
   *  mensajes asistente NO terminales declarados por la última lectura de la
   *  base. */
  const recoveryForActive =
    routeSnapshot !== null && snapshot.activeConversationId !== null
      ? routeSnapshot.recovery.filter(
          (candidate) =>
            candidate.conversationId === snapshot.activeConversationId,
        )
      : [];

  // T3 — Seguimiento del final: cambia con cada mensaje nuevo y con cada
  // fragmento del último (texto o razonamiento) y con su fase.
  const lastMessage =
    activeConversation !== null && activeConversation.messages.length > 0
      ? activeConversation.messages[activeConversation.messages.length - 1]
      : null;
  const contentKey =
    lastMessage === null
      ? `${snapshot.activeConversationId ?? ""}:0`
      : `${snapshot.activeConversationId ?? ""}:${activeConversation?.messages.length ?? 0}:${
          lastMessage.content.length
        }:${
          lastMessage.role === "assistant"
            ? `${lastMessage.reasoningContent?.length ?? 0}:${lastMessage.phase}${
                // La tarjeta que pide permiso tiene que verse.
                lastMessage.permission == null ? "" : `:${lastMessage.permission.id}`
              }`
            : ""
        }`;
  const follow = useFollowBottom(contentKey, snapshot.activeConversationId);
  const showGoToEnd =
    !follow.atBottom &&
    activeConversation !== null &&
    activeConversation.messages.length > 0;

  // Guarda de UI de la barra: con una escritura en curso (`busy`) o un turno
  // en vuelo, renombrar/borrar se deshabilitan (el runtime los protege igual).
  const managing =
    route !== null && (routeSnapshot?.busy === true || turnActive);

  // T3 · fase 3 — el campo crece con el texto (hasta el 40 % de la ventana).
  useLayoutEffect(() => {
    const element = composerRef.current;
    if (element === null) return;
    element.style.height = "auto";
    const { height, scrolls } = composerHeight(
      element.scrollHeight,
      composerMaxHeight(window.innerHeight),
    );
    element.style.height = `${height}px`;
    element.style.overflowY = scrolls ? "auto" : "hidden";
  }, [draft.text, snapshot.activeConversationId]);

  // Se entra en el chat para escribir: el cuadro ya tiene el foco (T6, fase 5).
  useEffect(() => {
    if (!experimentalRoute) composerRef.current?.focus({ preventScroll: true });
  }, [experimentalRoute]);

  // T3b · Ctrl+N: nueva conversación desde cualquier punto del chat (lo mismo
  // que el botón). `preventDefault` evita el atajo del WebView (abrir otra
  // ventana). Se lee la última versión de la acción.
  const createRef = useRef(startNew);
  createRef.current = startNew;
  useEffect(() => {
    const onKey = (event: globalThis.KeyboardEvent): void => {
      if (!(event.ctrlKey || event.metaKey) || event.shiftKey || event.altKey) return;
      if (event.key.toLowerCase() !== "n") return;
      event.preventDefault();
      createRef.current();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const runningProfileId = supervisor.status?.profileId ?? null;
  // T3b · D4: versión del motor, solo en Avanzado.
  const engineVersion = models.current?.engineVersion ?? null;
  /** Un fallo al cargar dice más que «no hay motor»; y mientras se carga, el
   *  propio cuadro lo cuenta. */
  const engineNotice =
    routeGate !== null || engineComing || models.failure !== null || room.holding || unreadable
      ? null
      : deriveEngineNotice(view.status, experimentalRoute, i18n);
  const headerLabel = switchLabel ?? (technical ? view.label : routeGate?.label ?? view.label);
  const headerVariant = switching ? "info" : WORKSPACE_STATUS_VARIANT[view.status];
  const engineLabel =
    chip.engineName === null
      ? null
      : engineVersion !== null
        ? `${chip.engineName} ${engineVersion}`
        : chip.engineName;
  /** El estado del motor se ve una sola vez: con «Detalles» abierto, allí. */
  const statusInDetails = technical && detailsOpen;
  const welcome =
    isNew ||
    (activeConversation !== null &&
      activeConversation.messages.length === 0 &&
      recoveryForActive.length === 0);
  const usage =
    activeConversation === null
      ? null
      : contextUsage(activeConversation.messages, view.contextTokens);
  /** Resume la conversación; `null` = ahora no se puede, o no hay nada que resumir. */
  const compactable =
    protectedRoute !== null &&
    activeConversation !== null &&
    view.canChat &&
    view.contextTokens !== null &&
    !turnActive &&
    !elsewhere &&
    compaction.running === null &&
    canCompact(activeConversation.messages.length, cut)
      ? () => compaction.start(activeConversation.id)
      : null;
  const cutNote =
    cut === null || activeConversation === null ? null : cut.summary === null ? (
      <p className="law-chat__cut" role="note">
        <span>{t.contextCut(numberFormat(language).format(cut.hidden), cut.exact)}</span>
      </p>
    ) : (
      <SummaryNote
        key={cut.summary.messageId}
        summary={cut.summary}
        hidden={cut.hidden}
        onRemove={
          turnActive || compaction.running !== null
            ? null
            : () => compaction.remove(activeConversation.id, cut.summary!.messageId)
        }
      />
    );
  const restartEngineKind = managed.result?.engine ?? null;
  const restartEnabled = canRestartFromChat({
    supervisorState: supervisor.status?.state ?? null,
    supervisorActive: supervisor.status?.active === true,
    engineKind: restartEngineKind,
    profileId: runningProfileId,
    turnActive,
    experimental: experimentalRoute,
  });
  const restartHint = turnActive
    ? t.restartWaitTurn
    : restartEngineKind !== null && restartEngineKind !== "basalt"
      ? t.restartFromStudio
      : t.restartNothing;

  /** Abre el menú de modelos desde un aviso. */
  const openModels = (): void => {
    askModels();
    setMenuOpen(true);
  };
  const pickSuggestion = (text: string): void => {
    setText(text);
    composerRef.current?.focus();
  };
  const blockText = room.holding || unreadable || cannotRead
    ? null
    : technical
    ? view.blockReason
    : routeGate !== null
      ? routeGate.text
      : plainBlockReason(view.status, view.canChat, i18n);

  /** Desde esta posición, lo que hay se quedará en la otra versión. */
  const editedAt =
    edited === null || activeConversation === null
      ? -1
      : activeConversation.messages.indexOf(edited);
  /** Por qué no se puede cambiar de modelo ahora; `null` si se puede. */
  const switchBlocked = turnActive || elsewhere || room.holding
    ? t.models.waitTurn
    : models.testing
      ? t.models.waitTest
      : switching
        ? t.models.changing
        : null;
  const currentProfileId = supervisor.status?.active === true ? runningProfileId : null;
  /** Lo que se puede hacer con cada mensaje (T8, fase 1c). */
  const questionProps = (
    message: ConversationDto["messages"][number],
    index: number,
    all: ConversationDto["messages"],
  ): Partial<ComponentProps<typeof MessageItem>> => {
    const question = message.role === "user" ? message : all[index - 1];
    if (protectedRoute === null || question?.role !== "user" || activeConversation === null) {
      return {};
    }
    const conversationId = activeConversation.id;
    return {
      actions: messageActions,
      questionId: question.id,
      versions: question.versions,
      answered: all[index + 1]?.role === "assistant",
      locked: managing || sending.held !== null || answerWith.item !== null,
      full: isFull,
      ready: view.canChat && !elsewhere,
      editing: index === editedAt,
      aside: editedAt >= 0 && index > editedAt,
      ...(message.role === "assistant" && modelsFor === question.id
        ? {
            modelMenu: (
              <ModelList
                profiles={models.profiles}
                settled={models.settled}
                currentId={currentProfileId}
                seeing={vision.seeing}
                blocked={switchBlocked}
                technical={technical}
                onUse={(choice) => {
                  setModelsFor(null);
                  queued.cancel();
                  answerWith.hold({ ...choice, conversationId, questionId: question.id });
                  void models.use(choice, { images: vision.wanted });
                }}
              />
            ),
          }
        : {}),
    };
  };

  // «Técnico» del panel «Detalles» (plegado): lo que antes eran los campos
  // técnicos, los avisos informativos de la ruta y la línea técnica del
  // rendimiento.
  const recovery = routeSnapshot?.route?.startupRecovery;
  const technicalDetails = (
    <TechnicalFacts
      answer={metrics}
      generation={view.generation}
      droppedEvents={snapshot.droppedEvents}
      saving={route === null ? null : (routeSnapshot?.turnConfirm?.phase ?? null)}
      recovered={recovery?.state === "done" ? recovery.reconciledCount : 0}
    />
  );

  const conversationList = (
    <ConversationSidebar
      embedded={project !== undefined}
      conversations={snapshot.conversations}
      activeId={snapshot.activeConversationId}
      nowMs={Date.now()}
      persistent={route !== null}
      managing={managing}
      busy={routeSnapshot?.busy === true}
      creatingNew={isNew}
      technical={technical}
      loading={route !== null && routeSnapshot?.conversationsLoading === true}
      loadError={route !== null ? (routeSnapshot?.conversationsError ?? null) : null}
      renamingId={renamingId}
      renameDraft={renameDraft}
      deletingId={deletingId}
      onHide={() => setChatListHidden(true)}
      onCreate={startNew}
      onSelect={selectConversation}
      onRenameDraft={setRenameDraft}
      onStartRename={(conversation) => {
        setRenamingId(conversation.id);
        setRenameDraft(conversation.title);
        setDeletingId(null);
        setActionError(null);
      }}
      onCommitRename={commitRename}
      onCancelRename={cancelRename}
      onStartDelete={(conversation) => {
        setDeletingId(conversation.id);
        setRenamingId(null);
        setRenameDraft("");
        setActionError(null);
      }}
      onCancelDelete={() => setDeletingId(null)}
      onDelete={deleteConversation}
      onSave={protectedRoute === null ? undefined : (item) => void saveToFile(item)}
      saving={file.saving}
    />
  );

  return (
    <div
      className={`law-workspace law-chat${sidebarOpen ? "" : " law-chat--no-sidebar"}${
        technical && detailsOpen ? " law-chat--details" : ""
      }${project === undefined ? "" : " law-coding"}`}
    >
      {/* Barra de conversaciones. En la rama anterior son solo de memoria;
          con ruta activa (T0.I5/T0.I6) son las ALMACENADAS en la base de la
          ruta: se cargan al iniciar y se crean, renombran y eliminan de forma
          persistente (con confirmación). */}
      {sidebarOpen &&
        (project === undefined
          ? conversationList
          : project.sidebar({
              conversations: conversationList,
              busy: managing || switching || room.holding,
              onHide: () => setChatListHidden(true),
            }))}

      <div
        className={`law-chat__main${dropActive ? " law-chat__main--drop" : ""}${
          welcome ? " law-chat__main--welcome" : ""
        }`}
        onDragOver={onDragOver}
        onDragLeave={onDragLeave}
        onDrop={onDrop}
      >
        {dropActive && (
          <div className="law-chat__drop-hint" aria-hidden="true">
            <Paperclip size={20} aria-hidden="true" />
            {protectedRoute === null ? t.dropHint : i18n.t.files.dropHint}
          </div>
        )}
        {/* T3b: cabecera única del chat (sustituye a la de la app en el
            enfoque): lista, título, Sencillo/Avanzado, tema y «Detalles». */}
        <header className="law-chat__header" aria-label={t.headerLabel}>
          {!sidebarOpen && (
            <Button
              size="sm"
              variant="ghost"
              aria-label={t.showConversations}
              title={t.showConversations}
              onClick={() => setChatListHidden(false)}
              icon={<PanelLeftOpen size={18} aria-hidden="true" />}
            />
          )}
          <h2 className="law-chat__title" title={activeConversation?.title}>
            {activeConversation?.title ?? (isNew ? t.newConversation : t.untitled)}
          </h2>
          {protectedRoute !== null && canWrite && (
            <Instructions
              key={ownKey}
              value={instructions}
              edit={drafts.of(ownKey).instructionsEdit}
              onEdit={(text) =>
                drafts.change(ownKey, (current) => ({ ...current, instructionsEdit: text }))
              }
              onSave={saveInstructions}
              started={(activeConversation?.messages.length ?? 0) > 0}
              waiting={activeConversation !== null && managing}
            />
          )}
          {/* T3 · fase 4 («menos ruido»): el estado del motor vive en el chip
              (y, en Avanzado, en «Detalles»); aquí solo queda el aviso que no
              aparece en ningún otro sitio. */}
          {cancelUncertain && (
            <div className="law-chat__status">
              <Badge variant="warning">{t.cancelUncertain}</Badge>
            </div>
          )}
          <div className="law-chat__header-actions">
            {!experimentalRoute && <ModeSelector />}
            {!experimentalRoute && <ThemeSelector compact />}
            {technical && (
              <Button
                size="sm"
                variant={detailsOpen ? "secondary" : "ghost"}
                aria-expanded={detailsOpen}
                aria-controls="law-chat-details"
                onClick={() => setChatDetailsHidden(detailsOpen)}
              >
                <PanelRight size={14} aria-hidden="true" />
                {t.details}
              </Button>
            )}
          </div>
        </header>

        {/* Avisos que importan en los dos modos (estado del motor, carga del
            modelo, fallos de la ruta, errores de acciones). */}
        <div className="law-chat__notices">
          {technical && view.detail !== null && (
            <p className="law-workspace__detail">{view.detail}</p>
          )}
          {managed.modelWatching && (
            <p className="law-workspace__detail" role="status">
              {t.modelWatch}
            </p>
          )}
          {managed.modelWatchExhausted && (
            <p className="law-workspace__detail" role="status">
              {t.modelWatchExhausted}
            </p>
          )}
          {route !== null && routeSnapshot?.turnConfirm?.phase === "failed" && !technical && (
            <p className="law-workspace__error" role="alert">
              {t.confirmFailedSimple}
            </p>
          )}
          {route !== null && routeSnapshot?.turnConfirm?.phase === "failed" && technical && (
            <p className="law-workspace__error" role="alert">
              {t.confirmFailedTechnical(
                routeSnapshot.turnConfirm.error?.code ?? t.noCode,
                routeSnapshot.turnConfirm.error?.message ?? t.noMessage,
              )}
            </p>
          )}
          {route !== null && routeSnapshot?.route?.startupRecovery.state === "running" && (
            <p className="law-workspace__detail" role="status">
              {technical ? t.recoveringTechnical : t.recoveringSimple}
            </p>
          )}
          {route !== null &&
            routeSnapshot?.route?.startupRecovery.state === "failed" &&
            !technical && (
              <p className="law-workspace__error" role="alert">
                {t.recoveryFailedSimple}
              </p>
            )}
          {route !== null && routeSnapshot?.route?.startupRecovery.state === "failed" && technical && (
            <p className="law-workspace__error" role="alert">
              {t.recoveryFailedTechnical(
                routeSnapshot.route.startupRecovery.error?.code ?? t.noCode,
                routeSnapshot.route.startupRecovery.error?.message ?? t.noMessage,
              )}
            </p>
          )}
          {actionError !== null && (
            <p className="law-workspace__error" role="alert">
              {actionError}
            </p>
          )}
          {file.path !== null && (
            <p className="law-workspace__detail" role="status">
              {t.savedAs(file.path)}
            </p>
          )}
        </div>

        {/* Conversación: columna de lectura con desplazamiento propio. */}
        <div className="law-chat__scroll" ref={follow.ref} onScroll={follow.onScroll}>
          <div className="law-chat__column">
            <section
              className="law-workspace__messages"
              aria-label={t.messagesLabel}
              aria-live="polite"
            >
              {isNew ? (
                <ChatWelcome
                  modelName={view.canChat ? chip.modelName : null}
                  kind={welcomeKind}
                />
              ) : activeConversation === null ? (
                <div className="law-workspace__messages-empty">
                  <EmptyState
                    icon={<MessagesSquare size={28} aria-hidden="true" />}
                    title={t.noActive}
                    description={t.noActiveExperimental}
                    action={
                      <Button size="sm" onClick={startNew}>
                        <Plus size={14} aria-hidden="true" />
                        {t.newConversation}
                      </Button>
                    }
                  />
                </div>
              ) : (
                <>
                  {/* T0.I4/T0.I6 — turnos interrumpidos declarados por la base
                      (la recuperación es una acción EXPLÍCITA). */}
                  {recoveryForActive.length > 0 && (
                    <div className="law-workspace__recovery" role="status">
                      <p className="law-workspace__messages-hint">
                        {technical ? t.recoveryTechnical(baseLabel) : t.recoverySimple}
                      </p>
                      {recoveryForActive.map((candidate) => (
                        <div key={candidate.messageId} className="law-workspace__recovery-item">
                          {technical && (
                            <Badge variant="warning">{candidate.status ?? t.noStatus}</Badge>
                          )}
                          <span className="law-workspace__recovery-content">
                            {candidate.content === ""
                              ? technical
                                ? t.noPersistedContent
                                : t.noSavedText
                              : candidate.content}
                          </span>
                          <Button
                            size="sm"
                            disabled={routeSnapshot !== null && routeSnapshot.busy}
                            onClick={() => recoverTurn(candidate.messageId)}
                          >
                            {t.recover}
                          </Button>
                        </div>
                      ))}
                    </div>
                  )}
                  {/* T3b: conversación nueva (sustituye a «Conversación vacía»). */}
                  {welcome && (
                    <ChatWelcome
                      modelName={view.canChat ? chip.modelName : null}
                      kind={welcomeKind}
                    />
                  )}
                  {activeConversation.messages.map((message, index, all) => (
                    <Fragment key={message.id}>
                      {cut?.hidden === index && cutNote}
                      <MessageItem
                        message={message}
                        conversationId={activeConversation.id}
                        technical={technical}
                        figures={experimentalRoute}
                        onRetry={retryTarget?.assistantId === message.id ? retry : undefined}
                        retryDisabled={
                          !view.canChat || turnActive || elsewhere || sending.held !== null
                        }
                        {...questionProps(message, index, all)}
                      />
                    </Fragment>
                  ))}
                  {cut?.hidden === activeConversation.messages.length && cutNote}
                </>
              )}
            </section>
          </div>
        </div>

        {/* Composer: fijo abajo (centrado en una conversación nueva), en la
            misma columna de lectura. */}
        <div className="law-chat__column law-chat__composer-wrap">
          {showGoToEnd && (
            <button type="button" className="law-chat__to-end" onClick={follow.goToEnd}>
              <ArrowDown size={14} aria-hidden="true" />
              {t.goToEnd}
            </button>
          )}
          <ComposerBox
            inputRef={composerRef}
            fileInputRef={fileInputRef}
            draft={draft}
            placeholder={
              experimentalRoute && activeConversation === null
                ? t.placeholderNoConversation
                : draft.calls.length > 0
                  ? i18n.t.skills.picker.placeholder(draft.calls[draft.calls.length - 1]!)
                  : apps.called !== null
                  ? i18n.t.apps.picker.placeholder(apps.called.name)
                  : view.canChat || engineComing || loadable !== null
                  ? t.placeholderReady
                  : canWrite
                    ? t.placeholderWaiting
                    : t.placeholderBlocked
            }
            writable={canWrite}
            locked={creating}
            slash={slash}
            chips={
              <>
                <SkillChips names={draft.calls} disabled={creating} onDrop={skills.drop} />
                {apps.called !== null && (
                  <AppChip name={apps.called.name} disabled={creating} onDrop={apps.drop} />
                )}
              </>
            }
            onText={setText}
            onKeyDown={onKeyDown}
            onPaste={onPaste}
            attach={{
              enabled: canAttach,
              ...(protectedRoute === null
                ? {
                    label: t.attachLabel,
                    title: t.attachTitle(formatSize(attaching.budget, language)),
                  }
                : { label: i18n.t.files.attach, title: i18n.t.files.attachTitle }),
              onFiles: addFiles,
              onRemove: attaching.remove,
              onRemoveFile: attaching.removeFile,
              progress: attaching.progress,
              conversationId: snapshot.activeConversationId,
              // T3b: la cuenta del límite, solo en modo técnico.
              budget: technical
                ? t.attachmentsBudget(
                    formatSize(attachmentsChars(draft.attachments), language),
                    formatSize(attaching.budget, language),
                  )
                : null,
            }}
            notices={
              <>
                {edited !== null && (
                  <div className="law-chat__notice law-chat__notice--editing" role="note">
                    <Pencil size={16} className="law-chat__notice-icon" aria-hidden="true" />
                    <span>{t.versions.editing}</span>
                    <Button size="sm" onClick={stopEditing}>
                      {i18n.t.common.cancel}
                    </Button>
                  </div>
                )}
                {answerWith.item !== null && (
                  <div className="law-chat__notice" role="status">
                    <span>{t.versions.waiting(answerWith.item.model)}</span>
                    <Button size="sm" onClick={answerWith.drop}>
                      {i18n.t.common.cancel}
                    </Button>
                  </div>
                )}
                {project !== undefined && project.problem !== null && (
                  <div className="law-chat__notice law-chat__notice--failed" role="alert">
                    <span>
                      {uiText(project.problem, i18n)} {i18n.t.coding.unreadable}
                    </span>
                    <span className="law-chat__notice-actions">
                      <Button size="sm" onClick={project.retry}>
                        {i18n.t.coding.tryAgain}
                      </Button>
                    </span>
                  </div>
                )}
                {cannotRead && !switching && !unreadable && (
                  <div className="law-chat__notice" role="note">
                    <span>
                      {engineView.tools === false
                        ? i18n.t.coding.noTools
                        : i18n.t.coding.unknownTools}
                    </span>
                    <span className="law-chat__notice-actions">
                      <Button size="sm" onClick={openModels}>
                        {i18n.t.coding.chooseModel}
                      </Button>
                    </span>
                  </div>
                )}
                {room.notices}
                {waitingAway !== null && (
                  <div className="law-chat__notice" role="status">
                    <span>{waitingAway.text}</span>
                    <span className="law-chat__notice-actions">
                      <Button size="sm" onClick={waitingAway.go}>
                        {i18n.t.apps.goAnswer}
                      </Button>
                    </span>
                  </div>
                )}
                {elsewhere && waitingAway === null && (
                  <div className="law-chat__notice" role="status">
                    <span>
                      {project === undefined ? t.busyInCoding : t.busyInChat}
                    </span>
                  </div>
                )}
                {models.failure !== null && !switching && toLoad === null && !room.holding && (
                  <LoadFailure
                    failure={models.failure}
                    technical={technical}
                    onUse={(choice) => void models.use(choice, { images: vision.wanted })}
                    onChoose={openModels}
                    onDismiss={models.dismiss}
                  />
                )}
                {restartEngineKind === "llama-cpp" && !switching && <VersionNotice />}
                {engineNotice !== null && unloaded && (
                  <YourEngine
                    profile={loadable === null ? null : models.suggested}
                    others={models.profiles.length > 1}
                    usualMs={loadable === null ? null : expectedStart(loadable.profileId)}
                    onStart={() =>
                      loadable !== null && void models.use(loadable, { images: vision.wanted })
                    }
                    onChoose={openModels}
                  />
                )}
                {engineNotice !== null && !unloaded && (
                  <div className="law-chat__notice" role="note">
                    <Power size={16} className="law-chat__notice-icon" aria-hidden="true" />
                    <span>{engineNotice.text}</span>
                    {engineNotice.actions.length > 0 && (
                      <span className="law-chat__notice-actions">
                        {engineNotice.actions.includes("start") && (
                          <Button size="sm" onClick={() => navigate("start")}>
                            {t.start}
                          </Button>
                        )}
                        {engineNotice.actions.includes("engine") && (
                          <Button size="sm" onClick={() => navigate("engine-studio")}>
                            {i18n.t.nav["engine-studio"]}
                          </Button>
                        )}
                      </span>
                    )}
                  </div>
                )}
                {!turnActive && vision.notice(queued.waiting)}
                {filesTooLong && !turnActive && (
                  <div className="law-chat__notice" role="note">
                    <span>{i18n.t.files.noTools}</span>
                    <span className="law-chat__notice-actions">
                      <Button size="sm" onClick={openModels}>
                        {i18n.t.files.otherModel}
                      </Button>
                    </span>
                  </div>
                )}
                {thoughtAnyway && !turnActive && (
                  <div className="law-chat__notice" role="note">
                    <span>{t.effort.ignored}</span>
                  </div>
                )}
                {(isFull ||
                  (activeConversation !== null &&
                    contextIsFull(activeConversation.messages) &&
                    view.canChat &&
                    !turnActive)) && (
                  <div className="law-chat__notice" role="note">
                    <span>
                      {isFull
                        ? t.conversationFull(
                            numberFormat(language).format(MAX_CONVERSATION_MESSAGES),
                          )
                        : t.contextFullNotice}
                    </span>
                    <span className="law-chat__notice-actions">
                      {!isFull && compactable !== null && (
                        <Button size="sm" onClick={compactable}>
                          {t.compact.run}
                        </Button>
                      )}
                      <Button size="sm" onClick={startNew}>
                        {t.newConversation}
                      </Button>
                    </span>
                  </div>
                )}
                {compaction.running !== null && (
                  <div className="law-chat__notice" role="status">
                    <LoaderCircle size={16} className="law-steps__spin" aria-hidden="true" />
                    <span>{compaction.running.text}</span>
                    <Button size="sm" onClick={compaction.stop}>
                      {i18n.t.common.cancel}
                    </Button>
                  </div>
                )}
                {compaction.error !== null && (
                  <p className="law-workspace__error" role="alert">
                    {t.compact.failed(compaction.error)}
                  </p>
                )}
                {blockText !== null && !engineComing && loadable === null && (
                  <p className="law-workspace__block">{blockText}</p>
                )}
                {experimentalRoute && view.canChat && activeConversation === null && (
                  <p className="law-workspace__block">{t.readyNoConversation}</p>
                )}
                {draft.error !== null && (
                  <p className="law-workspace__error" role="alert">
                    {draft.error}
                  </p>
                )}
                {messageTooLong && (
                  <p className="law-workspace__error" role="alert">
                    {t.tooLong(numberFormat(language).format(MAX_MESSAGE_CHARS))}
                  </p>
                )}
              </>
            }
            status={{
              variant:
                switching || memory.recalling ? "info" : COMPOSER_CONTEXT_VARIANT[composerContext.kind],
              label: waitingHere
                ? i18n.t.apps.waiting
                : (switchLabel ??
                  (memory.recalling ? t.recalling : null) ??
                  (technical
                    ? composerContext.label
                    : plainComposerLabel(composerContext.kind, i18n))),
              // En Sencillo el sitio es para el modelo; el motor se lee en su menú.
              engine: technical ? engineLabel : protectedRoute === null ? chip.engineName : null,
              model:
                view.chatModels.length > 1
                  ? null
                  : engineComing
                    ? (models.pending?.model ?? models.current?.model ?? null)
                    : chip.modelName,
              detail:
                usualMs !== null
                  ? t.models.usually(formatElapsed(Math.round(usualMs / 1_000) * 1_000, i18n))
                  : technical
                    ? composerContext.detail
                    : null,
            }}
            loading={
              engineComing
                ? {
                    // No llega al final: lo que suele tardar no es una promesa.
                    fraction: usualMs === null ? null : Math.min(elapsedMs / usualMs, 0.95),
                  }
                : null
            }
            menu={
              <EngineChipMenu
                statusLabel={statusInDetails ? null : headerLabel}
                statusVariant={headerVariant}
                turnLabel={turnActive ? turnBadgeLabel(technical, i18n) : null}
                onRefresh={refreshAll}
                open={menuOpen}
                onOpenChange={setMenuOpen}
                models={
                  experimentalRoute
                    ? null
                    : {
                        onOpen: askModels,
                        onAdd: () => navigate("model-studio"),
                        onOpenEngineStudio: () => navigate("engine-studio"),
                        // Contestando, lo que toca es «Detener».
                        onStop:
                          view.status === "noEngine" || turnActive || elsewhere || switching
                            ? null
                            : () => void supervisor.command("stop", ""),
                        list: (close) => (
                          <ModelList
                            profiles={models.profiles}
                            settled={models.settled}
                            currentId={currentProfileId}
                            seeing={vision.seeing}
                            blocked={switchBlocked}
                            technical={technical}
                            onUse={(choice) => {
                              close();
                              composerRef.current?.focus();
                              void models.use(choice, { images: vision.wanted });
                            }}
                          />
                        ),
                      }
                }
              />
            }
            tools={
              <>
                {view.canChat && (
                  <ThinkingMenu
                    thinking={thinking}
                    started={(activeConversation?.messages.length ?? 0) > 0}
                  />
                )}
                {protectedRoute !== null && canWrite && (
                  <SkillsMenu
                    picker={skills}
                    projectId={project?.id ?? null}
                    canLoad={engineView.canChat ? engineView.tools === true : null}
                    untested={engineView.canChat && managed.result?.engine === "basalt"}
                    onManage={toSkills}
                    onUsed={() => composerRef.current?.focus()}
                  />
                )}
                {protectedRoute !== null && canWrite && (
                  <AppsMenu
                    picker={apps}
                    inProject={project !== undefined}
                    canUse={engineView.canChat ? engineView.tools === true : null}
                    unknown={engineView.canChat && engineView.tools !== false && engineView.tools !== true}
                    contextTokens={engineView.canChat ? engineView.contextTokens : null}
                    onManage={toApps}
                    onUsed={() => composerRef.current?.focus()}
                  />
                )}
                {project !== undefined && !unreadable && canWrite && <PowersMenu />}
                {view.chatModels.length > 1 && (
                  // Varios modelos listos: selector real. La aplicación no elige
                  // por el usuario; sin elección el chat sigue bloqueado.
                  <select
                    className="law-workspace__model-select"
                    name="Modelo"
                    aria-label={t.model}
                    value={selectedModelId ?? ""}
                    onChange={(event) =>
                      setSelectedModel(event.target.value === "" ? null : event.target.value)
                    }
                  >
                    <option value="">{t.chooseModel}</option>
                    {view.chatModels.map((model) => (
                      <option key={model.id} value={model.id}>
                        {model.id}
                      </option>
                    ))}
                  </select>
                )}
              </>
            }
            canSend={canSend || canQueue}
            sendLabel={
              canQueue && loadable !== null
                ? t.models.loadAndSendLabel(loadable.model)
                : t.send
            }
            onSend={onSend}
            stop={
              turnActive
                ? {
                    label: technical ? t.stopTechnical : t.stop,
                    run: () => controller.cancelActive(),
                  }
                : queued.waiting
                  ? { label: t.models.cancelQueued, waiting: true, run: queued.cancel }
                  : null
            }
            paused={turnActive && activeAssistant?.permission != null}
          />
          {welcome && (
            <ChatSuggestions
              kind={welcomeKind}
              disabled={experimentalRoute ? !view.canChat : !canWrite || creating}
              onPick={pickSuggestion}
              onAttach={
                protectedRoute === null || project !== undefined
                  ? undefined
                  : () => fileInputRef.current?.click()
              }
            />
          )}
          <p
            className="law-workspace__composer-hint"
            role={creating || queued.waiting ? "status" : undefined}
          >
            {creating
              ? t.creating
              : queued.waiting
                ? view.canChat && filesPending
                  ? i18n.t.files.waiting
                  : vision.opening || isOnItsWay(sight)
                    ? i18n.t.files.picture.queued
                    : t.models.queued
                : engineComing
                  ? vision.opening
                    ? i18n.t.files.picture.opening
                    : t.models.sendWhenReady
                  : loadable !== null
                    ? t.models.loadAndSend(loadable.model)
                    : experimentalRoute
                      ? t.hintExperimental
                      : technical
                        ? t.hintTechnical
                        : t.hintSimple}
          </p>
        </div>
      </div>

      {/* T3b: «Detalles» como panel lateral derecho (Avanzado y ventana
          experimental), recordado entre sesiones. */}
      {technical && detailsOpen && (
        <DetailsPanel
          statusLabel={headerLabel}
          statusVariant={headerVariant}
          engineLabel={engineLabel}
          profileLabel={experimentalRoute ? t.profileTest : t.profileLaunched}
          profileId={view.profileId}
          contextTokens={view.contextTokens}
          restart={
            experimentalRoute
              ? null
              : {
                  enabled: restartEnabled,
                  hint: restartEnabled ? null : restartHint,
                  run: () =>
                    runningProfileId === null
                      ? Promise.resolve()
                      : supervisor.command("restart", runningProfileId),
                }
          }
          onOpenEngineStudio={experimentalRoute ? null : () => navigate("engine-studio")}
          lastResponse={metrics}
          // La ventana experimental las sigue enseñando bajo cada respuesta.
          past={
            experimentalRoute || activeConversation === null
              ? []
              : pastResponses(activeConversation.messages)
          }
          usage={usage}
          memory={memory.about}
          compact={
            protectedRoute === null || activeConversation === null
              ? null
              : { run: compactable, running: compaction.running !== null }
          }
          technical={technicalDetails}
        />
      )}
    </div>
  );
}
