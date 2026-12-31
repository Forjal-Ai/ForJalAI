# Runbook — Ruta experimental de IPC real (T0.I3.3, endurecida en T0.I3.3-A, T0.I3.3-B, T0.I3.3-C y T0.I3.3-D; integrada en T0.I4; persistente en T0.I5)

Infraestructura **experimental** que conecta la arquitectura de
autoridad/gateway (T0.I3.1/I3.2) con el ciclo de vida real del WebView de
Tauri y expone una ruta IPC protegida
`React/TypeScript → Tauri IPC → SessionMutationGateway → InferenceManager →
SQLite` para validar el sistema desde un WebView real.

**No es producción.** Toda la superficie Rust vive en `src-tauri/src/experimental/`
gateada por la feature de construcción `experimental-ipc` (desactivada por
defecto). Sin la feature, la compilación normal y el comportamiento de
producción quedan intactos. **Con** la feature, la compilación experimental es
además un mundo aparte de producción (T0.I3.3-B): no inicializa la base real,
los perfiles, el supervisor ni los comandos de producción, y no crea la ventana
de producción. Ver las decisiones 48 (T0.I3.3), 49 (T0.I3.3-A, aislamiento
efectivo) y 50 (T0.I3.3-B, separación efectiva de compilaciones) de
`docs/ARCHITECTURE.md`.

## AI Workspace real en la ventana experimental (T0.I4)

Desde T0.I4 la ventana experimental monta el **AI Workspace real**
(`src/features/experimental/ExperimentalApp.tsx`): el chat de producción
(`src/features/workspace/`) conectado a la ruta experimental protegida, con el
panel experimental como herramienta de diagnóstico accesible desde la
navegación. La integración (decisión 53 de `docs/ARCHITECTURE.md`) consume el
contrato del gateway sin duplicar garantías:

- **Runtime de integración** (`src/lib/experimentalWorkspace.ts`): singleton de
  módulo (StrictMode-safe) que inyecta al `ConversationController` existente
  un transporte puente (admisión/cancelación por el `SessionTurnGateway`) y
  una costura aditiva de arranque de turno (`turnStartObserver`) que le
  entrega el par conversación/mensajes exacto. El estado de UI lo manda el
  controlador; el ciclo de vida del turno lo manda el backend.
- **Ciclo de vida automático del turno**: el terminal REAL observado confirma
  automáticamente la escritura terminal (el estado declarado se deriva del
  terminal —vínculo E2—; los datos viajan del agregado en memoria: parcial
  conservado, métricas reales del motor). Un fallo de confirmación se DECLARA
  (código + mensaje) y deja el mensaje recuperable.
- **El frontend no escribe progreso**: se eliminó el comando
  `experimental_message_progress`; el `TurnProgressPersister` del backend es el
  dueño único del progreso de un turno (dos escritores sin linearización eran
  una interferencia demostrada).
- **Recuperación honesta**: abandono (cero escrituras; si la base ya llevaba el
  terminal, el par se resuelve confirmado) + reconciliación con desenlace local
  declarado; los datos almacenados se preservan estructuralmente en el backend.
- **Linearización por epoch de las lecturas de historial**: cada conversación
  lleva una epoch que se eleva antes de cada mutación despachada por la
  integración (turno, confirmación, recuperación); una lectura cuyo resultado
  resuelve con una epoch elevada se descarta. Una lectura de fondo obsoleta no
  puede aplicar resultados sobre turnos posteriores (carrera demostrada con
  pruebas deterministas y corregida).
- **Cero consultas de producción**: los providers de producción que el
  Workspace consume (`engineStatus`, `supervisorStatus`, `managedEngineStatus`)
  se montan con `autoQuery={false}` en la ventana experimental: sus comandos ni
  siquiera están registrados en esta compilación. La cabecera deriva del
  estado declarado de la ruta (`deriveExperimentalEngineView`), que además
  declara el perfil de sus turnos (`turnProfileId`).
- **Gestión completa de conversaciones (T0.I5)**: listado de conversaciones
  almacenadas (`experimental_conversations_list`), carga automática del
  historial al iniciar e hidratación al seleccionar, renombrado persistente
  (`experimental_conversation_rename`) y borrado persistente con confirmación
  (`experimental_conversation_delete`): mutaciones protegidas por la autoridad
  interna (SQLite es la fuente de verdad; la memoria solo se actualiza si el
  backend confirma). Ver la sección «Modo persistente y recuperación entre
  reinicios (T0.I5)».
- **No disponible (declarado, nunca simulado)**: motor real y perfiles de
  producción (el destino es siempre el motor de pruebas local).

## Modo persistente y recuperación entre reinicios (T0.I5)

Desde T0.I5 la ruta experimental puede operar sobre un **almacenamiento
permanente** explícitamente seleccionable: el AI Workspace funciona como
sistema de conversaciones persistentes entre ejecuciones independientes de la
aplicación (cerrar, volver a abrir y continuar sin intervención técnica).

### Selección del modo (entorno de arranque, no frontend)

La base se abre con su bloqueo exclusivo ANTES de que exista documento alguno,
así que la selección la hace el entorno de arranque; el frontend jamás aporta
rutas. Variable `LAWA_EXPERIMENTAL_PERSISTENT`: activada si y sólo si vale
`1` o `true` (trim, case-insensitive); ausente o cualquier otro valor: modo
temporal actual (defecto).

| Modo | Base | Ciclo de vida de los datos |
| --- | --- | --- |
| Temporal (defecto) | `<temp>/lawa-experimental-ipc/run-<pid>-<nanos>/conversations.sqlite3` | Exclusiva por instancia: cada ejecución arranca en blanco. |
| Persistente | `<app-data>/experimental/conversations.sqlite3` (subdirectorio que Rust determina) | Estable: los datos se conservan entre ejecuciones. NUNCA se elimina automáticamente. |

Separación estricta: la base persistente no toca la base de producción
(`<app-data>/conversations.sqlite3`, en la raíz del app-data) ni la temporal
(otra raíz del sistema operativo). El estado declarado (`experimental_status`)
publica el modo (`storageMode`).

### Exclusividad entre instancias

Se REUTILIZA el sistema existente de exclusividad entre procesos
(`storage::lock`, `LockFileEx`): el bloqueo exclusivo sobre `<base>.lock` se
toma ANTES de abrir la base y lo libera el sistema si el proceso dueño muere.
Mientras una instancia viva sostiene la exclusividad, una segunda instancia
incompatible NO puede usar el mismo almacenamiento: la abre con
`storageOccupied` (sin tocar el archivo), la ruta lo declara (estado de
almacenamiento no disponible) y la UI lo exhibe con bloqueo honesto. Al morir
el proceso dueño, la siguiente instancia que arranque abre la base (los datos
siguen intactos: nada se eliminó).

