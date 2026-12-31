import {
  BarChart3,
  Boxes,
  Code2,
  Cog,
  Cpu,
  Gauge,
  MessageSquare,
  Puzzle,
  Sparkles,
  Timer,
  type LucideIcon,
} from "lucide-react";
import type { ComponentType } from "react";
import { EngineStudio } from "../features/engine-studio/EngineStudio";
import { Workspace } from "../features/workspace/Workspace";
import { Coding } from "../features/coding/Coding";
import { SkillsPage } from "../features/skills/SkillsPage";
import { StartPage } from "../features/start/StartPage";
import { SettingsPage } from "../features/settings/SettingsPage";
import { ModelStudio } from "../features/model-studio/ModelStudio";
import { SystemPage } from "../features/system/SystemPage";
import { PerformancePage } from "../features/performance/PerformancePage";
import { SpeedTestPage } from "../features/performance/SpeedTestPage";

/** Identificadores de las secciones. */
export type PageId =
  | "start"
  | "engine-studio"
  | "model-studio"
  | "system"
  | "performance"
  | "benchmark"
  | "playground"
  | "coding"
  | "skills"
  | "settings";

/**
 * Metadatos de cada sección. T3b · fase 4a: el nombre visible ya no vive
 * aquí: sale del diccionario del idioma (`t.nav[id]`).
 */
export interface PageMeta {
  id: PageId;
  icon: LucideIcon;
  /** Las páginas reciben `navigate` para llevar a otra sección. */
  component: ComponentType<{ navigate: (id: PageId) => void }>;
  /** Va al pie del menú, separada de las secciones de trabajo. */
  foot?: boolean;
}

/** En el orden del menú (T6): Empezar · Chat · Programar · Habilidades · Modelos · Motores ·
 *  Sistema · Rendimiento · Pruebas de velocidad; Ajustes, al pie. Todas se ofrecen: una
 *  sección entra aquí cuando tiene datos reales que enseñar (decisión 195). */
export const PAGES: PageMeta[] = [
  {
    id: "start",
    icon: Sparkles,
    component: ({ navigate }) => <StartPage navigate={navigate} />,
  },
  {
    id: "playground",
    icon: MessageSquare,
    component: ({ navigate }) => <Workspace navigate={navigate} />,
  },
  {
    id: "coding",
    icon: Code2,
    component: ({ navigate }) => <Coding navigate={navigate} />,
  },
  {
    id: "skills",
    icon: Puzzle,
    component: SkillsPage,
  },
  {
    id: "model-studio",
    icon: Boxes,
    component: ({ navigate }) => <ModelStudio navigate={navigate} />,
  },
  {
    id: "engine-studio",
    icon: Cpu,
    component: ({ navigate }) => <EngineStudio navigate={navigate} />,
  },
  {
    id: "system",
    icon: Gauge,
    component: ({ navigate }) => <SystemPage navigate={navigate} />,
  },
  {
    id: "performance",
    icon: Timer,
    component: PerformancePage,
  },
  {
    id: "benchmark",
    icon: BarChart3,
    component: SpeedTestPage,
  },
  {
    id: "settings",
    foot: true,
    icon: Cog,
    component: SettingsPage,
  },
];
