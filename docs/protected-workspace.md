# Runbook — Ruta protegida oficial de conversaciones (T0.I6, cierre T0.I6-C)

Ruta de **producción** que integra en la compilación normal la arquitectura de
turnos validada durante T0 (autoridad de sesión, gateway de turnos,
persistencia incremental, recuperación de arranque y gestión de conversaciones)
y conecta el AI Workspace real con:

`React/TypeScript → Tauri IPC → SessionMutationGateway → InferenceManager →
SQLite` (base de producción)

con el destino resuelto **desde el backend** contra el supervisor de motores y
el almacén de perfiles existentes (Basalt como primer motor real).

Toda la superficie Rust vive en `src-tauri/src/protected/` y la infraestructura
compartida de turnos en `src-tauri/src/turns/`. Ver las decisiones 53–60 de
`docs/ARCHITECTURE.md` (integración del Workspace, persistencia experimental,
oficialización de la ruta protegida y su activación predeterminada). El runbook
de la ruta experimental está en `docs/experimental-ipc.md`.

## Estado: comportamiento PREDDETERMINADO desde T0.I6-C (T0 cerrada)

La ruta protegida **rige por defecto**: la aplicación arranca con ella sin
ninguna variable de entorno (arranque normal: `npm.cmd run tauri -- dev` o el
binario de producción tal cual). La selección la hace el **entorno de arranque**
(no el frontend): variable `LAWA_PROTECTED_WORKSPACE`.

| Valor de `LAWA_PROTECTED_WORKSPACE` | Modo | Significado |
| --- | --- | --- |
| Ausente | Activo (predeterminado oficial) | Arranque normal: ruta protegida sin variables |
| `1` / `true` (trim, case-insensitive) | Activo | Activación explícita (continúa siendo válida) |
| `0` / `false` (trim, case-insensitive) | Inactivo | **Reversión temporal explícita** al comportamiento anterior |
| Cualquier otro valor (incluida la cadena vacía) o texto no Unicode | — | **Error explícito** `protectedModeInvalid`: el arranque aborta (sin degradación automática; SOLO la ausencia activa el defecto) |

| Modo | Autoridad | Recuperación de arranque | Comandos `protected_*` | Comandos heredados (`storage_*`, `basalt_chat_send`/`cancel`) |
| --- | --- | --- | --- | --- |
| Activo (predeterminado) | Adquirida al arrancar (fail-closed) | Disparada al arrancar | Operativos | Bloqueados (`protectedModeActive`, cero efectos) |
| Inactivo (reversión `=0`) | No se adquiere | No se dispara | Rechazados (`protectedModeInactive`) | Comportamiento íntegro (compatibilidad y diagnóstico) |

La arquitectura anterior queda **relegada a un mecanismo temporal de
compatibilidad y diagnóstico**: no se elimina de forma irreversible (la
reversión `=0` la conserva íntegra). El modo se fija en el arranque y es
**inmutable durante la ejecución del proceso**: no hay cambio de modo en
caliente (cambiar de modo exige reiniciar la aplicación). Esto cumple de forma
estructural la regla «no permitir cambios de modo durante inferencias
activas»: dos arquitecturas incompatibles nunca operan simultáneamente sobre
los mismos recursos.

**Garantías de la activación (T0.I6-C):**

- **Sin fallback silencioso**: un valor de configuración inválido NO se
  interpreta a medias ni se ignora: la selección devuelve un error explícito
  (`protectedModeInvalid`, con el valor declarado y los aceptados) y el
  arranque ABORTA con él. La reversión solo existe vía `0`/`false` explícitos.
  SOLO la variable AUSENTE (`VarError::NotPresent`) activa el comportamiento
  predeterminado: una variable con texto NO Unicode (`VarError::NotUnicode`)
  recibe el mismo error explícito —no se confunde con ausencia—.
- **Integridad de los datos**: las conversaciones existentes en la base de
  producción (`<app-data>/conversations.sqlite3`) continúan disponibles tras
  el cambio de defecto: no hay migración, no hay cambio de esquema SQLite y no
  se elimina ni traslada ningún dato del usuario. La reversión NO elude la
  exclusividad del almacenamiento (la misma base con su bloqueo exclusivo; la
  ruta inerte no abre una segunda base ni genera escrituras incompatibles).