**Importante (verificado en el código)**: el almacenamiento se abre UNA sola
vez por ejecución (`StorageState::open` en la construcción del runtime) y un
fallo de apertura queda declarado de forma permanente hasta la próxima
apertura («nunca se reintenta a escondidas: el usuario decide»). «Actualizar»
solo re-lee el estado declarado y el listado: NO reabre la base. Una instancia
cuya apertura fue rechazada (`storageOccupied`) NO recupera el almacenamiento
cerrando la instancia dueña: es necesario **reiniciar esa instancia**
(cerrarla y volver a lanzarla) para que abra la base ya libre.

### Recuperación automática de arranque

Al enlazar el documento legítimo (adquisición de autoridad), la ruta detecta
los mensajes asistente NO terminales de la base y los reconcilia
AUTOMÁTICAMENTE (gateway `reconcile_interrupted_turn`). La prueba de
interrupción es demostrable, no inferida: (1) la exclusividad del
almacenamiento (ningún proceso vivo más escribe) + (2) el ciclo de vida del
backend (manager virgen al enlazar). Un `requestId` nulo por sí solo NO
demuestra nada y no se mira. El desenlace declarado es `failed` +
`interrupted` + error `experimentalTurnRecoveredRestart`; NO se reenvía nada
al motor, no se inventa contenido, no se tocan terminales y no se reconcilian
inferencias activas de la ejecución actual. Es idempotente y segura ante
interrupciones del propio proceso. El estado se publica en
`experimental_status` (`startupRecovery`: `pending`/`running`/`done`/`failed`
+ recuento + error) y la UI lo exhibe tal cual. Todas las operaciones de la
ruta que tocan la base se linearizan con ella (esperan su desenlace antes de
operar): el primer listado nunca lee un estado previo a la reconciliación.
Mientras la recuperación siga `pending` (aún no disparada) o `running` NO se
considera asentada y la operación espera; si venciera el límite de seguridad
sin desenlace publicado, la operación se RECHAZA con el código tipado
`recoveryPending` y no se ejecuta (nunca se permite una operación
incompatible sobre una base no reconciliada). El recuento (`reconciledCount`)
tiene sentido también en `failed`: refleja los registros ya reconciliados
antes del rechazo declarado (un fallo no oculta el progreso de la
recuperación).

### Comandos experimentales nuevos (T0.I5)

| Comando | Tipo | Descripción |
| --- | --- | --- |
| `experimental_conversations_list` | lectura | Resúmenes almacenados (orden del store: `updatedAtMs` desc, `id` asc). Linearizado con la recuperación. |
| `experimental_conversation_rename` | mutación protegida | Renombrado persistente (autoridad interna). `conversationNotFound` si no existe. |
| `experimental_conversation_delete` | mutación protegida | Borrado persistente con sus mensajes (FK en cascada). Idempotente a nivel de fila. |

### Cómo ejecutar el modo persistente

```powershell
$env:LAWA_EXPERIMENTAL_PERSISTENT = "1"
npm.cmd run tauri -- dev --features experimental-ipc
```

Sin la variable (o con cualquier valor distinto de `1`/`true`), la app
arranca en el modo temporal de siempre. El escenario del motor de pruebas se
elige igual que siempre (`LAWA_EXPERIMENTAL_ENGINE`).

### Comprobación manual de la recuperación entre reinicios

1. **Arrancar en modo persistente** (comando de arriba, escenario `stream`
   por defecto). La cabecera declara «Ruta experimental lista» con «base
   persistente: <app-data>\experimental\conversations.sqlite3».
2. **Crear dos conversaciones** («Nueva conversación»), enviar un mensaje en
   una de ellas (turno completo: contenido + razonamiento + métricas) y
   renombrar una conversación (botón de lápiz de la fila; «Guardar»).
3. **Cerrar la aplicación** (sin guardar nada: no hay operación manual de
   guardado).
4. **Volver a abrir la app** con el mismo comando. Al iniciar: las
   conversaciones anteriores aparecen automáticamente en la barra lateral
   (títulos, contadores y el renombrado persistido); la selección cae en la
   más reciente; el historial se hidrata al seleccionar.
5. **Continuar**: enviar otro mensaje en una conversación anterior (el turno
   funciona con normalidad; la confirmación terminal automática sella la
   base).
6. **Eliminar una conversación** (papelera de la fila → «¿Eliminar …?» →
   «Sí, eliminar»): desaparece de la barra lateral y de la base. Cerrar y
   volver a abrir: la eliminación persiste.
7. **Recuperación de un turno interrumpido**: con un turno generando
   (escenario `stall`: `$env:LAWA_EXPERIMENTAL_ENGINE = "stall"`, enviar un
   mensaje y esperar los parciales), CERRAR la app de forma abrupta
   (Administrador de tareas → finalizar proceso, o cerrar la ventana). Al
   volver a abrir en modo persistente, la cabecera declara la recuperación
   («Recuperando turnos interrumpidos…» → recuento procesado) y el mensaje
   queda cerrado con desenlace `failed`/`interrupted` + error declarado,
   preservando el parcial realmente almacenado (contenido, razonamiento,
   `requestId`, modelo, perfil, métricas y fechas). NO se reenvía nada al
   motor.
8. **Exclusividad**: con una instancia en modo persistente viva, lanzar una
   segunda (`npm.cmd run tauri -- dev --features experimental-ipc` con la
   misma variable): la segunda arranca con «Almacenamiento experimental no
   disponible» (`storageOccupied`) y bloqueo honesto. Al cerrar la primera,
   la segunda NO recupera la base con «Actualizar» (el almacén no se reabre
   durante la misma ejecución: el fallo de apertura queda declarado hasta la
   próxima apertura): es necesario **reiniciar esa instancia** (cerrarla y
   volver a lanzarla) para que abra la base ya libre.

### Pruebas automáticas de T0.I5

- **Rust (9 nuevas en el módulo experimental + 1 del store; + 5 nuevas y 1
  ampliada en T0.I5-A)**: modo declarado
  en el estado; selección explícita por entorno; recuperación de arranque con
  conservación EXACTA de identificadores, secuencia (sin duplicación),
  contenido, razonamiento, `requestId`, modelo, perfil, métricas y fechas (y
  sin tocar terminales); idempotencia y seguridad ante interrupciones del
  propio proceso; no intromisión en inferencias activas de la ejecución
  actual; escritura tardía sobre un mensaje recuperado (`terminalConflict`).
  Y TRES pruebas ENTRE PROCESOS PROPIOS (auxiliar `experimental::xproc`, el
  propio binario re-ejecutándose en modo ignorado —mismo mecanismo que
  `storage::lock_xproc`— con almacenamiento de pruebas aislado, nunca un
  objeto en memoria): persistencia de conversaciones entre ejecuciones
  independientes, recuperación tras la TERMINACIÓN INESPERADA (TerminateProcess)
  del proceso dueño y exclusividad entre dos instancias sobre la misma base.

  **T0.I5-A (cierre de garantías de recuperación)**: la espera de
  linearización NO trata `pending` ni `running` como asentados y su vencimiento
  produce el rechazo tipado `recoveryPending` (pruebas deterministas de ambos
  estados, del vencimiento y de la linearización con la recuperación real; el
  límite de producción no se toca: las pruebas lo acortan); el contador de
  recuperación refleja los registros ya reconciliados cuando un fallo
  interrumpe la recuperación (fallo determinista por registro: fila asistente
  huérfana —corrupción externa que la regla del store prohíbe— rechazada
  `conversationNotFound` tras cerrar el turno recuperable anterior); y la
  prueba de persistencia entre ejecuciones se amplía a VARIAS conversaciones
  (siembra de tres en un proceso real; renombrado y borrado por la autoridad
  interna en la segunda; verificación del estado mutado —renombrado
  persistente, eliminación persistente y conservación exacta de las no
  modificadas— por un TERCER proceso real independiente).
  Suite CON feature: 625 pasan, 3 ignoradas. SIN feature: 580+2 intacta.
