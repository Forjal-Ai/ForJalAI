/**
 * Las páginas del proyecto: su código y dónde donar. Las direcciones se ponen en
 * `src-tauri/project-links.json`; `null` = todavía no hay, y entonces:
 *  - `repository`: «Acerca de» dice que todavía no hay un enlace público;
 *  - `donations`: no se ve nada de donar, ni en «Acerca de» ni en «Empezar».
 *
 * Las abre Rust en el navegador (`project_links.rs`), que lee el mismo archivo:
 * desde aquí se dice cuál, y no se puede pedir otra. `download` es donde se publican las
 * versiones, en el mismo sitio que el código (T16).
 */
import { invoke } from "@tauri-apps/api/core";
import links from "../../../src-tauri/project-links.json";

export interface ProjectLinks {
  repository: string | null;
  donations: string | null;
}

export type ProjectPage = keyof ProjectLinks | "download";

export const PROJECT_LINKS: ProjectLinks = links;

export async function openProjectPage(page: ProjectPage): Promise<void> {
  await invoke("project_page_open", { page });
}