- **Bases experimentales aisladas**: la ruta experimental (`experimental-ipc`)
  es una compilación separada que no ve la variable `LAWA_PROTECTED_WORKSPACE`
  (su modo persistente se selecciona con `LAWA_EXPERIMENTAL_PERSISTENT`); sus
  bases (temporal y persistente) siguen estrictamente separadas de la de
  producción.

### Cómo arrancar / revertir

```powershell
# Arranque NORMAL (ruta protegida predeterminada, SIN variables de entorno)
npm.cmd run tauri -- dev

# Activación explícita (sigue siendo válida; mismo modo que el predeterminado)
$env:LAWA_PROTECTED_WORKSPACE = "1"
npm.cmd run tauri -- dev

# Reversión temporal explícita (comportamiento anterior de compatibilidad)
$env:LAWA_PROTECTED_WORKSPACE = "0"
npm.cmd run tauri -- dev

# Valor inválido: el arranque aborta con el error explícito declarado
# (p. ej. LAWA_PROTECTED_WORKSPACE="yes")
```

La ruta protegida y la ruta experimental son compilaciones separadas: la
protegida existe solo **sin** la feature `experimental-ipc` (con ella activa, la
separación de compilaciones no admite coexistencia). No se lanza ningún motor
real desde las pruebas automatizadas; la verificación manual sí usa el motor
gestionado por la aplicación (Basalt) a través del supervisor.

## Qué cambia con el modo activo

- **Exclusión de heredados incompatibles**: las escrituras `storage_*` sin
  autoridad y la admisión cruda `basalt_chat_send`/`basalt_chat_cancel` se
  bloquean con `protectedModeActive` (cero efectos). No existe ninguna ruta
  alternativa de escritura o inferencia. Las superficies de lectura y gestión de
  motores/perfiles/supervisor NO se tocan.
- **Destino resuelto desde el backend**: el frontend jamás aporta puerto, PID ni
  URL. El perfil gestionado que debe atender el turno lo conserva el adaptador y
  Rust lo verifica contra el store y la vinculación viva del supervisor (mismo
  triángulo `perfil pedido ↔ perfil del store ↔ vinculación viva` que
  `basalt_chat_send`). La credencial de sesión nunca viaja por IPC (la sostiene
  Rust, fail-closed).
- **Almacenamiento de producción**: la base es `<app-data>/conversations.sqlite3`
  (la fija el backend) con exclusividad real entre procesos (`storage::lock`,
  tomado antes de abrir la base). Un fallo de apertura se declara
  (`storageAvailable: false` + código estable) y las operaciones lo rechazan: no
  hay degradación silenciosa a un modo sin persistencia. El esquema existente y
  los datos anteriores se respetan.
- **Ciclo de vida del documento**: la autoridad se adquiere una sola vez al
  arrancar (fail-closed: un fallo de adquisición es terminal) y las
  transiciones incompatibles invalidan la autoridad terminalmente (requieren
  reiniciar completamente la aplicación): destrucción de la ventana (T0.I6) y
  recarga/sustitución del documento (T0.I6-B: el hook global de carga de
  página de Tauri observa cada carga de la ventana de producción y toda
  carga posterior a la generación inicial legítima invalida la autoridad).
- **Perfil del turno**: lo alimenta el supervisor (`SupervisorInferenceBridge`),
  no la ruta. El estado declarado de la ruta (`document`, almacenamiento,
  recuperación) se superpone como puerta honesta sobre las fuentes reales de
  producción (supervisor, servicio gestionado, `engine_check`).

## Comandos IPC nuevos (superficie `protected_*`)

| Comando | Tipo | Descripción |
| --- | --- | --- |
| `protected_status` | lectura | Estado declarado de la ruta (modo `active`, documento —incluida la política de recarga declarada en T0.I6-B: `webviewDestroyedInvalidates`/`reloadInvalidatesAuthority`—, almacenamiento, recuperación). Es la vía de detección de modo del frontend. Solo desde la ventana de producción. |
| `protected_conversation_create` | mutación protegida | Creación en la base de producción (autoridad interna). |
| `protected_conversations_list` | lectura | Resúmenes almacenados (orden del store). Linearizado con la recuperación. |
| `protected_conversation_get` | lectura | Conversación con sus mensajes en orden `seq` (verificación de historial). |
| `protected_conversation_rename` | mutación protegida | Renombrado persistente. `conversationNotFound` si no existe. |
| `protected_conversation_delete` | mutación protegida | Borrado persistente con sus mensajes (FK en cascada). Idempotente a nivel de fila. |
| `protected_turn_begin` | admisión de turno | Admite un turno por el gateway con el destino resuelto desde el backend. Eventos por `Channel` por petición. |
| `protected_turn_confirm` | escritura terminal | Confirma la escritura terminal de un par rastreado. |
| `protected_turn_abandon` | re-lectura | Declara fallida la escritura terminal: re-lectura honesta, cero escrituras. |
| `protected_turn_reconcile` | reconciliación | Recupera un turno interrumpido preservando los datos almacenados. |
| `protected_turn_cancel` | cancelación | Cancela una petición (autoridad interna atómica frente a invalidaciones). |