- **TS (15 nuevas)**: hidratación del listado al iniciar (orden del store,
  selección de la más reciente, StrictMode de lectura única), supervivencia
  de conversaciones y turnos a un reinicio sobre la misma base, renombrado y
  borrado con y sin rechazo (memoria intacta ante fallo; exclusividad frente a
  turno activo), error del listado declarado, conversación con turno
  interrumpido como candidata (no hidratada) y listado no intentado sin
  almacenamiento; en React/StrictMode: listado al iniciar, renombrado por la
  UI persistido, borrado por la UI con confirmación («No» cancela; «Sí,
  eliminar» persiste) y recuperación tras remontaje sobre la misma base.
  Suite TS: 552 pasan.

  **T0.I5-B (defecto del campo de renombrado en el WebView real)**: el campo
  de renombrado quedaba con ~18px de ancho real (competía por la misma línea
  con «Guardar»/«Cancelar» dentro de la columna lateral de 240px): el texto
  tecleado y el cursor apenas eran visibles, la selección con ratón resultaba
  imposible y el borrado con Backspace/Delete no tenía efecto perceptible.
  Corrección exclusivamente de CSS (el input ocupa su propia línea completa y
  los botones se reajustan debajo — misma decisión 56 de
  `docs/ARCHITECTURE.md`) y 8 pruebas nuevas de EDICIÓN REAL de teclado
  (tecleo, Backspace, Delete, Ctrl+A + sustitución completa, Enter confirma y
  persiste, Escape cancela, título vacío rechazado, sin escrituras duplicadas;
  la mutación de valor usa el setter nativo del prototipo porque la asignación
  programática no ejercita el defecto). La prueba de renombrado por la UI
  existente pasa su entrada de `fireEvent.change` a edición real sin tocar sus
  aserciones. Suite TS: 560 pasan.

## Aislamiento efectivo (T0.I3.3-A, verificable en el código)

- **Base SQLite temporal EXCLUSIVA POR INSTANCIA**:
  `<temp>/lawa-experimental-ipc/run-<pid>-<nanos>/conversations.sqlite3`.
  Creación exclusiva (`DirBuilder::create`): la ruta **no elimina ningún
  directorio** —lo que preexiste pertenece a otra ejecución (otra instancia
  viva o una previa) y se conserva intacto—. Nunca
  `<app-data>/conversations.sqlite3` (la real del usuario).
- **Ningún motor real y cero acoplamiento a perfiles/motores de producción**:
  el destino es SIEMPRE el servidor HTTP/SSE local de pruebas (puerto efímero,
  escenarios guionizados). La ruta **no consulta** el supervisor ni el
  almacén de perfiles; su `InferenceManager` es **exclusivo de la ruta** (no
  compartido con producción: ninguna operación experimental puede desplazar,
  cancelar ni bloquear una inferencia de producción, ni viceversa). Un
  `profileId` del contrato antiguo se rechaza de forma explícita
  (`invalidRequest`): no enruta a producción ni se ignora en silencio.
- **Procedencia verificada en CADA comando**: todos los comandos
  `experimental_*` (incluidas las lecturas y los campos legacy) reciben la
  ventana invocante como argumento especial de Tauri —resuelto por la pila
  desde el webview **emisor** del mensaje IPC, no desde el payload del
  frontend— y rechazan con `forbiddenWindow` cualquier ventana que no sea la
  experimental. Ninguna otra ventana puede usar la autoridad interna
  compartida.
- **Cancelación atómica**: `experimental_turn_cancel` valida la autoridad y
  cancela bajo la MISMA toma de bloqueo del ciclo de vida del documento: una
  invalidación concurrente no puede intercalarse entre validar y cancelar.
- **Persistencia de producción desactivada**: ningún comando `storage_*` cambia.
- **Sin dependencias nuevas** (npm ni crates), sin cambios de esquema SQLite,
  capacidades, permisos ni CSP.

## Separación efectiva de compilaciones (T0.I3.3-B)

Con la feature `experimental-ipc` activa, la compilación experimental es un
mundo aparte de producción. La separación es **estructural** (verificable en el
código y en las pruebas), no una convención de la interfaz:

- **Inicialización independiente según la feature**: el bloque de inicialización
  de producción de `lib.rs` (base real de conversaciones, perfiles, supervisor
  y manager de inferencias de producción) **ni siquiera compila** con la
  feature activada (`#[cfg(not(feature = "experimental-ipc"))]`). La ruta
  experimental es autosuficiente (autoridad propia, manager exclusivo, base
  temporal exclusiva por instancia y motor de pruebas propios) y
  `setup_experimental` lo verifica **fail-closed**
  (`assert_no_production_state`): si encontrara estado de producción en el
  estado gestionado, aborta el arranque en vez de operar junto a producción.
- **Registro exclusivo de comandos experimentales**: el `invoke_handler` solo
  contiene los comandos `experimental_*`. Los comandos de producción
  (`engine_check`, `profiles_*`, `paths_check`, `python_detect`, `supervisor_*`,
  `managed_service_status`, `basalt_chat_*`, `storage_*`) **no se registran**:
  Tauri rechaza su invocación con `Command … not found` desde cualquier ventana
  (verificado en tauri 2.12.7 `src/webview/mod.rs::on_message`:
  `run_invoke_handler` sin manejador ⇒ `resolver.reject`). Esto **cierra la
  superficie residual declarada en T0.I3.3-A** (invocación desde DevTools):
  desde la consola de la ventana experimental, un comando de producción ya no
  existe en la superficie IPC de esta compilación. Las funciones de esos
  comandos siguen compiladas (las consumen sus módulos de pruebas y los tipos
  compartidos) con `allow(dead_code)` activada solo por la feature, que declara
  la exclusión deliberada del registro.
- **Separación de ventanas**: la ventana de producción **no se crea**. Tauri
  crea automáticamente las ventanas de `tauri.conf.json > app.windows` ANTES
  del hook `setup` del usuario (verificado en tauri 2.12.7 `src/app.rs::setup`),
  así que `build.rs` vacía ese array en la configuración empotrada mediante
  `TAURI_CONFIG` —el mecanismo de fusión (JSON Merge Patch RFC 7396) que la
  propia pila Tauri ya soporta en `tauri-build` y `tauri-codegen`— **sin ampliar
  permisos, sin tocar CSP y sin modificar `tauri.conf.json`** (la compilación
  normal queda intacta). La única ventana que existe es la experimental
  (`is_authorized_window_label`); cualquier ventana no autorizada se cierra por
  el barrido de `setup_experimental` (`close_unauthorized_windows`) y por el
  guardia de ventanas de `lib.rs` (defensa en profundidad para ventanas creadas
  después del arranque).
