/**
 * Datos de «Licencias de terceros». El archivo lo genera `npm run licenses`
 * desde `package-lock.json` y `Cargo.lock`, más lo que el instalador lleva de
 * Microsoft; no se edita a mano.
 */
export interface ThirdPartyComponent {
  source: "npm" | "cargo" | "microsoft";
  name: string;
  version: string;
  /** Expresión de licencia tal como la declara el paquete. */
  license: string;
  repository: string | null;
  /** Solo si el paquete no trae el texto de su licencia. */
  authors?: string | null;
  /** Posiciones en `ThirdParty.texts`. */
  texts: number[];
}

export interface ThirdParty {
  /** Plataforma para la que se calcularon las crates. */
  target: string;
  /** Huella de cada lock en el momento de generar. */
  locks: { npm: string; cargo: string };
  components: ThirdPartyComponent[];
  texts: string[];
}

/** Más de medio MiB de textos: se cargan solo al pedirlos. */
export async function loadThirdParty(): Promise<ThirdParty> {
  return (await import("./thirdParty.generated.json")).default as ThirdParty;
}
