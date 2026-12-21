# Nexus Echo

**EN** / [ES](README.es.md)

Nexus Echo helps you prepare an agenda, follow a conversation and check the evidence before recording an agreement. The main application is a **Windows x64 desktop pilot built with Rust and GPUI 0.3.0**. This repository also includes the earlier browser implementation.

**Interface language** · Choose **EN** or **ES** in the main window. Changes apply immediately to the desktop interface and are saved in the current profile. New profiles start in Spanish. The choice does not translate transcripts, client records or provider responses, or change speech and transcription settings.

[Windows quick start](#windows-quick-start) · [Architecture](#architecture) · [Privacy](#privacy-and-credentials) · [Tests](#tests-and-validation) · [Web version](#web-version)

## Meeting workflow

1. **Prepare.** Choose a client or create a record. Review verified notes, set an objective and load the agenda. Select a window and microphone, run the eight-second audio check and confirm permissions.
2. **In meeting.** The compact panel shows agenda progress and one suggestion at a time. Rate it, mark it resolved or move on. Manually correct progress when needed.
3. **Recover.** The capture process saves segments and tracks completed writes. After an interruption, recovery attempts to preserve verified segments. Gaps may contain missing audio or transcript text.
4. **Review.** Find a phrase, jump to its timestamp and compare a proposed commitment with the recording. Verify the relevant turn before saving a client note. Suggestions alone do not establish an agreement.

For example, if a participant says “We need this before January,” mark timing as partially covered, ask for a specific date and check the response before exporting agreements. Try the [sample agenda](examples/pauta-demo.json) with fictional data.

## macOS development build

Use a graphical session on macOS 14.2 or newer with Xcode, Node.js 24, Rust via rustup and FFmpeg including FFprobe and FFplay (`brew install ffmpeg`).

```sh
npm run doctor:desktop
npm run dev:desktop
```

Use `npm run build:mac` to build without launching, then `npm run test:mac` to check the ad hoc signature, helper startup, client memory, synthetic recording recovery and server restart. The development bundle at `artifacts/Nexus Echo.app` uses local Node and Homebrew paths. The default profile is `~/Library/Application Support/Nexus Echo/v2`. Override it with `GPUI_EVAL_PROFILE` when launching from the terminal. Use `npm run dev:web` for the separate browser version.

The Swift helper targets one selected window and the default microphone. Audio from the selected app is experimental and off by default. See the [calendar, CRM and packaging guide in Spanish](docs/mac-pilot.md). Use a test window without personal data for [manual checks](tmp/nexus-echo/MACOS-STATUS.md).

## Windows quick start

Use a graphical Windows session with Git, Node.js 24, Rust via [rustup](https://rust-lang.org/tools/install/), Visual Studio Build Tools with **Desktop development with C++**, Windows SDK and FFmpeg, FFprobe and FFplay on PATH. The project pins Rust 1.100.1. Video review uses Windows PowerShell and WPF. The first build downloads dependencies.

Run these commands from the repository root in PowerShell.

~~~powershell
node --version
cargo --version
ffmpeg -version
ffprobe -version
ffplay -version
$env:GPUI_EVAL_PROFILE = Join-Path $env:LOCALAPPDATA 'NexusEcho\prueba'
node scripts/pilot-desktop.mjs
~~~

The launcher builds four executables, prepares the local server and opens the desktop window. You can open the pilot without a provider key. Remote transcription and AI services need separate configuration. Try a test window without third-party data first. To build without launching, run the following command.

~~~powershell
node scripts/pilot-desktop.mjs --build-only
~~~

### Lower-memory capture

Close the app and run the following commands in a new terminal.

~~~powershell
$env:MC_EXPERIMENTAL_ENCODER = 'pipe'
node scripts/pilot-desktop.mjs
~~~

This experimental mode pipes frames to FFmpeg. To return to standard capture, close the app and run **Remove-Item Env:MC_EXPERIMENTAL_ENCODER** in that terminal before restarting. This setting is scoped to the terminal session.

### Create a portable folder

After building, choose an output folder that does not already exist.

~~~powershell
node scripts/package-pilot.mjs artifacts/Nexus-Echo-EN-ES
node scripts/package-pilot.mjs artifacts/Nexus-Echo-EN-ES --verify
~~~

Keep all files together. Start **nexus-echo.exe** or **Nexus-Echo-eficiente.cmd** from that folder. The unsigned bundle requires the external runtimes. See the [startup and profile guide](docs/copiloto-v2/ARRANQUE.md).

## Architecture

| Component | Responsibility | Source |
|---|---|---|
| GPUI | Windows, agenda, shortcuts, session state and review | [Desktop](tmp/nexus-echo/src/) and [language preferences](tmp/nexus-echo/src/i18n.rs) |
| capture-worker | Capture, synchronization, segments and MP4 export | [Capture](tmp/nexus-echo/src/capture/) and [recordings](tmp/nexus-echo/src/recording/) |
| pilot | Local server, events, sessions and provider integrations | [Rust server](rust/app/) |
| codex-notices | Background notifications | [Rust application](rust/app/) |
| Client memory | Local SQLite operations through Node 24 | [Memory module](tmp/nexus-echo/client_memory.mjs) |
| Optional services | Speech recognition and synthesis for supported workflows | [Python services](services/) |

**Keep tmp/nexus-echo when cleaning builds.** This directory contains required source files. The npm commands below start the web server. Use the GPUI launcher for the desktop app.

## Privacy and credentials

- Obtain permission before capturing a meeting or sharing information with third parties. Select only the window you need.
- The default portable profile lives in `%LOCALAPPDATA%\NexusEcho\v2`. Keep test profiles, recordings, transcripts and backups in private folders outside the repository.
- Depending on the provider, audio, text or meeting context may leave the device and incur charges. Experimental native transcription requires an explicit profile, in-app authorization and `GPUI_EVAL_NATIVE_TRANSCRIPTION=1`.
- For web configuration, use a local copy of [.env.example](.env.example). Keep keys out of code, screenshots and bug reports. Treat `.env` and `.env.credentials` as sensitive.
- Review staged files before publishing. The scanner checks Git objects for patterns, binaries and private paths without printing matched values. It can miss secrets. If a key is exposed, revoke or rotate it immediately and review repository history.

~~~sh
git diff --cached --stat
node scripts/check-public.mjs
~~~

## Tests and validation

Run from the repository root after installing the quick-start prerequisites.

~~~powershell
cargo build --locked --manifest-path tmp/nexus-echo/Cargo.toml --bin capture-worker
cargo test --locked --manifest-path tmp/nexus-echo/Cargo.toml
cargo test --locked --manifest-path rust/app/Cargo.toml --lib --bin pilot
node --test tmp/nexus-echo/client_memory.test.mjs
node scripts/test-pilot-synthetic.mjs
~~~

The synthetic scenario exercises the UI, worker, server and client memory. The language test clicks EN and ES, reloads the preference and checks that meeting data stays intact. Hardware tests run separately.

A 60-second Windows test measured 76.03 MiB peak private memory at idle and 164.59 MiB during lower-memory capture. The synthetic window was 640 × 360 at 15 fps without AI inference. Capture exceeded the 150 MiB target. Results may differ on a high-resolution video call.

Real meetings, human evaluation of suggestions, the full performance protocol and physical macOS testing remain open. See the Spanish [specification](docs/copiloto-v2/SPEC.md), [validation report](docs/copiloto-v2/VALIDACION.md) and [phase measurements](docs/copiloto-v2/recursos.json).

### Troubleshooting

| Symptom | What to check |
|---|---|
| Cargo linker error | Check C++ tools and Windows SDK, then open a fresh terminal. |
| Video export fails | Check FFmpeg, FFprobe and free disk space. Keep the segments until you verify the MP4. |
| Client notes missing | Check Node version, active profile, selected client and note verification. |
| No microphone level | Check Windows permissions and the selected device before starting. |

## License

The project is marked **UNLICENSED**. Publication does not grant a general license to reuse the original code. Third-party components retain their own licenses. See [third-party notices](THIRD_PARTY_NOTICES.md).

## Web version

The following instructions cover the earlier browser app. It uses Chrome or Edge and stores video in the browser. The desktop language switch does not control this interface. Spanish button labels below match the web UI.

### Features

The web app stores agenda objectives, conversation context and agreements per meeting. It transcribes microphone and participant audio separately and supports OpenAI API or a Codex CLI session for reasoning. A suggestion remains visible until you select **Ver siguiente consejo**, with priority for critical alerts. The app remembers the selected microphone and offers an eight-second local test. Start recording with **Empezar reunión**, then review the transcript and download a WebM. Kokoro speech is optional.

### Requirements and installation

Install Node.js 22 or 24 with npm, Rust 1.100.1 and the Windows build tools described above. Use desktop Chrome or Edge with microphone and screen/audio permissions. Optional local services require Python 3.12 and disk space for models. Whisper supports CPU and requires a compatible CUDA setup for GPU use. The source ZIP excludes compiled Node bindings.

~~~sh
npm ci
npm run setup
~~~

Setup creates working folders and copies the template only if `.env` does not exist. Edit that file for one of the following profiles.

#### Profile A · OpenAI API

~~~dotenv
COPILOT_BRAIN=openai
COPILOT_TRANSCRIPTION=realtime
OPENAI_API_KEY=
COPILOT_OPENAI_MODEL=gpt-6.1-terra
COPILOT_OPENAI_DEEP_MODEL=gpt-6.1-terra
~~~

Set the API key locally. This profile requires API credit and access to the selected models. The original prototype uses `gpt-live-transcribe` for transcription and `gpt-live-1.1` with delegated reasoning for the separate `/live-lab` experiment. Replace sample identifiers with compatible ones available to your account. Mock tests do not verify access. The app does not silently switch providers.

#### Profile B · ChatGPT subscription and local transcription

Install the [Codex CLI](https://developers.openai.com/codex/cli/), run `codex login` and sign in with ChatGPT.

~~~dotenv
COPILOT_BRAIN=codex
COPILOT_TRANSCRIPTION=whisper
OPENAI_API_KEY=
~~~

Reasoning uses your Codex session and its limits. Set `COPILOT_CODEX_MODEL` to override the session default. A ChatGPT subscription does not supply a Realtime API key, so this profile uses local Whisper.

Create a virtual environment once.

~~~sh
python -m venv .venv
~~~

Activate it in PowerShell.

~~~powershell
.venv\Scripts\Activate.ps1
~~~

On macOS or Linux, use the shell activation script.

~~~sh
source .venv/bin/activate
~~~

Install and run Whisper in a separate terminal.

~~~sh
python -m pip install -r services/requirements-stt.txt
python services/transcription.py
~~~

The first run downloads the small model. The default is CPU/int8. Set `WHISPER_MODEL_SIZE`, `WHISPER_DEVICE`, `WHISPER_COMPUTE_TYPE` and `WHISPER_LANGUAGE` as needed. Saved settings take precedence at startup. The server checks `GET /health` and uses `POST /transcribe` with separate channels. There is no biometric identification or voice enrollment.

#### Optional speech

Activate the Python environment in another terminal and start Kokoro.

~~~sh
python -m pip install -r services/requirements-tts.txt
python services/tts.py
~~~

Kokoro defaults to the Spanish voice `em_alex` at `127.0.0.1:15002`. See the [Kokoro guide](https://github.com/hexgrad/kokoro) for phonemizer dependencies. First launch downloads and warms up the model. Written suggestions remain available without speech. **Escuchar este consejo** requires a speech service.

### Run the web app

~~~sh
npm run dev
~~~

Open **http://localhost:3003/**. Realtime audio checks the exact origin, so use localhost consistently. Avoid network IPs and opening HTML files directly.

For a compiled build, run the following commands.

~~~sh
npm run build
npm start
~~~

The browser remembers whether you completed or skipped the three-step tour. During a call, **Editar pauta** changes objectives without stopping capture. **Preparar mi respuesta** lets you edit and copy a suggestion. Drafts expire when the tab closes or reloads.

1. Select **Tu micrófono**, click **Probar micrófono** and check the meter.
2. Load an agenda or set objectives. Copy `examples/pauta-demo.json` into `Pautas/` and search for “Cliente de demostración” to try the example.
3. Select **Empezar reunión** and share the meeting screen or tab with audio.
4. Confirm **Grabando** appears. Check source and storage errors if startup fails.
5. Select **Detener y guardar** or end the meeting, then download the WebM.

Pausing saves the current segment. Resuming starts a new recording. **Recuperar grabaciones guardadas** can only recover chunks saved in the same browser and origin. It cannot restore video from before recording started.

### Audio, storage and privacy

Share the meeting tab with audio to separate it from assistant speech. When sharing system audio, assistant speech is muted during recording. Use headphones to avoid microphone feedback. Capture requires a user action and starts with **Empezar reunión**.

Git excludes private environment files, data, personal agendas, certificates, logs and recordings. Meeting data lives in `data/` and custom agendas in `Pautas/`. Browser videos live in IndexedDB. Download a copy before clearing site data. The microphone test is neither recorded nor transcribed.

OpenAI can receive audio for transcription and context for inference. Codex sends text to the service associated with your session. The server listens on loopback for one local user. It has no multiuser authentication. Keep it off the public internet.

### Development checks

~~~sh
npm run doctor
npm run check
npm run build
~~~

The doctor command reports configuration and availability without showing keys or running paid inference. The check command runs TypeScript checks, mock-provider tests and distribution checks without real microphones or keys. GitHub Actions defines a Windows/Linux and Node 22/24 matrix. Remote CI still needs verification.

See the [pilot checklist](docs/review-before-pilot.md), [architecture](docs/architecture.md), [validation](docs/validation.md) and [third-party notices](THIRD_PARTY_NOTICES.md).

### Native Rust modules

The TypeScript implementation uses twelve Rust N-API modules for advice, agendas, reviews, storage, protocols and events. `npm run native:build` builds pinned dependencies. Run `npm run native:check` for Cargo checks. `RUST_ANYTHING_MODE=old` enables the TypeScript path for diagnostics.

### Browser credentials

Open **http://localhost:3003/settings** or use HTTPS if TLS is enabled. Save, replace or remove OpenAI and OpenRouter keys. The page indicates whether a key is saved or active without returning the key. Saving does not validate keys or make paid calls. Restart after each change.

Keys in `.env.credentials` override environment variables and `.env` at startup. Removing a saved key may reactivate an environment key. Remove all copies to disable it. The file is plaintext, excluded from Git and source exports. Unix uses mode 0600. Windows inherits directory permissions. Protect backups and account access. Other processes under the same account may read the file. Codex and Claude CLI use their own sessions. Whisper, Kokoro and Ollama need no keys here.

### Reasoning models

Choose or enter model IDs for OpenAI, OpenRouter, Codex, Claude CLI or Ollama in Settings. OpenAI, Codex and Claude CLI have separate suggestion and deep-analysis fields. Save, restart and select the provider on the main screen. `.env.models` overrides environment settings and is excluded from Git and exports. **Quitar ajuste** restores the environment or default value after restart.

For local reasoning, install [Ollama](https://ollama.com/download), download a compatible model with a command such as `ollama pull llama3.2:3b`, enter its ID and select **Local**. Other examples include `qwen3:4b` and `gemma3:4b`. Downloads need network access and disk space. Performance depends on your hardware. Settings do not download or validate models. For local inference, choose a downloaded model and a local server. Select Whisper separately for local transcription.

API access, charges and compatibility depend on the provider and account. Codex and Claude CLI use their own sessions. Failed requests do not trigger an automatic switch to another provider.

### Transcription and speech

Under **Configuración → Transcripción y voz**, choose Whisper or Realtime. Configure Whisper model, language, device and precision. Select a compatible Kokoro voice, language code and speed. Restart the relevant Python service. Saved settings override terminal variables. Use the same custom `COPILOT_ROOT` in both terminals.

Realtime transcribes meetings. Live Lab handles conversation at `/live-lab`. Restart the app after changes. Saving a model ID does not check account access. Settings fetch the OpenAI or OpenRouter catalog with the server-side key. Suggestions, deep analysis, Live and Realtime transcription have separate selectors. Compatibility is checked on use. Default ports are 15003 for Whisper and 15002 for Kokoro.