- **Se conserva**: SQLite temporal exclusivo por instancia, motor HTTP/SSE de
  pruebas y `tauri::ipc::Channel` para los eventos. **La compilación normal
  queda intacta** (579 pruebas sin la feature; `cargo check` y `tauri dev` sin
  la feature no cambian).

## Cómo ejecutarla

### 1. Pruebas automáticas (reproducible, sin WebView real)

```powershell
# Suite Rust CON la feature (620 pasan, 3 ignoradas = 580 base + 40 del módulo
# experimental, incluida la auxiliar ignorada de las pruebas entre procesos)
cargo test --locked --features experimental-ipc --manifest-path src-tauri/Cargo.toml -- --test-threads=1

# Suite Rust SIN la feature (580 pasan, 2 ignoradas = base intacta)
cargo test --locked --manifest-path src-tauri/Cargo.toml -- --test-threads=1

# Solo las pruebas del módulo experimental (40 pasan = 16 de I3.3 + 6 de I3.3-A
# + 2 de I3.3-B + 1 de I3.3-C + 6 de I3.3-D + 9 de T0.I5)
cargo test --locked --features experimental-ipc --manifest-path src-tauri/Cargo.toml experimental -- --test-threads=1

# Suite TS (552 pasan; 13 de T0.I4 + 15 de T0.I5: 10 del runtime experimental
# en src/lib/__tests__/experimentalWorkspace.test.ts + 4 de comportamiento
# React/StrictMode en src/features/experimental/__tests__/
# experimentalWorkspace.test.tsx + 1 de la guarda del estado declarado en
# src/lib/__tests__/experimentalIpc.test.ts)
npm.cmd test

# Formato y compilación en ambos estados
cargo fmt --check --manifest-path src-tauri/Cargo.toml
cargo check --locked --manifest-path src-tauri/Cargo.toml
cargo check --locked --features experimental-ipc --manifest-path src-tauri/Cargo.toml
npm.cmd run build
```

Las pruebas experimentales (Rust) verifican con SQLite temporal + servidores
HTTP/SSE locales: la máquina de estados del documento, el motor de pruebas y
sus escenarios, el estado declarado, el rechazo fail-closed y un flujo vertical
(autoridad → conversación → turno admitido por sockets reales → terminal
confirmado → lectura de la base → cierre contradictorio rechazado).

Las 6 pruebas de regresión de T0.I3.3-A verifican: el directorio temporal
exclusivo por instancia sin eliminaciones de ajenos; la procedencia de ventana
(solo `experimental` admitida, `forbiddenWindow` en cualquier otra etiqueta);
el rechazo explícito del `profileId` antiguo (aislamiento); las compuertas de
autoridad de la cancelación; la atomicidad de la cancelación frente a
invalidaciones concurrentes (los dos órdenes linealizables, con cero efectos
probados sobre el manager); y la exclusión de admisión exclusiva de cada ruta
(dos rutas con turnos en vuelo simultáneos se admiten de forma independiente).

Las 2 pruebas de T0.I3.3-B verifican la separación de compilaciones de forma
efectiva (no «la interfaz no lo llama»): (1) la configuración **empotrada**
(`tauri::generate_context!`, la misma fuente que usa `run()`) no deja ninguna
ventana de configuración con creación automática —la ventana de producción ni
siquier existe en esta compilación—; y (2) la política de ventanas
(`is_authorized_window_label`) autoriza exclusivamente la etiqueta
`experimental` y rechaza cualquier otra (`main`, vacía, variantes de
mayúsculas/espacios). El registro exclusivo de comandos y la inicialización
independiente son estructurales (`#[cfg]` en `lib.rs` + `build.rs`) y se
verifican por revisión de código y por la compilación en ambos estados; su
verificación en tiempo de ejecución sobre un WebView real es un hecho de
plataforma declarado en «Limitaciones».

La prueba de regresión de T0.I3.3-C
(`tres_ciclos_de_generacion_cancelacion_confirmacion_y_nueva_admision`)
reproduce el defecto del ciclo de cancelación con el servidor HTTP/SSE real de
pruebas en escenario `stall` y demuestra tres ciclos consecutivos de
generación → cancelación → confirmación → nueva admisión sin reiniciar la
aplicación. Un sink con compuerta sostiene de forma determinista la ventana
del defecto (el terminal es observable por el consumidor mientras el
desmontaje del worker sigue pendiente); con el código anterior la prueba falla
con `inferenceActive` en el primer ciclo y con la corrección pasa íntegra. La
corrección (entrega diferida del terminal hasta la finalización efectiva +
recuperación del slot terminalizado en la admisión) vive en el núcleo
compartido `engines/chat_ipc.rs`: la verifican además las suites de
`chat_ipc`, `session_gateway`, `reconciliation` y las 18 pruebas de
integración vertical del harness.

Las 6 pruebas de regresión de T0.I3.3-D verifican la persistencia incremental
del progreso durante el streaming (defecto reproducido en el WebView real: el
frontend recibía contenido y razonamiento parciales, pero el registro
persistido quedaba vacío tras cancelar y abandonar):

- `el_progreso_incremental_se_persista_antes_del_terminal`: escenario `stall`
  real (sockets reales): el parcial «Hola mundo» / «esto es un  razonamiento»
  queda almacenado ANTES del terminal, con el `requestId` asociado por el
  backend; la cancelación + asentamiento final conservan el parcial exacto
  (sin duplicación).
- `la_reconciliacion_conserva_exactamente_el_progreso_persistido`: cancelar →
  abandonar (veredicto `false`: el mensaje sigue NO terminal) → reconciliar
  (`disconnected`): contenido, razonamiento y atribución se preservan
  exactamente del registro almacenado (no vacíos).
- `la_admision_nueva_es_posible_tras_cancelar_abandonar_y_reconciliar`: el
  recorrido completo del runbook termina con una nueva admisión posible y el
  mensaje reconciliado intacto.
- `el_progreso_tardio_no_modifica_un_registro_terminal`: el store rechaza el
  progreso sobre un mensaje terminal (`terminalConflict`) y el persister se
  detiene declarándolo: el registro terminal queda intacto.
- `los_fallos_de_escritura_de_progreso_se_declaran_y_detienen_el_persister`:
  invalidación de autoridad en vuelo: la escritura siguiente se rechaza
  (`authorityInvalidated`), el persister lo declara y se detiene; la base
  conserva el último progreso exitoso.
- `el_progreso_conserva_metadata_y_metricas_del_motor`: modelo, perfil
  declarado y uso de tokens se persisten; la confirmación terminal posterior
  los conserva (COALESCE del store).