Todos los comandos verifican la procedencia de ventana (solo la ventana de
producción, etiqueta `main`): cualquier otra ventana se rechaza con
`forbiddenWindow` y cero efectos. La etiqueta identifica la instancia de
ventana, NO una generación JavaScript (una recarga la conserva: ver los
límites declarados).

## Cierre funcional de la integración oficial (T0.I6-A)

Correcciones y garantías añadidas tras la validación manual de la integración:

- **Autoridad del documento (verificada contra la pila instalada; cerrada en
  T0.I6-B)**: se verificaron las garantías REALES de tauri 2.12.7 /
  tauri-runtime-wry 2.12.5 / wry 0.57.4. En T0.I6-A se declaró el límite de la
  época (los canales por ventana son solo de construcción; el evento
  adjunctable en tiempo de ejecución solo expone `DragDrop`) y la protección
  frente a sustituciones era la verdad re-leída de la base. T0.I6-B cerró el
  límite: `tauri::Builder::on_page_load` (hook de ALCANCE DE APP, aplicado a
  la ventana de configuración en su creación) observa las cargas de página
  (canales `ContentLoading`/`NavigationCompleted` de WebView2, que se disparan
  en TODA navegación incluida la recarga). La ruta declara ahora
  `reloadInvalidatesAuthority: true`: toda carga posterior a la generación
  inicial legítima invalida la autoridad terminalmente (sin re-adquisición) y
  las operaciones tardías se rechazan bajo la misma toma de bloqueo del ciclo
  de vida del documento. Si la operación segura no puede garantizarse
  (autoridad invalidada, detección fallida, almacenamiento no disponible), la
  ruta BLOQUEA con su código estable y solicita un reinicio explícito de la
  aplicación.
- **Inicialización fail-closed**: la detección de modo del frontend distingue
  explícitamente modo antiguo autorizado (`active: false` o fuera de Tauri),
  modo protegido autorizado (`active: true`), inicialización pendiente
  (`detecting`) y error de inicialización (`error`: rechazo o forma no
  reconocida — ya NO hay selección silenciosa de la arquitectura antigua; se
  exhibe el código real y se solicita reinicio).
- **Información contextual del chat**: junto al campo de escritura hay una
  indicación de estado (`role=status`) que distingue motor detenido, motor
  iniciándose, modelo cargándose, modelo disponible, generación activa,
  cancelación solicitada, recuperación de conversaciones, almacenamiento no
  disponible y error de inicialización. Se actualiza automáticamente con las
  fuentes existentes; no inventa porcentajes de progreso.
- **Perfiles y estado de los motores**: las mutaciones de perfiles (crear,
  modificar, duplicar, eliminar) se reflejan en el selector del supervisor sin
  reiniciar la aplicación (notificación de cambios del almacén; «Actualizar»
  también re-lee la lista). El panel distingue el perfil configurado (selector)
  del perfil de la ejecución (supervisor); el Workspace etiqueta el campo como
  «Perfil lanzado» y muestra el modelo realmente cargado. Los resultados de
  `engine_check` externo se exhiben con su fecha de comprobación (un resultado
  antiguo no se confunde con el estado actual) y el motor gestionado manda
  siempre que exista ejecución gestionada.
- **Integridad multimodelo**: pruebas dedicadas (Rust y TS) de la continuación
  de una conversación tras cambiar de motor/modelo: historial completo
  reenviado al nuevo destino, identidad histórica de las respuestas (no se
  modifican al cambiar el modelo activo), perfil asociado a cada turno,
  métricas independientes, persistencia tras reiniciar, ausencia de
  contaminación entre conversaciones y conservación del parcial almacenado
  tras interrupciones.

### Cierre de T0 (T0.I6-C): condiciones cumplidas y limitaciones que persisten

