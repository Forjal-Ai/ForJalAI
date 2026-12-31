# BASALT_CAPABILITIES — Capacidades verificadas de Basalt 0.5.7 (Fase 2.1)

Documento de referencia para el adaptador y el gestor de procesos. **Solo contiene
capacidades confirmadas contra la instalación local de Basalt 0.5.7**; lo que no pudo
verificarse aparece al final como «no disponible» o «sin verificar». Ningún parámetro
se implementa basándose en suposiciones ni en versiones distintas.

> **Revisión T1.6 (Basalt 0.7.2):** las capacidades de este documento se revisaron
> contra la documentación EMPAQUETADA en la instalación de Basalt 0.7.2 (solo lectura).
> Lo que cambió y cómo se ajustó está en la sección final
> «Revisión de los límites para Basalt 0.7.2 (T1.6)» y en la decisión 70 de
> `docs/ARCHITECTURE.md`. El cuerpo de este documento queda como histórico de 0.5.7.

## Origen de la información

| Fuente | Cómo se consultó | Verificable en |
|---|---|---|
| Ayuda del ejecutable instalado | `bin\basalt.exe --help` (salida de ayuda; no arranca servidor ni carga modelos) y `bin\basalt.exe --gpu-plan` (imprime la elección de GPU como JSON y sale, sin modelo) | Instalación `Engine\basalt-v0.5.7-windows-x64\` |
| Documentación empaquetada con el propio paquete 0.5.7 | Lectura de `docs/configuration/index.md`, `docs/configuration/gpus.md`, `docs/running.md`, `docs/changelog/0.5.7.md` | Mismo paquete, versión exacta |
| Código fuente del servidor empaquetado (solo lectura) | `serve/server.py` (manejo de Ctrl+C/SIGTERM), `serve/engine/process.py` | Mismo paquete |
| Instancia de desarrollo en ejecución (solo lectura) | Línea de comandos real de los procesos `basalt serve` / `python -m serve.server` / `basalt --serve` del equipo de desarrollo | Solo captura de forma de arranque; nunca se detuvo ni modificó |

**Regla:** las rutas del equipo de desarrollo (`%USERPROFILE%\IA-Local\01-Modelos\Basalt\...`)
son solo referencias de esta comprobación; el producto registra rutas aportadas por el
usuario y nunca las da por supuestas.

## Arranque

Sintaxis confirmada por `--help` de la versión instalada:

```
basalt.exe serve MODEL.basalt [--python PY] [opciones-de-servidor y flags-de-motor]
basalt.exe serve --config FILE [--python PY] [opciones...]
```

- `serve` lanza el servidor Python (`python -m serve.server`) usando `bin\basalt.exe` como motor.
- `--python PY`: intérprete Python a usar. El valor por defecto es `.venv/bin/python`
  («en el árbol de fuentes») y si no existe, `python3`. **En el paquete Windows con
  `.venv\Scripts\python.exe` ese por defecto no existe**, así que la app siempre debe
  pasar `--python` explícito detectado junto a la instalación (autodetección:
  `<dir-del-exe>\..\.venv\Scripts\python.exe`). Confirmado por la línea de comandos real
  de la instancia de desarrollo, que pasa ese `--python`.
- El modelo puede ir como argumento posicional (`serve MODEL.basalt`) o vía `--config`;
  `--model`/`--alias` **no** se combinan con `--config`.
- Árbol de procesos real observado: `basalt.exe serve` → `python.exe -m serve.server`
  (hijo) → `basalt.exe --serve` (motor, hijo del servidor). El gestor debe contener el
  árbol completo (Job Object), no solo el proceso directo.

## Configuración por JSON

Formato confirmado (config **versión 2**):

```json
{ "version": 2,
  "models": [{ "model": "model.basalt", "kv": "int8" }],
  "engine": { "resident-experts": true },
  "server": { "port": 8080 } }