Las 8 pruebas TS del panel (`src/features/experimental/__tests__/
experimentalPanel.test.tsx`) verifican el contrato de la INTERFAZ con el IPC
guionizado: crear y seleccionar varias conversaciones (el botón ya no queda
deshabilitado tras la primera), creación/selección deshabilitadas con
operaciones incompatibles pendientes, controles del turno tras confirmar y
tras abandonar (deshabilitados, historial recargado, mensaje recuperable
ofrecido), confirmaciones y cancelaciones duplicadas (guarda de reentrancia
síncrona: una sola operación por doble clic), cancelación no disponible sobre
peticiones finalizadas, conservación del turno anterior ante una admisión
rechazada y error de inferencia completo (código + mensaje).

Las 3 pruebas de concurrencia determinista del runtime experimental (T0.I4,
`src/lib/__tests__/experimentalWorkspace.test.ts`) verifican la linearización
por epoch de las lecturas de historial con un doble del backend que RETIENE
lecturas de forma determinista (la lectura toma su snapshot en el despacho,
como una lectura SQL real, y la prueba decide cuándo se libera):

- una lectura de historial obsoleta en vuelo NO aplica su resultado tras
  recuperar un turno (la verificación de la recuperación no consolida en una
  lectura con snapshot previo a la reconciliación);
- una lectura de fondo despachada antes de un turno no aplica su resultado
  sobre él (la epoch elevada al arrancar el turno invalida la lectura en
  vuelo; el candidato del turno posterior y el bloqueo de la puerta se
  conservan);
- la consolidación single-flight solo une lecturas de la MISMA epoch (con una
  mutación intermedia se despacha una lectura nueva; la vieja queda
  descartada al resolver).

Las tres FALLAN con el código anterior a la corrección por epoch (verificado
retirando temporalmente la guarda: el resultado obsoleto se aplicaba y
re-abría la conversación ya resuelta) y pasan con ella.

Las 10 pruebas de comportamiento React/StrictMode del AI Workspace
experimental (T0.I4, `src/features/experimental/__tests__/
experimentalWorkspace.test.tsx`) montan el árbol REAL
(`ExperimentalApp`) con el doble del backend en modo de worker manual
(eventos emitidos a mano dentro de `act`) y verifican: lectura única de
estado bajo StrictMode y CERO comandos de producción consultados; el
singleton del controlador sobrevive al desmontaje sin duplicar la lectura de
estado; envío único con confirmación terminal única (terminal duplicado en el
canal ⇒ una sola confirmación); doble clic sin duplicar creación;
confirmación fallida → recuperación explícita (abandono + reconciliación
preservante) → turno posterior admisible; cancelación por la UI con terminal
`cancelled` y confirmación automática; métricas reales del motor en la
confirmación; y navegación al panel experimental y vuelta conservando runtime
y conversaciones. El doble del backend se comparte con las pruebas del
runtime a través de un kit (`src/lib/__tests__/experimentalWorkspaceTestKit.ts`).

### 2. Escenario del motor de pruebas

La variable de entorno `LAWA_EXPERIMENTAL_ENGINE` elige el escenario del motor
local (por defecto `stream`):

| Valor | Conducta |
| --- | --- |
| `stream` | SSE con contenido + razonamiento separados, cierre `stop` y métricas. |
| `stall` | SSE que se queda vivo sin más datos (para probar cancelación/timeout). |
| `error` | Evento de error en mitad del flujo (`streamAborted`). |
| `fail` | Error HTTP 500 sin SSE. |
| `completion` | Finalización no streaming (JSON único). |

Nota sobre el escenario `stall` (T0.I3.3-D): si se deja pasar el tiempo sin
cancelar, el error `timeout` observado corresponde al **límite de inactividad
HTTP/SSE de 60 segundos** del cliente de inferencia: NO constituye por sí mismo
un defecto (el worker queda bloqueado en una lectura real hasta que se cancela
o expira el límite). El recorrido de T0.I3.3-D se cancela expresamente tras
recibir los parciales.

Ejemplo (PowerShell):

```powershell
$env:LAWA_EXPERIMENTAL_ENGINE = "stall"
npm.cmd run tauri -- dev --features experimental-ipc
```

### 3. Ejecutar la app con la ventana experimental

**Comando exacto de ejecución** (desde la raíz del repositorio):

```powershell
npm.cmd run tauri -- dev --features experimental-ipc
```

No añadas `--config` ni fijes `TAURI_CONFIG` externamente: `build.rs` vacía
`app.windows` él mismo para esta compilación y, si detecta un `TAURI_CONFIG`
externo, **aborta de forma explícita** (fail-closed) en vez de descartarlo en
silencio o crear la ventana de producción.

La app arranca con **una sola** ventana (T0.I3.3-B):

- La ventana experimental (`experimental`, creada programáticamente por
  `setup_experimental`): desde T0.I4 monta el árbol `ExperimentalApp` — el
  **AI Workspace real** conectado a la ruta experimental como interfaz
  principal, más el panel experimental como herramienta de diagnóstico
  accesible desde la navegación (claramente etiquetado «EXPERIMENTAL»).
- La ventana de producción (`main`, declarada en `tauri.conf.json`) **NO se
  crea**: `build.rs` vacía `app.windows` en la configuración empotrada de esta
  compilación, y el barrido de `setup_experimental` + el guardia de ventanas de
  `lib.rs` cierran cualquier otra ventana no autorizada.

En la compilación **normal** (sin la feature) la app sigue arrancando con su
ventana de producción intacta, tal cual.

En la ventana experimental (T0.I4):

1. **AI Workspace (página principal)**: chat real contra el motor de pruebas
   local. La cabecera deriva del **estado declarado de la ruta** (no de las
   fuentes de producción, que en esta compilación ni existen): sin lectura
   terminada no se afirma nada; «Ruta experimental lista» exige documento
   activo + almacenamiento disponible + perfil declarado (`turnProfileId`).
   «Actualizar» re-lee el estado declarado y verifica el historial de la
   conversación activa.
2. **Conversaciones**: «Nueva conversación» crea la fila en la base
   experimental bajo la autoridad interna de Rust (la identidad la genera la
   integración: UUID criptográficos; el usuario nunca aporta ids) y la admite
   en la memoria. Desde T0.I5 el arranque CARGA AUTOMÁTICAMENTE el listado de
   conversaciones almacenadas e hidrata su historial (la más reciente queda
   seleccionada si ninguna está activa); la selección verifica en segundo
   plano el historial persistido (solo lectura). Renombrado (botón de lápiz de
   la fila) y borrado (papelera + confirmación «¿Eliminar …?») son PERSISTENTES
   (mutaciones protegidas por la autoridad interna; SQLite es la fuente de
   verdad). Ver «Modo persistente y recuperación entre reinicios (T0.I5)».
3. **Turno automático**: el envío admite el turno por el gateway (destino:
   SIEMPRE el motor de pruebas) y muestra el streaming (contenido,
   razonamiento, métricas, eventos) por el `Channel` de Tauri. Al observarse
   el terminal REAL, la integración **confirma automáticamente** la escritura
   terminal (el usuario no confirma nada): el ciclo de vida es distinguishable
   en la cabecera — «Terminal recibido: confirmando el cierre…», «Terminal
   confirmado en la base temporal…» o el fallo declarado con su código y
   mensaje—. Una admisión rechazada CONSERVA el turno anterior.
