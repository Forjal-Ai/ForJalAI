/**
 * ¿Cuánta RAM usa ForJalAI en reposo? (T12). Con la app abierta y sin tocarla, en
 * Windows:
 *
 *     npm run idle-memory
 *
 * Suma la memoria propia de la app y la de los procesos que pintan su ventana
 * (WebView2). La del motor no cuenta: esa es del modelo. Cinco lecturas en diez
 * segundos, y vale la mediana. Si pasa del tope acaba con error, para que se
 * note cuando un cambio engorda la app. Solo lee.
 */
import { execFileSync } from "node:child_process";
import { setTimeout as sleep } from "node:timers/promises";

const LIMIT_MB = 250;
// Instalado, y en desarrollo.
const APPS = ["ForJalAI.exe", "forjalai.exe"];
const WINDOW = "msedgewebview2.exe";
const READINGS = 5;

/** Todos los procesos, con su padre y la memoria que no comparten. */
function processes() {
  const query = `
    $memory = @{}; Get-CimInstance Win32_PerfRawData_PerfProc_Process | ForEach-Object { $memory[[int]$_.IDProcess] = $_.WorkingSetPrivate }
    Get-CimInstance Win32_Process | ForEach-Object { [pscustomobject]@{ id = [int]$_.ProcessId; parent = [int]$_.ParentProcessId; name = $_.Name; bytes = [int64]$memory[[int]$_.ProcessId] } } | ConvertTo-Json -Compress`;
  const output = execFileSync("powershell", ["-NoProfile", "-Command", query], { encoding: "utf8", windowsHide: true });
  return JSON.parse(output);
}

/** MB de la app y de su ventana, o `null` si no está abierta. */
function reading() {
  const all = processes();
  const apps = all.filter(({ name }) => APPS.includes(name));
  if (apps.length === 0) return null;
  if (apps.length > 1) throw new Error("Hay más de un ForJalAI abierto: deja solo uno.");
  const own = new Set([apps[0].id]);
  for (let before = 0; before !== own.size; ) {
    before = own.size;
    for (const { id, parent, name } of all) if (name === WINDOW && own.has(parent)) own.add(id);
  }
  return all.filter(({ id }) => own.has(id)).reduce((sum, { bytes }) => sum + bytes, 0) / 1024 ** 2;
}

const readings = [];
for (let turn = 0; turn < READINGS; turn += 1) {
  if (turn > 0) await sleep(2_000);
  const now = reading();
  if (now === null) {
    console.error("ForJalAI no está abierto.");
    process.exit(2);
  }
  readings.push(now);
}
const median = readings.sort((a, b) => a - b)[Math.floor(READINGS / 2)];
console.log(`ForJalAI usa ${median.toFixed(0)} MB (tope: ${LIMIT_MB}).`);
if (median > LIMIT_MB) {
  console.error("Pasa del tope: mira qué ha engordado antes de darlo por bueno.");
  process.exit(1);
}
