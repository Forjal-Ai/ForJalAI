# Contributing

**English** · [Español](CONTRIBUTING.es.md)

*The code, its comments and the documents in `docs/` are in Spanish. Issues and pull requests are welcome in English or in Spanish.*

## 0. Getting started

ForJalAI is a Tauri 2 app: the logic is in Rust (`src-tauri/`), and what you see is in React and TypeScript (`src/`). Conversations are stored in SQLite. The engines are separate programs that ForJalAI downloads, starts and stops. Why each thing is the way it is can be found in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md), as numbered decisions.

You need:

- Windows 11, or 10.
- [Rust](https://rustup.rs/), tested with 1.100 (2024 edition).
- [Node.js](https://nodejs.org/) LTS or later, tested with 26.
- Visual Studio C++ Build Tools and WebView2. To build the installer, version 14.40 or later: the installer carries its libraries, which llama.cpp needs.
- No graphics card, neither to write code nor to run the tests.

```bash
npm install         # the interface's dependencies
npm run tauri dev   # the whole app, in development
npm test            # the interface's tests
npm run installer   # the Windows installer, in src-tauri/target/release/bundle/nsis
npm run licenses    # the third-party licenses, after changing a dependency
npm run idle-memory # warns if the open, idle app goes over 250 MB
```

These are the rules for any change to ForJalAI. If a particular request clashes with them, we talk about it first.

## 1. Method

- **Small steps that can be checked.** Each change must be checkable against an objective criterion before moving on to the next.
- **Write down technical decisions.** Those with a long-term impact go into `docs/ARCHITECTURE.md`.
- **Say what is wrong and what is missing.** Failures, temporary fixes and technical debt are never hidden.

## 2. Architecture

- **Modular.** Each module has a single responsibility and talks to the others through explicit interfaces.
- **Interface, logic and processes, kept apart:**
  - Interface: React and TypeScript (`src/`), with no business logic.
  - Logic: Rust in the Tauri backend (`src-tauri/src/`), organized by domain.
  - Processes: a dedicated layer to start, watch and stop external programs (engines, Python, utilities).

## 3. Code

- **Strictly typed TypeScript.** `strict: true` stays on; no implicit `any`, and an explicit one only with a reason.
- **No unnecessary dependencies.** Each new one (npm or crates) is justified: what it solves, its size, its maintenance and the alternative that was ruled out. Then, `npm run licenses`.
- **No over-engineering.** The simplest solution that does what was asked; abstract only when there is a real second implementation.

## 4. Security, stability and resources

- **Security, stability and low consumption come first.** No leaked processes, no orphan threads, no aggressive reads of the card or the disk. It must always be possible to end an external process.
- **External engines are not modified.** Basalt, Strata, llama.cpp and any other are used as they are.
- **Tauri's permissions and security settings** (`capabilities/`, the CSP and the security part of `tauri.conf.json`) do not change without agreeing on it first and going over the risks.

## 5. Data and tests

- **Simulated data is never shown as real.** Any screen or figure used as an example is labelled as such until it is replaced.
- **A test is not changed just to make it pass.** If it fails, fix the code or explain why the test was wrong. Never delete it or soften it to cover up a failure.

## 6. Before sending a change

```bash
npx tsc --noEmit
npm test
cd src-tauri
cargo fmt --check
cargo test --lib -- --test-threads=1
```

## 7. Releasing a version

1. Raise the version in `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` and `package.json`.
2. Also run the tests that ask GitHub for the real lists: `cargo test --lib las_listas_de_verdad -- --ignored --nocapture`.
3. `npm run installer`. When it finishes, it says where the installer is and its SHA-256.
4. Try it on a clean Windows (Windows Sandbox will do): install it, update from the previous version and uninstall it.
5. Publish it on GitHub as a normal release, not as a pre-release, with the tag `v0.2.0` and the installer `…_0.2.0_x64-setup.exe` exactly as it comes out: the two numbers must match. That is how the copies already installed find it (decision 197).