4. **Cancelación**: «Detener (local)» solicita la cancelación (fase
   `cancelling`); la finalización efectiva llega con el terminal `cancelled`
   (solo tras el desmontaje real del worker —T0.I3.3-C—) y se confirma
   automáticamente. El parcial se conserva.
5. **Recuperación de turnos interrumpidos**: desde T0.I5 los turnos
   interrumpidos por una EJECUCIÓN ANTERIOR se reconcilian AUTOMÁTICAMENTE al
   enlazar el documento (ver «Recuperación automática de arranque»; la cabecera
   declara su estado). Si la base declara asistentes NO terminales por otra
   causa (p. ej. una confirmación fallida de la ejecución actual), la sección
   «Turnos interrumpidos» ofrece la recuperación EXPLÍCITA: abandono honesto
   (cero escrituras) + reconciliación con desenlace local declarado; los datos
   almacenados se preservan estructuralmente en el backend. Nuevos turnos
   quedan bloqueados hasta resolverlos (puerta de historial).
6. **Panel experimental** (navegación): herramienta de diagnóstico de la ruta
   (estado declarado, conversaciones, ciclo de vida del turno con controles
   manuales, reconciliación). Conserva su recorrido completo del runbook.

Comprobación de aislamiento sugerida (sin herramientas externas):

- Cada ejecución de la app crea un directorio propio
  `<temp>/lawa-experimental-ipc/run-<pid>-<nanos>/` (comprobable desde el
  campo «Base temporal» del estado declarado). Las ejecuciones anteriores
  conservan su directorio intacto: la ruta nunca elimina nada.
- Desde la consola de DevTools de la ventana experimental, invocar un comando
  de producción (p. ej. `storage_list_conversations` o `engine_check`) debe
  rechazarse con `Command … not found`: los comandos de producción no están
  registrados en esta compilación (T0.I3.3-B cierra así la superficie residual
  que T0.I3.3-A declaraba abierta).
- El campo «Base temporal» del estado declarado apunta a
  `<temp>/lawa-experimental-ipc/...`, nunca a `<app-data>`: la base real del
  usuario ni se abre ni se toca.

### 4. Comprobación manual del progreso persistido y la reconciliación (T0.I3.3-D)

Recorrido completo sobre el WebView real (defecto reproducido en la
validación previa: el frontend recibía parciales pero la base quedaba vacía
tras cancelar y abandonar). Se hace en el **panel experimental** (navegación
«Panel experimental» de la ventana experimental): sus controles manuales
(«Iniciar turno», «Confirmar terminal», «Abandonar», «Actualizar historial»)
exponen cada paso del ciclo de vida. Arrancar con el escenario `stall`:

```powershell
$env:LAWA_EXPERIMENTAL_ENGINE = "stall"
npm.cmd run tauri -- dev --features experimental-ipc
```

1. **Crear conversación** (el botón sigue disponible para crear más y el
   selector permite cambiar entre ellas).
2. **Iniciar turno** en el escenario `stall`: el motor emite dos fragmentos
   (contenido «Hola mundo», razonamiento «esto es un  razonamiento») y se
   queda bloqueado (conexión viva sin más datos).
3. **Recibir contenido y razonamiento parciales** en el panel (streaming).
4. **Comprobar que ambos están realmente almacenados ANTES del terminal**:
   pulsar «Actualizar historial» — el registro del asistente debe mostrar el
   contenido y el razonamiento parciales, el `requestId` asociado y un estado
   NO terminal (`streaming`). (Alternativa por consultas IPC directas, como en
   la detección del defecto: desde DevTools,
   `__TAURI_INTERNALS__.invoke('experimental_conversation_get', { conversationId })`.)
   La escritura agrupada aterriza como máximo un intervalo (250 ms) después
   del fragmento: si la lectura inmediata sale vacía, refrescar de nuevo.
5. **Cancelar**: la cancelación se solicita una sola vez (el botón queda
   deshabilitado con «Cancelación solicitada»); la finalización efectiva llega
   con el terminal `cancelled` (solo tras el desmontaje real del worker —no
   confundir la emisión del terminal con la liberación de sus recursos).
6. **Abandonar la confirmación terminal**: el veredicto es `false` (el mensaje
   sigue NO terminal: la escritura falló de verdad) y la exclusión se libera.
   Los controles del turno quedan deshabilitados y el historial se recarga.
7. **Consultar el registro no terminal**: «Actualizar historial» — el mensaje
   figura NO terminal con el progreso almacenado (no vacío).
8. **Reconciliar** desde la lista de recuperables (desenlace `disconnected`
   declarado por el panel).
9. **Verificar el estado `disconnected`** del registro.
10. **Verificar la conservación exacta**: contenido, razonamiento y
    `requestId` son exactamente los previamente persistidos (la reconciliación
    solo aporta el desenlace; los datos almacenados se preservan
    estructuralmente).
11. **Iniciar otro turno**: la admisión es posible sin reiniciar la aplicación
    (la exclusión se liberó con el abandono + la reconciliación y el worker
    cancelado ya está desmontado).

Comprobaciones complementarias del mismo recorrido:

- **Rechazo de reconciliación sobre mensajes del usuario**: desde DevTools,
  invocar `experimental_turn_reconcile` con el `messageId` de un mensaje de
  usuario de la conversación debe rechazarse con `invalidInput` (la lista del
  panel solo ofrece mensajes del asistente; el rechazo del usuario se comprueba
  por IPC directo). La suite Rust lo cubre
  (`session_gateway/tests.rs`: «los mensajes de usuario no se reconcilian»).
- **Operaciones incompatibles con workers activos**: con un turno generando,
  invocar `experimental_turn_reconcile` debe rechazarse (reserva de
  reconciliación excluida por el worker activo); crear/cambiar de conversación
  y confirmar/abandonar duplicado están deshabilitados en el panel. La suite
  Rust cubre la exclusión (`reconciliation`/`session_gateway`).
- **Progreso tardío sobre registro terminal**: confirmar un turno y provocar
  después una escritura de progreso (p. ej. recargando la página no aplica —la
  autoridad se invalida—; la vía real es una escritura en vuelo al confirmar:
  el store la rechaza con `terminalConflict` y el persister se detiene
  declarándolo). Cubierto por la suite Rust
  (`el_progreso_tardio_no_modifica_un_registro_terminal`).
- **Desplazamiento vertical**: con contenido largo (escenario `stream` y
  varias conversaciones con mensajes), el panel debe desplazarse (el panel es
  su propio scroll: el body tiene `overflow: hidden` y el panel se renderiza
  sin el área de contenido de AppShell).

### 5. Recorrido manual del AI Workspace experimental (T0.I4)

Recorrido sobre el WebView real con la interfaz principal (AI Workspace),
escenario `stream` por defecto:

```powershell
npm.cmd run tauri -- dev --features experimental-ipc
```

