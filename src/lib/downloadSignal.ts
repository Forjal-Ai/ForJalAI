/**
 * Aviso interno de «esta interfaz tiene una descarga de modelo en marcha».
 * Los clientes de descarga envuelven su petición con `trackDownload`; el
 * estado global (`DownloadsProvider`) escucha y consulta al backend, que es
 * quien sabe de verdad qué se descarga. Sin descargas no hay sondeo.
 */

const listeners = new Set<() => void>();
let running = 0;

function notify(): void {
  for (const listener of [...listeners]) listener();
}

export async function trackDownload<T>(work: Promise<T>): Promise<T> {
  running += 1;
  notify();
  try {
    return await work;
  } finally {
    running -= 1;
    notify();
  }
}

/** ¿Hay una petición de descarga de esta interfaz sin responder? */
export function downloadRequestsRunning(): boolean {
  return running > 0;
}

export function onDownloadRequestsChanged(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}