```

- Claves = nombres de flag sin guiones iniciales; booleanos = `true`; opciones
  repetibles toman lista; rutas `model` relativas al archivo.
- Precedencia: línea de comandos → archivo → valores por defecto. Un bloque malo o un
  nombre desconocido **aborta el arranque**.
- `api-key` no puede ir en archivo (solo línea de comandos).
- La app usa **argumentos separados** (API nativa de procesos), no un JSON propio
  generado, para no escribir nunca en configuraciones externas. El formato JSON queda
  documentado por si el adaptador lo necesita más adelante.

## Selección de modelo

- `model` (entrada de modelo): ruta al archivo `.basalt` (obligatoria). Peso verificado:
  el archivo contiene pesos, tokenizador, plantilla de chat, drafter y muestreo por defecto.
- `alias`: nombre que reporta la API; por defecto el del archivo.

## Contexto

| Parámetro | Valores | Por defecto | Confirmado por |
|---|---|---|---|
| `--max-context N` | tokens (capacidad KV/estado) | 8192 | `--help` + docs |
| `--parallel N` (server) / `--batch/--slots N` (motor) | 1..8 solicitudes simultáneas; el contexto se comparte (cada slot recibe `max-context / N` salvo `--slot-full-context`) | 1 | `--help` + docs |

## GPUs

| Parámetro | Valores | Por defecto |
|---|---|---|
| `--gpu A,B,..` o `all` | números como `nvidia-smi` (primer número = tarjeta principal; `all` = todas las visibles en orden) | GPU 0 sola (con un aviso si hay más tarjetas) |
| `--gpu-mode MODE` | `peer` (la principal ejecuta todas las capas; las demás ayudan), `split` (capas divididas), `tensor` (**reservado: rechazado por todos los modelos en 0.5.7**) | ninguno; **obligatorio con 2+ tarjetas**, error con 1 |
| `--gpu-share A,B,..` | un número positivo por tarjeta, en el orden de `--gpu` (p. ej. `3,1`) | lo decide el modo |
| `--peer-reserve-mib N` | MiB de VRAM que la tarjeta peer deja libres | 600 |
| `--gpu-plan` | **descubrimiento seguro**: imprime la elección de GPU como una línea JSON (tarjetas visibles, modo, shares, avisos) y sale, sin cargar modelo | — |

Errores confirmados de la 0.5.7: `gpu` con lista sin `gpu-mode`, `gpu: auto` y valores
antiguos están eliminados y abortan el arranque. Un modo que el modelo no soporta se
rechaza antes de cargar, nombrando los modos válidos.

**Límites por modelo (documentados, no verificables sin cargar el modelo):** Flash-Next
peer hasta 4 tarjetas y split hasta 8; DeepSeek/Hy4-flash solo peer; Qwen3.8-27B e
Inkling 2 Mini peer y split en 2 tarjetas. La app no puede comprobar esta matriz sin
cargar el modelo: lo delega a la validación del propio motor al arrancar.

## KV Cache

`--kv` (motor). Valores confirmados en la ayuda instalada: `fp16`, `int8`, `q4_0`
(Hadamard), `k8v4` (K int8 + V Q4_0), `fp8`, `nvfp4`. **Cada modelo acepta solo un
subconjunto** (documentado; p. ej. Flash-Next: fp16/int8/q4_0/k8v4; DeepSeek: fp8/fp16).
`q4_0` y `k8v4` no son compatibles con `--kv-resident`.

| Parámetro | Valores | Por defecto |
|---|---|---|
| `--kv-resident N` | celdas de KV en VRAM (Flash-Next: mínimo 20480) o 0 | 0 |

## Reservas de memoria

| Parámetro | Valores | Por defecto | Notas |
|---|---|---|---|
| `--vram-reserve-mib N` | MiB libres en la GPU principal | 700 | **Mínimo 256 en Windows** (por debajo se rechaza) |
| `--ram-reserve-mib N` | MiB de RAM libres para el resto del sistema | 2048 | `0` apaga el guard |
| `--resident-budget-gib N` | GiB máximos de expertos en RAM | auto | Un presupuesto por debajo del suelo de RAM se rechaza nombrando el máximo seguro |
| `--expert-cache N|auto` | blobs de expertos en VRAM | auto | Una cifra exacta nunca se recorta: se rechaza el arranque si no cabe |
| `--resident-experts` | switch | on con perfil | Solo Flash-Next |

Suelos documentados (running.md): `--vram-reserve-mib < 256` rechazado en Windows; el
guard de RAM mantiene la reserva durante el servicio.

## Puerto y dirección de escucha

| Parámetro | Valores | Por defecto |
|---|---|---|
| `--host` | dirección; `0.0.0.0` sirve a la red | `127.0.0.1` |
| `--port N` | TCP | 8080 |

La app fija `--host 127.0.0.1` siempre (loopback solo); no expone la red.

## Cierre

- **No existe endpoint HTTP de apagado** (buscado en `serve/`: no hay `/shutdown`).
- Apagado ordenado: **Ctrl+C (SIGINT)**; SIGTERM toma la misma ruta. El servidor imprime
  `[server] stopping (Ctrl+C again to force)` y hace `QUIT` al motor de forma ordenada.
- En Windows, la app no comparte consola con el hijo: se lanza con consola propia
  (oculta) y se envía `CTRL_C_EVENT` a ese grupo de consola (AttachConsole +
  GenerateConsoleCtrlEvent,-handler propio neutralizado), que es la ruta Ctrl+C del
  servidor. Terminación forzada: `TerminateProcess` solo sobre procesos propios, más el
  Job Object con `KILL_ON_JOB_CLOSE` como red de contención del árbol.

## Descubrimiento del entorno

`--gpu-plan` (verificado en la instalación local; sale sin cargar modelo):

```json
{"devices":"0","cards":[{"visible":0,"token":"0","smi":0,"name":"RTX 5060 Ti"}],
 "mode":"","shares":[],"notes":[],"warning":"GPU 1 (RTX 5060 Ti) unused; ...","error":""}