1. **Arranque**: la ventana experimental abre en el AI Workspace. La cabecera
   pasa por «Consultando el estado de la ruta experimental…» hasta la primera
   lectura terminada y luego afirma «Ruta experimental lista» con el perfil
   declarado (`experimental-test-engine`), el escenario y la base temporal.
   Ningún aviso de error de producción: en esta compilación sus comandos ni
   existen y los providers de producción no los consultan (`autoQuery={false}`).
2. **Conversación**: «Nueva conversación» crea la fila en la base temporal y
   la selecciona. El botón de creación sigue disponible (varias conversaciones
   de la sesión).
3. **Turno automático**: escribir y enviar (Enter). El turno se admite contra
   el motor de pruebas y se exhibe el streaming (contenido, razonamiento
   plegado, métricas al cerrar). Al llegar el terminal, la cabecera declara
   «Terminal confirmado en la base temporal: la ruta está disponible para un
   nuevo turno» —la confirmación es AUTOMÁTICA (no hay botón que pulsar)—.
4. **Cancelación**: enviar otro turno y pulsar «Detener (local)»: la fase pasa
   a «Cancelando (local)…» y la finalización efectiva llega con el terminal
   `cancelled` (confirmado automáticamente; el parcial se conserva).
5. **Progreso persistido durante el streaming**: con un turno generando,
   «Actualizar» re-lee el historial: el registro del asistente muestra el
   progreso REALMENTE almacenado por el persister del backend (puede tardar
   hasta un intervalo de 250 ms).
6. **Recuperación**: provocar un turno con confirmación fallida (p. ej.
   deteniendo la base o usando el panel para observar) deja el mensaje NO
   terminal en la base; la sección «Turnos interrumpidos» aparece con su
   parcial y «Recuperar» ejecuta el abandono honesto + la reconciliación
   (desenlace local declarado; los datos almacenados se preservan). Tras
   recuperar, un turno nuevo vuelve a ser admisible sin reiniciar la app.
7. **Navegación**: ir al «Panel experimental» y volver al AI Workspace: las
   conversaciones y el runtime sobreviven (singleton de módulo).
8. **Aislamiento**: cerrar la app y comprobar que el directorio temporal de la
   ejecución queda intacto en `<temp>/lawa-experimental-ipc/` (la ruta no
   elimina nada; la base real del usuario ni se toca).

## Validación manual pendiente (hechos de plataforma)

El mecanismo automático NO puede verificar, sobre un WebView real de Tauri, los
siguientes hechos de plataforma. La revisión de T0.I3.3-A verificó en el
código de la pila instalada (tauri 2.12.7 / tauri-runtime-wry 2.12.5 / wry
0.57.4) lo siguiente —ya NO son incógnitas de diseño—: el orden de eventos por
navegación (`NavigationStarting` precede a `ContentLoading`, que precede a
`NavigationCompleted`, todos en el hilo de UI); la resolución de la URL de
producción (`WebviewUrl::App("index.html")` → origen del protocolo,
`index.html` ignorado); y la procedencia de los comandos (la etiqueta de
ventana se resuelve desde el webview emisor del mensaje IPC, no falseable
desde JS). Lo que sigue EXIJIENDO validación manual sobre un WebView real:

1. **Disparo efectivo de los canales de navegación/carga**: confirmar que
   `NavigationStarting` se dispara en la recarga (F5 / `location.reload()`) y
   en la carga inicial, y que `ContentLoading`/`NavigationCompleted` se
   disparan como se modela. Mientras ningún evento legítimo enlaze el
   documento, la adquisición permanece CERRADA (fail-closed).
2. **Lectura de la etiqueta de ventana desde JS**: confirmar que
   `__TAURI_INTERNALS__.metadata.currentWindow.label` devuelve `experimental`
   en la ventana experimental. (El caso `main` de producción no es verificable
   en esta compilación —no existe ventana de producción—; la lógica de rechazo
   de otras etiquetas la cubren las pruebas del módulo con etiquetas forjadas.)
3. **Emparejamiento de la URL legítima sobre el WebView real**: la URL que
   reporta `on_navigation` en la carga inicial (desarrollo: `devUrl`;
   producción: `http://tauri.localhost` en Windows). El emparejamiento es
   estructural (ambos lados normalizados por `url::Url`), pero qué URL reporta
   exactamente el WebView real es un hecho de plataforma. Si no coincidiera,
   la política falla en cerrado (la adquisición no se abre de más).
4. **Ciclo de vida tras invalidación**: confirmar que tras una recarga o la
   destrucción de la ventana experimental, los comandos se rechazan con
   `authorityInvalidated` y que la recuperación exige reiniciar la aplicación.
5. **Procedencia en la práctica**: en esta compilación no existe ventana de
   producción, así que el cruce entre ventanas no es ejercitable manualmente
   aquí; la lógica de rechazo la cubren las pruebas del módulo (etiquetas
   forjadas ⇒ `forbiddenWindow`) y el cableado del argumento
   `tauri::WebviewWindow` se ejercita al resolver la propia ventana
   experimental (`experimental`, autorizada). La invocación de comandos de
   producción desde DevTools se verifica aparte (arriba: `Command … not
   found`).

Pasos sugeridos: abrir la ventana experimental, ejecutar un turno, pulsar F5
(recarga completa) y comprobar que el estado pasa a `invalidated` y que una
nueva mutación se rechaza; cerrar la ventana y comprobar la invalidación;
probar la cancelación con `LAWA_EXPERIMENTAL_ENGINE=stall` (el turno queda
bloqueado en una lectura real y `Cancelar` lo termina con `cancelled`).

## Limitaciones declaradas (no tapadas)

- La identidad de una generación JS **no es observable por IPC**: la protección
  es temporal (adquisición única + invalidación ante cada transición
  observable + reinicio obligatorio), no una prueba de identidad. La
  procedencia de ventana (T0.I3.3-A) identifica la INSTANCIA de ventana, no la
  generación JS dentro de ella.
- No hay FIFO cruzado demostrado entre los eventos de WebView2 y el despacho
  de comandos IPC (canales distintos): la contención la aporta el mutex de la
  autoridad, no el orden de los eventos.
- Hueco fail-open aguas upstream: tauri-runtime-wry permite una URL no
  analizable sin consultar la política (`url.parse().map(...).unwrap_or(true)`);
  la señal de `on_page_load` la cubre defensivamente tras el inicio inicial,
  pero el hueco no es cerrable sin parchear la pila (prohibido).
- React StrictMode / navegación SPA interna / HMR de Vite no generan eventos de
  navegación ni de carga: la política permanece inerte.
- **Superficie residual de T0.I3.3-A CERRADA en T0.I3.3-B**: en la
  compilación experimental los comandos de producción ya NO están
  registrados (registro exclusivo de `experimental_*`): una invocación desde
  la consola de DevTools a un comando de producción (`storage_*`, `basalt_*`,
  `supervisor_*`) la rechaza el propio Tauri con `Command … not found`
  (verificado en tauri 2.12.7 `src/webview/mod.rs::on_message`: sin
  manejador registrado, el resolver rechaza). En la compilación NORMAL los
  comandos de producción siguen registrados (la ventana de producción debe
  seguir funcionando) y los comandos custom no pasan por ACL: fuera del
  modelo de amenaza de uso personal por UI; declarado, no tapado.