T0.I6-C hizo de la ruta protegida el comportamiento predeterminado y cierra
documentalmente la fase T0. Condiciones reales identificadas durante la
preparación (T0.I6-A) y su estado final:

1. **Confirmación remota de cancelaciones de Basalt (limitación principal,
   PERSISTE)**: la cancelación es la del contrato heredado (local; Basalt no
   expone endpoint de cancelación ni confirma las que acepta). Cancelar
   localmente NO demuestra que el motor remoto haya terminado su generación.
   La UI lo sigue declarando (el composer lo indica: «la parada es local»).
   Esta limitación es del contrato del motor, no de la ruta: se documenta y
   no bloquea el cierre de T0 (la arquitectura no puede fingir una
   confirmación que el motor no ofrece).
2. ~~**Recarga del documento no observable**~~ — **CERRADO en T0.I6-B**: el
   hook global `tauri::Builder::on_page_load` de la pila instalada observa las
   cargas de página de la ventana de configuración (verificado en las fuentes
   de tauri 2.12.7 + wry 0.57.4) y la ruta invalida la autoridad terminalmente
   ante toda recarga o sustitución del documento (`reloadInvalidatesAuthority:
   true`; verificado también con la configuración predeterminada de T0.I6-C).
   Quedan declarados los límites reales que persisten: no hay veto previo de
   la recarga (no existe `on_navigation` de alcance de app) y el orden
   efectivo entre eventos de WebView2 y el despacho IPC no es demostrable
   desde la app (la contención la aporta el mutex del ciclo de vida del
   documento).
3. **Validación manual final** sobre WebView real con los dos motores
   evidenciados (Basalt 0.6.2 y 0.7.0) y el procedimiento de abajo (incluida
   la verificación de la protección frente a recargas de T0.I6-B): es el
   último paso para declarar T0 cerrada.

## Comprobación manual (procedimiento final de validación)

1. **Arrancar la aplicación de forma NORMAL** (compilación normal, SIN
   ninguna variable de entorno: `npm.cmd run tauri -- dev` o el binario de
   producción). El frontend consulta `protected_status`: al declarar
   `active` (el comportamiento predeterminado desde T0.I6-C), monta el AI Workspace sobre la ruta
   protegida (mismo Workspace y mismas páginas que la rama anterior). La
   detección de modo es fail-closed: si la consulta rechazara (no debería en
   esta compilación), la app exhibiría el error de inicialización con su código
   y solicitaría un reinicio explícito (no monta ninguna arquitectura a ciegas).
2. **Verificar el estado**: la cabecera del Workspace deriva del estado real del
   motor (supervisor, servicio gestionado, `engine_check`) superpuesto por la
   puerta honesta de la ruta. Sin almacenamiento disponible o con autoridad
   invalidada, el chat se bloquea con el código real (no hay degradación
   silenciosa).
3. **Indicación contextual del composer (T0.I6-A)**: junto al campo de
   escritura se exhibe el estado real y distinguible: «Motor detenido» →
   «Motor iniciándose…» al lanzar el motor → «Modelo cargándose…» mientras el
   motor declara carga → «Modelo disponible» al haber modelo elegible →
   «Generación activa…» durante un turno → «Cancelación solicitada» al pulsar
   Detener (la parada es local). Sin porcentajes inventados.
4. **Enviar un turno**: iniciar el motor gestionado (Engine Studio), crear una
   conversación y enviar un mensaje. El turno se admite por el gateway con el
   destino resuelto desde el backend; los eventos llegan por el `Channel` por
   petición; al observarse el terminal REAL, la confirmación terminal es
   automática y sella la base (parcial conservado, métricas reales).
5. **Perfiles sin reinicio (T0.I6-A)**: crear, modificar, duplicar o eliminar
   un perfil en el estudio: el selector «Perfil a lanzar» del supervisor se
   refleja SIN reiniciar la aplicación (y «Actualizar» también re-lee la
   lista). El campo «Perfil lanzado» del Workspace nombra el perfil del
   servicio en ejecución; el modelo mostrado es el realmente cargado.
6. **Continuación multimodelo (T0.I6-A)**: dentro de una misma conversación,
   enviar un turno, cambiar de modelo (selector) o de perfil lanzado, y enviar
   otro turno. El historial completo se reenvía al nuevo destino; las
   respuestas anteriores conservan su identidad (contenido, perfil, modelo,
   métricas y fechas) y NO se modifican al cambiar el modelo activo.
