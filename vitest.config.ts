import { readFileSync } from "node:fs";
import { defineConfig } from "vitest/config";

/**
 * Pruebas unitarias de la capa de estado del frontend (Fase 2.1E.3A.1).
 * Entorno jsdom: los contextos de estado se ejercitan con React real bajo
 * StrictMode y un puente IPC falso (se reemplaza `invoke` de Tauri).
 */
export default defineConfig({
  // T3b: mismas constantes que `vite.config.ts`. La versión es fija en las
  // pruebas; la licencia es la real de `package.json`.
  define: {
    __APP_VERSION__: JSON.stringify("0.0.0-test"),
    __APP_LICENSE__: JSON.stringify(
      JSON.parse(readFileSync(new URL("./package.json", import.meta.url), "utf8")).license,
    ),
  },
  // React de desarrollo: StrictMode debe duplicar los efectos de montaje
  // (semántica que las pruebas de regresión del ciclo de vida necesitan).
  resolve: {
    conditions: ["development", "browser", "import", "require"],
  },
  test: {
    environment: "jsdom",
    env: { NODE_ENV: "development" },
    include: ["src/**/*.test.{ts,tsx}"],
    // React resuelto por Vite en modo desarrollo (no externalizado): así
    // StrictMode sí duplica los efectos, que es la semántica que se prueba.
    server: {
      deps: {
        inline: ["react", "react-dom", "@testing-library/react"],
      },
    },
  },
});
