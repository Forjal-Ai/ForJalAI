/**
 * Límites de la búsqueda de modelos que se muestran ANTES de tener un
 * inventario (Ajustes → Almacenamiento). Son los de Rust
 * (`guided::MODEL_SCAN_LIMITS`); una prueba los compara con el golden real
 * del inventario para que no se separen.
 */
import type { ModelScanLimitsDto } from "../../lib/modelInventory";

export const MODEL_SCAN_DEFAULT_LIMITS: ModelScanLimitsDto = {
  maxDepth: 3,
  maxDirsPerRoot: 256,
  maxEntriesPerRoot: 1024,
  maxUserFolders: 16,
  maxModels: 128,
  maxMillisPerRoot: 5000,
  maxMillisTotal: 15000,
};