- **Pruebas de runtime sobre el `App` real de Tauri no ejecutables con
  `cargo test` en Windows/MSVC (T0.I3.3-B)**: las pruebas que ejercitaran
  `setup_experimental` sobre un `tauri::App` (runtime de pruebas
  `MockRuntime`) requieren enlazar el recurso de Windows que tauri-build
  compila (manifiesto de controles comunes v6 + icono + versión) en los exe
  de prueba; tauri-build lo enlaza SOLO en los objetivos binario
  (`cargo:rustc-link-arg-bins`). Sin él, el loader resuelve comctl32 v5 (sin
  `TaskDialogIndirect`) y el exe de prueba aborta al arrancar con
  `STATUS_ENTRYPOINT_NOT_FOUND` (0xc0000139; diagnosticado con dumpbin +
  `GetProcAddress`). Las alternativas verificadas eran invasivas
  (`cargo:rustc-link-arg-tests` exige un objetivo `tests/` en el paquete —
  convención ajena a la estructura de este crate— o doblo enlace del recurso
  en binarios) y amplían alcance más de lo justificado. La verificación de
  runtime de `setup_experimental` (aislamiento fail-closed, ventana única
  autorizada, barrido de no autorizadas) queda por tanto como hecho de
  plataforma verificable con el comando de ejecución del runbook; la
  separación estructural (`#[cfg]` + `build.rs`) se verifica por compilación
  en ambos estados, revisión de código y las pruebas del módulo (config
  empotrada sin ventanas + política de etiquetas).
- **Advertencias de compilación experimentales (24 vs 23 en la normal)**: la
  compilación experimental genera una advertencia más que la línea base de la
  normal. Pertenecen a la MISMA familia de código muerto preexistente
  (constructores/configuración de producción que en la compilación
  experimental ya no llama el bloque de inicialización: `ProfileStore::new` /
  `ProfileStore::save`, `Supervisor::new` y compañía, `SupervisorConfig::normalized`
  y el import `SupervisorConfig` del módulo de pruebas de `processes`). Las
  funciones siguen compilándolas sus pruebas y los tipos compartidos; la
  exclusión del registro es deliberada y está declarada por feature con
  `allow(dead_code)` en los comandos. No se eliminan: borrarlas rompería la
  compilación normal o las pruebas.
- Cada ejecución deja su directorio temporal propio en `<temp>` (la ruta no
  elimina nada por diseño): lo limpia el sistema operativo, no la app.
- **Persistencia incremental del progreso (T0.I3.3-D), límites declarados**:
  (1) el progreso se agrupa con un intervalo fijo de 250 ms (la primera
  escritura es inmediata y el terminal fuerza el asentamiento final): un
  fragmento recibido puede tardar hasta un intervalo en estar almacenado —el
  panel exhibe lo REALMENTE persistido (historial recargado), no promete
  persistencia de fragmentos aún no confirmados por SQLite—; (2) los fallos de
  escritura de progreso se tratan por categoría y se DECLARAN internamente
  (`TurnProgressStats`: recuento + último error, crate-internal para las
  pruebas), pero no se exponen por IPC como comando propio (no se amplía la
  superficie sin justificarlo): la verificación manual usa el historial
  recargado y las consultas IPC de detección; (3) el registro de conversaciones
  del PANEL de diagnóstico es el de la SESIÓN (registro en memoria propio del
  panel; desde T0.I5 la RUTA sí tiene comando de listado —
  `experimental_conversations_list`—, pero el panel conserva su registro de
  sesión como herramienta de diagnóstico): las conversaciones creadas en el
  panel se crean y seleccionan desde ese registro; una recarga invalida la
  autoridad (política conservadora) y exige reiniciar la aplicación; (4) la
  reconciliación del panel ofrece los
  mensajes del asistente NO terminales (realmente recuperables): el rechazo de
  reconciliación sobre mensajes del usuario y las operaciones incompatibles con
  workers activos se verifican por IPC directo / suite Rust, no por la UI.
- **Integración del AI Workspace (T0.I4), límites declarados**: (1) las
  escrituras ya en vuelo no son cancelables (el contrato del gateway no tiene
  `AbortController`): se declaran como tales; (2) la confirmación terminal es
  automática y su agregado de contenido (parcial, métricas) lo construye el
  frontend desde los eventos observados: el backend vincula el DESENLACE al
  resultado real (vínculo E2) y preserva estructuralmente en la reconciliación,
  pero no duplica el agregado de contenido (decisión 53); (3) un fallo de
  confirmación deja el par rastreado sin confirmar: el mensaje puede quedar NO
  terminal en la base hasta su recuperación (la puerta de historial bloquea
  nuevos turnos sobre esa conversación —no es un bloqueo permanente: la
  recuperación lo libera—); (4) las lecturas de historial son single-flight por
  conversación Y por epoch: una mutación del runtime despacha una lectura
  nueva (la anterior se descarta al resolver) —puede haber dos IPC de lectura
  simultáneos solo en la ventana de una mutación; son de solo lectura—; (5) el
  título derivado del primer mensaje vive solo en memoria (el título persistido
  es el de la creación o el del último RENOMBRADO —desde T0.I5 el
  renombrado persiste la fila—); (6) heredados de I3.3/I3.3-A/B/C/D sin
  cambios (identidad de generación JS, hueco fail-open aguas upstream, FIFO
  cruzado, verificación de runtime sobre WebView real).
- **Persistencia y recuperación de arranque (T0.I5), límites declarados**:
  (1) la recuperación de arranque cubre la base de la ruta experimental
  (persistente o temporal); una fila de asistente SIN estado (corrupción
  externa que la regla del store prohíbe) no se reconcilia (la admisión la
  declara `assistantStatusMissing`); (2) el límite de seguridad de la espera
  de linearización con la recuperación (60 s) es declarativo: vencido —
  imposible en la práctica, toda operación de la recuperación es acotada— la
  operación que espera continúa y el estado de la recuperación queda
  publicado; (3) una conversación con turno interrumpido SIN resolver (solo si
  la recuperación automática FALLÓ, declarado en `startupRecovery`) no se
  hidrata en la memoria (sería fingir una inferencia viva): queda candidata de
  recuperación con su parcial, recuperable desde el panel experimental; (4) la
  exclusividad del almacenamiento persistente es advisory (la cumplen los
  procesos que usan este mecanismo: las instancias de esta app; un agente
  externo que abra la base por su cuenta queda fuera —mismo límite declarado
  del mecanismo en `storage::lock`—); (5) el modo temporal no tiene recuperación
  entre ejecuciones por construcción (base fresca por instancia): la
  recuperación de arranque sobre él encuentra cero registros; (6) heredados de
  I3.3/I3.3-A/B/C/D/I4 sin cambios.