7. **Persistencia entre reinicios**: cerrar la aplicación y volver a abrirla
   (arranque normal, sin variables). Al iniciar, el listado almacenado se
   carga e hidrata (las conversaciones anteriores aparecen; la selección cae
   en la más reciente). Renombrar y borrar son mutaciones protegidas (la base
   es la fuente de verdad; borrar pide confirmación).
8. **Recuperación de arranque**: con un turno generando, cerrar la app de forma
   abrupta. Al volver a abrir, la recuperación de arranque reconcilia
   automáticamente el turno interrumpido (desenlace `failed`/`interrupted` +
   error declarado de la ruta) preservando el parcial realmente almacenado; el
   estado se exhibe tal cual («Recuperando turnos interrumpidos…» → recuento).
   NO se reenvía nada al motor.
9. **Cancelación**: enviar un mensaje y cancelar (parada local). El terminal
   `cancelled` lo emite el worker al desmontarse; la confirmación conserva el
   parcial. Límite declarado: la cancelación es local y el motor no la confirma
   (no hay confirmación remota de cancelaciones de Basalt: limitación principal
   de cara al cierre de T0).
10. **Exclusividad**: con una instancia activa viva, lanzar una segunda sobre la
    misma base de producción: la segunda no puede abrirla (`storageOccupied`) y
    lo declara con bloqueo honesto. Al morir el proceso dueño, la siguiente
    instancia que arranque abre la base (los datos siguen intactos).
11. **Exclusión de heredados**: con el modo activo, los comandos
    `basalt_chat_send`/`basalt_chat_cancel` y las escrituras `storage_*` se
    rechazan con `protectedModeActive` (no hay ruta alternativa de admisión o
    escritura en esta ejecución).
12. **Reversión temporal**: fijar `$env:LAWA_PROTECTED_WORKSPACE = "0"` y
    reiniciar: la aplicación conserva su comportamiento anterior íntegro (los
    comandos protegidos se rechazan con `protectedModeInactive` y los
    heredados funcionan como siempre). El mecanismo de reversión NO se
    elimina (la arquitectura anterior queda como modo temporal de
    compatibilidad y diagnóstico).
13. **Configuración inválida**: fijar un valor inválido (p. ej.
    `$env:LAWA_PROTECTED_WORKSPACE = "yes"`) y arrancar: el proceso ABORTA
    con el error explícito declarado (`protectedModeInvalid`, en stderr en
    desarrollo): no se monta ninguna arquitectura (ni la protegida ni la
    anterior) en silencio.

## Verificación de la protección frente a recargas (T0.I6-B, WebView real)

Procedimiento exacto para verificar la autoridad del documento desde un
WebView real (la garantía la fija el backend; la UI solo la DECLARA):

1. **Arranque en modo activo (predeterminado)**: arrancar la app de escritorio
   de forma NORMAL (compilación normal, SIN variables de entorno:
   `npm.cmd run tauri -- dev` o build de producción). Verificar en la consola
   del WebView (o en el estado del Workspace) que `protected_status` declara
   `document: "active"` y `reloadInvalidatesAuthority: true`.
2. **Navegación SPA inerte**: navegar por la aplicación (cambiar de página
   dentro del Workspace, abrir/cerrar paneles, activar y desactivar React
   StrictMode en desarrollo): NINGÚN paso debe invalidar la autoridad (la
   navegación interna SPA y el HMR dentro del documento no generan eventos de
   carga de página). El estado debe seguir en `active` y el chat operativo.
3. **Recarga con F5**: con el chat operativo, pulsar F5 (o Ctrl+R) en la
   ventana. La recarga NO se impide (límite declarado: no hay veto previo);
   lo que se verifica es la invalidación:
   - la nueva generación del documento re-inicializa y `protected_status`
     declara ahora `document: "invalidated"`;
   - la puerta del Workspace BLOQUEA el chat («Autoridad protegida
     invalidada») y exige reiniciar completamente la aplicación;
   - cualquier operación del nuevo documento (crear conversación, enviar un
     turno, cancelar) se rechaza con `authorityInvalidated` (cero efectos:
     nada se escribe en la base).
4. **Recarga desde la consola**: en lugar de F5, ejecutar `location.reload()`
   en la consola del WebView: mismo desenlace (mismo canal `ContentLoading`).