```

## Capacidades NO disponibles o sin verificar en esta fase

- **`gpu-mode tensor`**: reservado, rechazado por todos los modelos en 0.5.7 → la app no
  lo ofrece.
- **`idle-sleep`**: Linux-only declarado → no utilizable en Windows.
- **Lista de modos válidos por modelo concreto**: requiere cargar el modelo → la app no
  la muestra como verificada; el arranque del motor es el validador.
- **Telemetría NVML (VRAM/utilización) para el preflight**: fuera de alcance en 2.1 →
  cualquier comprobación de VRAM se muestra como «no disponible», nunca como positiva.
- **Parámetros de muestreo (`temperature`, `top-p`…) y de visión/drafting**: confirmados
  por la ayuda pero fuera del conjunto de configuración que la app gestiona en 2.1.
- **Combina `--config` con modelos**: soportado por el motor, pero la app no lo usa
  (argumentos separados; nunca escribe JSON externos).

## Revisión de los límites para Basalt 0.7.2 (T1.6)

Revisión hecha **de solo lectura** contra la documentación empaquetada en la
instalación de Basalt 0.7.2 (`README.md`, `docs/configuration/index.md`,
`docs/configuration/gpus.md`, `docs/running.md`, `docs/models/index.md`,
`docs/models/models.json` y `docs/changelog/*`). **No se ejecutó ningún binario**
(prohibido por la tarea: ni `--help` ni `--gpu-plan`). Lo que cambió respecto de
0.5.7 se ajusta en `src-tauri/src/engines/config.rs` con su evidencia; lo que no se
pudo verificar se declara, sin inventar.

### Cambios con evidencia (ajustados en la app)

| Tema | 0.5.7 (este documento) | 0.7.2 (documentación empaquetada) | Ajuste en la app |
|---|---|---|---|
| Solicitudes simultáneas | `--parallel N`, 1..8 | `--parallel` RETIRADO en 0.7.0; el flag es `--max-running N`, 1..64, valor por defecto 1 en todos los modelos (`docs/changelog/0.7.0.md`, `docs/changelog/0.7.2.md`, `docs/configuration/index.md` §Slots, `docs/running.md` §Concurrent requests) | El campo del perfil conserva el nombre histórico `parallel` (esquema persistido compatible) pero `build_args` emite `--max-running` y `validate` usa 1..=64 |
| Contexto completo por slot | `--slot-full-context` disponible | RETIRADO en 0.6.0: «`--slot-full-context` and the per-slot split are gone … Slots take their context from a shared KV pool» (`docs/changelog/0.6.0.md`) | El campo es histórico (no se emite); si está activo, `validate` lo declara con aviso |
| `--vram-reserve-mib` bajo el suelo | «por debajo de 256 en Windows se rechaza» | Un valor por debajo del suelo (256 MiB Windows/WSL2, 128 Linux) se **eleva** al suelo al arrancar y el registro lo dice (`docs/running.md` §Memory floors; `docs/configuration/index.md` §Expert cache and memory) | `validate` lo declara como AVISO (`vramReserveBelowFloor`), no como error |
| `--peer-reserve-mib` | «el motor acepta cualquier número positivo» (suelo 128 elegido por la app) | «`peer-reserve-mib` (default 600 MiB, at least 128)» (`docs/configuration/gpus.md` §Two 16 GB cards) | El suelo de 128 se mantiene como error; ahora está documentado |
| `--kv` con `--kv-resident` | `q4_0` y `k8v4` incompatibles (verificado en 0.5.7) | `k8v4` documentado como incompatible (`docs/configuration/index.md`: «`k8v4` does not run with `kv-resident`»); `q4_0` NO se documenta en 0.7.x ni se desmiente | Se conservan ambos rechazos; la evidencia de `q4_0` queda declarada como la de 0.5.7 |
| `--max-context` suelo | 1024 (verificado en 0.5.7) | Mínimo explícito 1.024 para DeepSeek y ERNIE (`docs/models/index.md`: «1,024 to 1,048,576»); los demás modelos no documentan suelo | Se mantiene el suelo conservador de 1024 (declarado) |
| `gpu-mode tensor` | reservado, rechazado por todos los modelos | El nombre sigue reservado: «The name is reserved; no model runs it» (`docs/configuration/gpus.md` §Modes) | Sin cambio: la app no lo ofrece |

### Nuevas opciones de 0.7.x NO incorporadas al perfil (declaradas, no inventadas)

- `--kv k8v5` (experimental; «`k8v5` keeps every cell on one card»,
  `docs/configuration/index.md`): la app no lo ofrece todavía ( experimental y sin
  medir en Qwen4-35B-A3B: «accepted and not measured», `docs/models/index.md`).
- `gpu-mode pool` (solo servidor: una réplica por tarjeta,
  `docs/configuration/gpus.md` §Request pooling): no se incorpora al perfil en T1.6.
- `--no-kv-pool`, `--resident-budget-gib`, `--drafter`, `--spec`, `--ple-io`,
  `--vision`, etc.: opciones documentadas de 0.7.x fuera del conjunto que la app
  gestiona; se añadirían con su propia evidencia y justificación.

### Límites que NO pudieron verificarse contra 0.7.2 (declarados)

- La versión de SO del equipo y los suelos de RAM: la documentación 0.7.2 no fija
  cifras de RAM («enough system RAM», README), así que el manifiesto no las lleva
  (regla de T1.4A vigente).
- La equivalencia entre el índice NVML del sondeo de la app y la numeración
  `nvidia-smi` que usa `--gpu`: la documentación dice «numbered as `nvidia-smi`
  numbers them» (`docs/configuration/gpus.md`) y el sondeo reporta el índice NVML;
  la equivalencia de orden se declara como supuesto (no verificable sin ejecutar).
