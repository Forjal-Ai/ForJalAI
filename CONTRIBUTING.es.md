# Cómo contribuir

[English](CONTRIBUTING.md) · **Español**

*El código, sus comentarios y los documentos de `docs/` están en español. Las incidencias y los cambios pueden venir en español o en inglés.*

## 0. Para empezar

ForJalAI es una aplicación de Tauri 2: la lógica, en Rust (`src-tauri/`), y lo que se ve, en React y TypeScript (`src/`). Las conversaciones se guardan en SQLite. Los motores son programas aparte que ForJalAI descarga, arranca y para. Por qué cada cosa es como es está en [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md), en decisiones numeradas.

Hace falta:

- Windows 11, o 10.
- [Rust](https://rustup.rs/), probado con el 1.100 (edición 2024).
- [Node.js](https://nodejs.org/) LTS o posterior, probado con el 26.
- «Visual Studio C++ Build Tools» y WebView2. Para hacer el instalador, la 14.40 o una posterior: lleva sus bibliotecas, que llama.cpp necesita.
- Ninguna tarjeta gráfica, ni para programar ni para pasar las pruebas.

```bash
npm install         # las dependencias de la interfaz
npm run tauri dev   # la aplicación completa, en desarrollo
npm test            # las pruebas de la interfaz
npm run installer   # el instalador de Windows, en src-tauri/target/release/bundle/nsis
npm run licenses    # las licencias de terceros, tras cambiar una dependencia
npm run idle-memory # avisa si la aplicación abierta y en reposo pasa de 250 MB
```

Reglas para cualquier cambio en ForJalAI. Si una petición concreta choca con ellas, se habla antes de actuar.

## 1. Método

- **Fases pequeñas y verificables.** Cada cambio debe poder comprobarse con un criterio objetivo antes de pasar al siguiente.
- **Documentar las decisiones técnicas.** Las que tienen impacto a largo plazo se registran en `docs/ARCHITECTURE.md`.
- **Decir los errores y las limitaciones.** Nunca se ocultan fallos, arreglos temporales ni deudas técnicas.

## 2. Arquitectura

- **Modular.** Cada módulo cumple una única responsabilidad y se comunica mediante interfaces explícitas.
- **Interfaz, lógica y procesos, separados:**
  - Interfaz: React y TypeScript (`src/`), sin lógica de negocio.
  - Lógica: Rust en el backend de Tauri (`src-tauri/src/`), organizada por dominio.
  - Procesos: una capa dedicada para lanzar, vigilar y detener programas externos (motores, Python, utilidades).

## 3. Código

- **TypeScript con tipado estricto.** `strict: true` sigue activo; nada de `any` implícito, y el explícito, solo justificado.
- **Sin dependencias innecesarias.** Cada una nueva (npm o crates) se justifica: qué resuelve, tamaño, mantenimiento y alternativa descartada. Después, `npm run licenses`.
- **Sin sobreingeniería.** La solución más simple que cumpla lo pedido; se abstrae cuando existe una segunda implementación real.

## 4. Seguridad, estabilidad y recursos

- **Primero, seguridad, estabilidad y bajo consumo.** Sin fugas de procesos, sin hilos huérfanos, sin lecturas agresivas de la tarjeta o del disco. Un proceso externo debe poder terminarse siempre.
- **Los motores externos no se modifican.** Basalt, Strata, llama.cpp y cualquier otro se usan tal cual.
- **Los permisos y la configuración de seguridad de Tauri** (`capabilities/`, la CSP y lo relativo a seguridad de `tauri.conf.json`) no cambian sin acordarlo antes y revisar los riesgos.

## 5. Datos y pruebas

- **Los datos simulados no se presentan como reales.** Toda pantalla o cifra de ejemplo se etiqueta como tal hasta sustituirla.
- **Una prueba no se cambia solo para que pase.** Si falla, se corrige el código o se explica por qué la prueba era incorrecta. Nunca se borra ni se suaviza para tapar un fallo.

## 6. Antes de enviar un cambio

```bash
npx tsc --noEmit
npm test
cd src-tauri
cargo fmt --check
cargo test --lib -- --test-threads=1
```

## 7. Publicar una versión

1. Subir la versión en `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` y `package.json`.
2. Pasar también las pruebas que preguntan a GitHub por las listas de verdad: `cargo test --lib las_listas_de_verdad -- --ignored --nocapture`.
3. `npm run installer`. Al acabar dice dónde está el instalador y su SHA-256.
4. Probarlo en un Windows limpio (el «Espacio aislado» vale): instalar, actualizar desde la versión anterior y desinstalar.
5. Publicarla en GitHub como versión normal, no como «pre-release», con la etiqueta `v0.2.0` y el instalador `…_0.2.0_x64-setup.exe` tal como sale: los dos números tienen que coincidir. Así la encuentran las que ya están instaladas (decisión 197).