5. **Sin re-adquisición automática**: tras la invalidación, recargar de nuevo
   (F5 sucesivos): el estado sigue `invalidated` en cada generación (la
   autoridad no se readquiere: la adquisición es única y terminal). Únicamente
   un reinicio completo del proceso (cerrar y volver a abrir la aplicación)
   restaura una autoridad nueva.
6. **Datos íntegros**: cerrar la app tras la invalidación y volver a abrirla
   (arranque normal): el listado almacenado se hidrata completo (la
   invalidación no borra nada) y la ruta vuelve a operar con autoridad nueva.
7. **Modo de reversión intacto**: con `$env:LAWA_PROTECTED_WORKSPACE = "0"`,
   F5 en la ventana no tiene ningún efecto de ruta (no hay hook registrado ni
   autoridad que invalidar): el comportamiento anterior queda INTACTO.

Hecho de plataforma declarado (verificar en el paso 1): la URL que reporta el
WebView real en la carga inicial debe coincidir con la URL legítima que deriva
Rust de la configuración (`legitimate_document_url`: `devUrl` en desarrollo,
`http://tauri.localhost` en producción Windows). Si no coincidiera, la
política falla en CERRADO (el estado quedaría `invalidated` desde el primer
arranque en modo activo: nunca se abre de más).

## Límites declarados (no tapados)

- **Recargas/sustituciones del documento (CERRADO en T0.I6-B contra la pila
  instalada: tauri 2.12.7, tauri-runtime-wry 2.12.5, wry 0.57.4)**: el hook
  global `tauri::Builder::on_page_load` (alcance de app; aplicado a la ventana
  de configuración en su creación, verificado en tauri 2.12.7 `app.rs` +
  `manager/webview.rs`) observa las cargas de página de la ventana de
  producción: en Windows (WebView2) wry 0.57.4 lo cablea a `ContentLoading`
  (`Started`) y `NavigationCompleted` (`Finished`), que se disparan en TODA
  navegación incluida la recarga. La ruta invalida terminalmente la autoridad
  ante toda carga posterior a la generación inicial legítima
  (`reloadInvalidatesAuthority: true`) y rechaza las operaciones tardías bajo
  la misma toma de bloqueo del ciclo de vida del documento. La investigación
  de T0.I6-A había examinado solo la adjunción EN TIEMPO DE EJECUCIÓN a la
  ventana ya creada (imposible) y los canales por ventana (solo de
  construcción); el hook global de construcción sí existe y se usa.
- **Límites que persisten tras T0.I6-B (declarados, no tapados)**:
  - **No hay veto previo de la recarga**: no existe un `on_navigation` de
    alcance de app en la pila instalada (y parchear la pila está prohibido);
    la recarga se compromete y lo que se garantiza es la invalidación
    terminal en el primer evento de sustitución (`ContentLoading`, antes de
    que el nuevo documento complete ninguna operación) y el rechazo de todo
    el IPC posterior.
  - **Hueco FIFO con el despacho IPC** (mismo límite declarado que la ruta
    experimental): no hay FIFO cruzado demostrado entre los eventos de
    WebView2 y el despacho de comandos IPC (canales distintos); una
    operación de una generación anterior puede llegar antes que el evento de
    invalidación. La contención la aporta el mutex del ciclo de vida del
    documento (operaciones en vuelo terminan; posteriores se rechazan; la
    invalidación es terminal y no hay re-adquisición que explote).
  - **URL legítima como hecho de plataforma**: qué URL reporta el WebView
    real en la carga inicial exige la validación manual del runbook; si no
    coincidiera con la que deriva Rust de la configuración, la política
    falla en CERRADO (invalidación desde el primer arranque: nunca se abre de
    más).
  - La etiqueta `main` identifica la INSTANCIA de ventana, NO una generación
    JavaScript (una recarga la conserva): la identidad de generación la
    aporta la SECUENCIA de eventos de carga del vigilante (el canal IPC no
    transporta identidad de documento: no se confunden).
- La identidad de una generación JS tampoco es observable por IPC (mismas
  declaraciones que la ruta experimental).
- La cancelación es la del contrato heredado (local, sin confirmación del
  motor): Basalt no expone un endpoint de cancelación ni confirma las que
  acepta; cancelar localmente no demuestra que el motor remoto haya terminado
  efectivamente su generación. **Esta es la limitación real más relevante de
  cara al cierre de T0** (ver la sección de cierre de T0).
- El modo se fija en el arranque y es INMUTABLE durante la ejecución del
  proceso (T0.I6-C: la selección se resuelve una sola vez en `run()`; no hay
  cambio en caliente).
- Las escrituras ya en vuelo no son cancelables (el contrato del gateway no
  tiene `AbortController`).
- El progreso se agrupa con un intervalo fijo (250 ms) y el terminal fuerza su
  asentamiento.
- La detección de modo del frontend es fail-closed (T0.I6-A): un rechazo o
  una forma no reconocida de `protected_status` se declara `error` (no se
  selecciona en silencio la arquitectura antigua) y bloquea las operaciones
  incompatibles hasta un reinicio explícito. Fuera del runtime de Tauri (no
  hay transporte IPC) rige el modo anterior con degradación honesta.

## Pruebas automáticas

- **Rust protegida** (`src-tauri/src/protected/tests.rs`, 30 pruebas): bases
  temporales aisladas por prueba + el motor HTTP/SSE compartido (`turns/engine`,
  loopback efímero), jamás la base real. Cubre la selección
  de modo por entorno (T0.I6-C: predeterminado activo, activación explícita
  `1`/`true`, reversión explícita `0`/`false`, valores inválidos con error
  declarado y SIN fallback silencioso —incluida la regresión de que una
  variable con texto NO Unicode es configuración inválida explícita y solo la
  ausencia activa el defecto—, exclusión de heredados bajo el
  comportamiento predeterminado, ciclo de vida del documento (incluida la
  declaración de recarga de T0.I6-A, la invalidación por sustitución de
  T0.I6-B y su regencia con la configuración predeterminada), exclusión de
  heredados, procedencia de
  ventana, resolución de destino fail-closed, exclusividad del almacén, flujo
  vertical (admisión → progreso → terminal → confirmación), historial
  conversacional, integridad multimodelo (identidad histórica, perfil por
  turno, métricas independientes, historial reenviado y no contaminación —
  T0.I6-A), cancelación, muerte del consumidor, manager compartido,
  recuperación de arranque preservante, linearización con la recuperación y,
  de T0.I6-B (8 pruebas): carga inicial legítima inerte, recarga →
  invalidación terminal + rechazo de operaciones tardías con cero efectos, URL
  ajena antes/después de la generación inicial, fail-closed antes del cableado
  y sin URL legítima, enlace por canal secundario, terminalidad sin
  re-adquisición y atomicidad frente a lectores concurrentes.
- **Rust experimental** (conservación, T0.I6-C): además de su suite completa,
  la prueba `la_variable_de_la_ruta_protegida_no_altera_la_seleccion_experimental`
  verifica que la compilación experimental ignora `LAWA_PROTECTED_WORKSPACE`
  (su modo obedece solo `LAWA_EXPERIMENTAL_PERSISTENT`).
- **TS protegida** (56 pruebas): `protectedIpc.test.ts` (mapeo, guardas —incluida
  la declaración de recarga—, transporte, operaciones), `protectedWorkspace.test.ts`
  (integración del runtime con el perfil del supervisor, confirmación automática,
  recuperación, cancelación, gestión de conversaciones, sustitución del documento
  y continuidad multimodelo — T0.I6-A) y `protectedWorkspaceStore.test.tsx`
  (detección de modo fail-closed, single-flight, singleton y StrictMode). Los
  fixtures/guardas declaran `reloadInvalidatesAuthority: true` (cambio de
  comportamiento DECLARADO en T0.I6-B; la guarda sigue exigiendo la presencia
  del campo). La detección de modo del frontend no cambia con T0.I6-C (el modo
  lo DECLARA el backend en su estado).
- **Suites existentes completas (tras T0.I6-C)**: Rust normal 610 + 2 ignoradas,
  Rust experimental 627 + 3 ignoradas, TS 633. `npm run build`, `cargo fmt --check`,
  `cargo check` en ambos modos y `git diff --check` limpios.

Ejecutar las suites con la convención del proyecto (`--test-threads=1` para las
de Rust):

```powershell
# Rust normal (ruta protegida incluida)
cd src-tauri
cargo test --lib -- --test-threads=1

# Rust experimental (feature experimental-ipc)
cargo test --features experimental-ipc --lib -- --test-threads=1
```

```powershell
# TypeScript (raíz del repositorio)
npm.cmd run test
```
