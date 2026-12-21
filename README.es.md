# Nexus Echo

[EN](README.md) / **ES**

Asistente de reuniones que permite preparar una pauta, consultar la conversación mientras ocurre y volver a la evidencia antes de registrar un acuerdo. El proyecto principal es un **piloto de escritorio para Windows x64 escrito en Rust con GPUI 0.3.0**. Incluye también la implementación web anterior para quienes quieran ejecutarla o estudiar sus integraciones.

**Copiloto en la barra** · En macOS, busca la onda en la barra de menús. En Windows, búscala en la bandeja del sistema junto al reloj. Haz clic para mostrar u ocultar el copiloto, incluso si está fijado. El clic derecho muestra las acciones rápidas. Puedes fijar el panel para mantenerlo visible. Al cerrar la ventana principal, la app sigue disponible por defecto. Para terminar, elige **Salir de Nexus Echo** en el menú del icono una vez detenida la captura.

En **Configuración → General** puedes ajustar el funcionamiento en segundo plano, los avisos de reuniones ya cargadas y el inicio de sesión del equipo. El inicio automático y el atajo global (⌘ ⇧ Espacio en Mac o Ctrl + Mayús + Espacio en Windows) vienen desactivados. Ocultar el contenido del panel conserva la captura en curso. Para finalizarla, usa **Detener captura**.

**Idioma de interfaz** · Elige **EN** o **ES** en la ventana principal. La app cambia de idioma al instante y guarda la preferencia en el perfil. Los perfiles nuevos comienzan en español. La selección no traduce transcripciones, fichas ni respuestas de proveedores, y conserva los ajustes de voz y transcripción. La versión web anterior es independiente.

[Inicio rápido](#inicio-rápido-en-windows) · [Arquitectura](#arquitectura) · [Privacidad](#privacidad-y-credenciales) · [Pruebas](#pruebas-y-validación) · [Versión web](#versión-web)

## Cómo funciona una reunión

1. **Preparar.** Selecciona un cliente o crea una ficha. Define el objetivo, revisa antecedentes validados y prepara la pauta. Elige la ventana y el micrófono. Comprueba el nivel de audio durante ocho segundos y revisa los permisos antes de grabar.
2. **Acompañar.** El panel compacto muestra el avance de los temas y una sugerencia a la vez. Puedes pasar a otra, marcar el asunto como resuelto o calificar su utilidad. La pauta permite corregir manualmente el estado pendiente, parcial o cubierto.
3. **Recuperar.** El proceso de captura guarda segmentos y registra cuáles se completaron. Si la sesión se interrumpe, la recuperación intenta conservar la parte verificable. Los intervalos perdidos pueden quedar sin audio o sin texto.
4. **Revisar.** Busca una frase, vuelve al instante asociado y contrasta las propuestas con la grabación. Valida la intervención antes de guardarla en la ficha. Una sugerencia automática por sí sola no confirma un compromiso del cliente.

Por ejemplo, si alguien dice «Necesitamos entregar antes de enero», puedes dejar el plazo como parcial, preguntar por una fecha concreta y revisar la respuesta antes de exportar los acuerdos. Para experimentar utiliza información ficticia como la [pauta de ejemplo](examples/pauta-demo.json).

## Inicio rápido en macOS

La versión de desarrollo usa GPUI y un proceso Swift para elegir una ventana y grabar el micrófono predeterminado. Requiere macOS 14.2 o posterior, una sesión gráfica, Xcode con el SDK de macOS, Node.js 24, Rust mediante rustup y FFmpeg con FFprobe y FFplay (`brew install ffmpeg`). La primera compilación descarga las dependencias de Cargo.

```sh
npm run doctor:desktop
npm run dev:desktop
```

Para compilar sin abrir la ventana, usa `npm run build:mac`. Genera `artifacts/Nexus Echo.app` con firma ad hoc y rutas locales para Node y Homebrew. Es una compilación de desarrollo para este equipo. Para verificar la firma, el inicio de los procesos, la memoria local, la recuperación de grabaciones sintéticas y el reinicio del servidor, ejecuta `npm run test:mac` después de compilar.

El perfil se guarda en `~/Library/Application Support/Nexus Echo/v2`. Puedes elegir otro directorio con `GPUI_EVAL_PROFILE` antes de abrir la app desde la terminal. La versión web se inicia con `npm run dev:web` y mantiene su propia configuración.

El audio de la aplicación seleccionada es experimental y se activa antes de elegir ventana. Consulta la [guía de calendario, CRM, audio y empaquetado](docs/mac-pilot.md). Para comprobar los permisos, usa una ventana de prueba sin datos personales y confirma la grabación solo cuando estés listo. Consulta la [matriz de validación en Mac](tmp/nexus-echo/MACOS-STATUS.md).

## Inicio rápido en Windows

Se necesita una sesión gráfica, Git, Node.js 24, Rust mediante [rustup](https://rust-lang.org/tools/install/), Visual Studio Build Tools con **Desarrollo para el escritorio con C++**, Windows SDK y FFmpeg con FFprobe y FFplay en el PATH. El proyecto fija Rust 1.100.1. La revisión de video usa Windows PowerShell y WPF. La primera compilación descarga dependencias y puede tardar varios minutos.

Desde la raíz del repositorio, ejecuta en PowerShell los siguientes comandos.

~~~powershell
node --version
cargo --version
ffmpeg -version
ffprobe -version
ffplay -version
$env:GPUI_EVAL_PROFILE = Join-Path $env:LOCALAPPDATA 'NexusEcho\prueba'
node scripts/pilot-desktop.mjs
~~~

El lanzador compila los cuatro ejecutables, prepara el servidor y abre la interfaz. Puedes abrir el piloto sin introducir una clave de proveedor. La transcripción remota y las funciones de IA requieren configuración adicional. Empieza con una ventana de prueba, sin datos de terceros. Si quieres compilar sin abrir la interfaz, usa el siguiente comando.

~~~powershell
node scripts/pilot-desktop.mjs --build-only
~~~

### Captura de consumo reducido

Con la aplicación cerrada, inicia el piloto desde una terminal nueva.

~~~powershell
$env:MC_EXPERIMENTAL_ENCODER = 'pipe'
node scripts/pilot-desktop.mjs
~~~

Esta opción experimental envía fotogramas a FFmpeg por una tubería. Para restaurar el modo estándar, cierra la aplicación y ejecuta **Remove-Item Env:MC_EXPERIMENTAL_ENCODER** en esa terminal antes de iniciar de nuevo. El cambio no modifica la configuración global del equipo.

### Crear una carpeta portable

Después de compilar, elige una carpeta de destino que todavía no exista.

~~~powershell
node scripts/package-pilot.mjs artifacts/Nexus-Echo-EN-ES
node scripts/package-pilot.mjs artifacts/Nexus-Echo-EN-ES --verify
~~~

Abre **nexus-echo.exe** o **Nexus-Echo-eficiente.cmd** dentro de la carpeta generada. Conserva los archivos juntos. La distribución requiere los runtimes externos y carece de firma. Consulta la [guía de arranque y perfiles](docs/copiloto-v2/ARRANQUE.md).

## Arquitectura

| Componente | Responsabilidad | Código |
|---|---|---|
| Interfaz GPUI | Ventanas, pauta, atajos, estado de la sesión y revisión | [Piloto nativo](tmp/nexus-echo/src/) |
| capture-worker | Captura, sincronización temporal, segmentos y exportación MP4 | [Captura](tmp/nexus-echo/src/capture/) y [grabaciones](tmp/nexus-echo/src/recording/) |
| pilot | Servidor local, eventos, sesiones y conexión con proveedores | [Servidor Rust](rust/app/) |
| codex-notices | Proceso auxiliar de avisos | [Aplicación Rust](rust/app/) |
| Memoria por cliente | Operaciones locales sobre SQLite a través de Node 24 | [Módulo de memoria](tmp/nexus-echo/client_memory.mjs) |
| Servicios opcionales | Transcripción y síntesis de voz para los flujos compatibles | [Servicios Python](services/) |

Aunque su nombre incluye tmp, **tmp/nexus-echo** contiene código fuente necesario. No borres esa carpeta al limpiar las compilaciones. Los comandos de npm descritos en la sección web arrancan el servidor y no sustituyen al lanzador GPUI.

## Privacidad y credenciales

En la aplicación de escritorio empaquetada, usa [Configuración → Cuentas de IA](docs/cuentas-ia.md) para conectar ChatGPT, OpenRouter, OpenAI API u Ollama.

- Solicita autorización para capturar la reunión y para transmitir información a terceros. Selecciona únicamente la ventana necesaria.
- El perfil portable predeterminado se guarda en **%LOCALAPPDATA%\NexusEcho\v2**. Utiliza un directorio privado fuera del repositorio para perfiles de prueba, grabaciones, transcripciones y copias de seguridad.
- El almacenamiento local no garantiza que todo el procesamiento sea local. Dependiendo del proveedor, el audio, la transcripción o el contexto pueden salir del equipo y generar cargos. La transcripción nativa experimental requiere un perfil explícito, autorización en la interfaz y la variable **GPUI_EVAL_NATIVE_TRANSCRIPTION=1**.
- Para la configuración web utiliza una copia local de [.env.example](.env.example). Mantén las claves fuera del código, de las capturas de pantalla y de los informes de errores. Trata **.env** y **.env.credentials** como archivos sensibles.
- Antes de publicar, revisa el índice con los comandos siguientes. El comprobador examina los objetos preparados por Git, rechaza binarios y rutas privadas y evita imprimir los valores detectados. La detección por patrones tiene límites. Si se expone una clave, revócala o rótala de inmediato y revisa el historial.

~~~sh
git diff --cached --stat
node scripts/check-public.mjs
~~~

## Pruebas y validación

Con las herramientas del inicio rápido instaladas, ejecuta las pruebas desde la raíz.

~~~powershell
cargo build --locked --manifest-path tmp/nexus-echo/Cargo.toml --bin capture-worker
cargo test --locked --manifest-path tmp/nexus-echo/Cargo.toml
cargo test --locked --manifest-path rust/app/Cargo.toml --lib --bin pilot
node --test tmp/nexus-echo/client_memory.test.mjs
node scripts/test-pilot-synthetic.mjs
~~~

El escenario sintético recorre la interfaz, el worker, el servidor y la memoria de clientes. Las pruebas opcionales con dispositivos reales son independientes. En Windows se observaron 76,03 MiB de memoria privada máxima en reposo y 164,59 MiB durante una captura sintética de 60 segundos en modo eficiente. El video de prueba era de 640 × 360 a 15 fps, sin inferencia. El pico supera la meta de 150 MiB. Las mediciones no predicen el rendimiento en una videollamada de alta resolución.

Quedan pendientes la validación en reuniones reales, la evaluación humana de los consejos, el protocolo completo de rendimiento y la validación física de macOS. Consulta la [especificación](docs/copiloto-v2/SPEC.md), el [informe de pruebas](docs/copiloto-v2/VALIDACION.md) y los [resultados por fase](docs/copiloto-v2/recursos.json).

### Problemas frecuentes

| Síntoma | Comprobación |
|---|---|
| Cargo falla al enlazar | Verifica las herramientas C++ y el SDK de Windows. Abre otra terminal tras instalarlos. |
| No se exporta el video | Comprueba que FFmpeg y FFprobe estén disponibles en la terminal de lanzamiento y que haya espacio para el archivo final. Conserva los segmentos hasta verificar el MP4. |
| No aparecen antecedentes | Comprueba la versión de Node, el perfil activo, la ficha elegida y que se haya validado la intervención. |
| El micrófono no muestra nivel | Revisa permisos de Windows, dispositivo seleccionado y la prueba previa. Evita iniciar una reunión hasta comprobar la entrada. |

## Licencia

El proyecto está marcado como **UNLICENSED**. Su publicación no incluye una licencia general de reutilización del código propio. Las dependencias y componentes de terceros conservan sus respectivas licencias. Consulta [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

## Versión web

Las instrucciones restantes corresponden a la implementación de navegador. Esta variante captura desde Chrome o Edge y utiliza almacenamiento del navegador para los videos. Sus requisitos y controles son diferentes de los del piloto nativo.
### Qué hace

- Carga una pauta y conserva objetivos, conversación, memoria y acuerdos por reunión.
- Transcribe por separado tu micrófono y el audio del cliente.
- Usa OpenAI API o Codex CLI con tu propia sesión de ChatGPT para razonar.
- Mantiene el consejo visible hasta que pulses **Ver siguiente consejo**; las alertas críticas tienen prioridad.
- Permite elegir micrófono, recordar la elección y comprobar el nivel durante ocho segundos sin enviar esa prueba a una API.
- Inicia la grabación al pulsar **Empezar reunión**, reutilizando la pantalla seleccionada.
- Guarda video y audio en este navegador y permite descargar WebM.
- Ofrece voz local opcional con Kokoro y una revisión posterior basada en la transcripción.

### Requisitos

- Node.js 22 o 24 con npm.
- Rust/Cargo **1.100.1** (fijado en `rust-toolchain.toml`); Windows requiere Visual Studio Build Tools con C++ y Windows SDK. La verificación local se hizo con Node 24.13.0 en Windows.
- Chrome o Edge de escritorio con permisos de micrófono y captura de pantalla/audio. Otros navegadores no están validados.
- Para los servicios locales opcionales: Python 3.12 y espacio para descargar los modelos. CPU funciona con Whisper; GPU requiere la configuración CUDA indicada por faster-whisper.

### Instalación

Instala primero Rust desde [rustup oficial](https://rust-lang.org/tools/install/). En Windows, instala también Visual Studio Build Tools con la carga **Desktop development with C++** y Windows SDK. El módulo Rust se compila localmente para tu plataforma: el ZIP de fuentes no incluye binarios `.node`.

Desde la carpeta del proyecto:

```sh
npm ci
npm run setup
```

Edita `.env` según uno de los perfiles siguientes. `setup` crea las carpetas de trabajo y copia `.env.example` solo cuando no existe `.env`.

#### Perfil A: OpenAI API

```dotenv
COPILOT_BRAIN=openai
COPILOT_TRANSCRIPTION=realtime
OPENAI_API_KEY=
COPILOT_OPENAI_MODEL=gpt-6.1-terra
COPILOT_OPENAI_DEEP_MODEL=gpt-6.1-terra
```

Completa la clave API solo en tu archivo local. Requiere acceso a los modelos configurados y saldo de API. El perfil de transcripción usa `gpt-live-transcribe`; `/live-lab` es un experimento separado que usa `gpt-live-1.1` con razonamiento delegado. La disponibilidad depende de tu cuenta y no se valida con las pruebas mock. Los modelos de ejemplo proceden del prototipo original: cámbialos si tu cuenta no tiene acceso. No hay cambio silencioso de proveedor.

#### Perfil B: suscripción de ChatGPT + transcripción local

Instala Codex CLI siguiendo su [documentación oficial](https://developers.openai.com/codex/cli/), ejecuta `codex login` y elige iniciar sesión con ChatGPT. Configura:

```dotenv
COPILOT_BRAIN=codex
COPILOT_TRANSCRIPTION=whisper
OPENAI_API_KEY=
```

El razonamiento usa la sesión de Codex y sus límites. La suscripción no sustituye una clave para la API de transcripción Realtime: este perfil necesita Whisper local. El modelo de Codex es el predeterminado de tu sesión salvo que configures `COPILOT_CODEX_MODEL`.

Prepara Python (una sola vez):

```sh
python -m venv .venv
```

Activa el entorno en PowerShell:

```powershell
.venv\Scripts\Activate.ps1
```

O en macOS/Linux:

```sh
source .venv/bin/activate
```

Instala y ejecuta Whisper en una terminal separada:

```sh
python -m pip install -r services/requirements-stt.txt
python services/transcription.py
```

La primera ejecución descarga el modelo `small`. Usa CPU/int8 por defecto. Puedes configurar `WHISPER_MODEL_SIZE`, `WHISPER_DEVICE`, `WHISPER_COMPUTE_TYPE` y `WHISPER_LANGUAGE` en el entorno de esa terminal. Este servicio lee los ajustes guardados desde la página de configuración al arrancar. También admite variables de su propia terminal. El servidor consulta `GET /health` para comprobar si responde y usa `POST /transcribe` con canales separados; no incluye identificación biométrica ni enrolamiento de voces.

#### Voz opcional

Con el entorno Python activo, instala y arranca Kokoro en otra terminal:

```sh
python -m pip install -r services/requirements-tts.txt
python services/tts.py
```

Kokoro usa `em_alex` en español y escucha en `127.0.0.1:15002`. Puede necesitar dependencias del sistema de fonemización; consulta su [guía oficial](https://github.com/hexgrad/kokoro). El primer arranque descarga y calienta el modelo. Sin este servicio puedes usar consejos escritos; **Escuchar este consejo** requiere TTS disponible.

### Arrancar

```sh
npm run dev
```

Abre **http://localhost:3003/**. Usa `localhost` de forma consistente: las rutas de audio en tiempo real verifican el origen exacto. No abras el HTML directamente como archivo ni uses una IP de red.

Para ejecutar el código compilado:

```sh
npm run build
npm start
```

Al abrir el copiloto por primera vez aparece una guía de tres pasos. Completarla u omitirla guarda la preferencia en ese navegador. Durante la llamada, **Editar pauta** permite actualizar los objetivos y el resultado esperado sin detener la captura. En **Preparar mi respuesta** puedes adaptar una sugerencia y copiar tu texto. El borrador dura hasta que cierres o recargues la pestaña.

Antes de la primera reunión:

1. Selecciona **Tu micrófono**, pulsa **Probar micrófono** y confirma que el medidor se mueve.
2. Carga una pauta o define objetivos. Puedes copiar `examples/pauta-demo.json` a `Pautas/` y buscarla como “Cliente de demostración”.
3. Pulsa **Empezar reunión** y selecciona la pantalla o pestaña de la llamada, incluyendo su audio.
4. Comprueba que el panel de grabación indique **Grabando**. Si faltan fuentes o almacenamiento, el inicio debe mostrar el error.
5. Al finalizar, pulsa **Detener y guardar** o finaliza la reunión; descarga el WebM desde el panel.

Pausar guarda el segmento actual; reanudar crea otra grabación. No se recupera video anterior al inicio. El botón **Recuperar grabaciones guardadas** solo puede recuperar bloques que llegaron a guardarse en este mismo navegador y origen.

### Audio y grabación

Compartir la pestaña de la reunión con su audio permite separarla de la salida del asistente. Si compartes audio de sistema, se silencia la voz del asistente durante la grabación para excluirla. Usa audífonos para evitar que el micrófono recapture el sonido de altavoces.

Los permisos del navegador requieren una acción del usuario; el proyecto no puede elegir una pantalla silenciosamente. No captura una reunión solo por abrir la página: comienza con **Empezar reunión**.

### Datos y privacidad

- `.env`, datos, pautas personales, certificados, logs y grabaciones están excluidos de Git.
- La memoria y transcripción viven en `data/`; las pautas propias en `Pautas/`.
- Los videos se guardan en IndexedDB del navegador, no en Git ni en el servidor. Descargar crea una copia fuera del navegador; borrar datos del sitio elimina el respaldo local.
- Con OpenAI, se envía audio a la API de transcripción y contexto/transcripción al modelo elegido. Con Codex, el texto también se envía al servicio de tu sesión. “Ejecución local” no significa que toda la inferencia sea local.
- El servidor escucha en loopback y está pensado para un usuario en su computador. No incluye autenticación multiusuario ni está preparado para exponerlo directamente a Internet.
- La prueba de micrófono no se graba ni transcribe.

### Desarrollo y comprobaciones

```sh
npm run doctor
npm run check
npm run build
```

`doctor` muestra configuración y disponibilidad sin imprimir claves ni realizar inferencias pagadas. `check` ejecuta TypeScript, pruebas de comportamiento con proveedores simulados y revisión del contenido distribuible. No requiere una API real ni acceso a micrófonos. GitHub Actions contiene una matriz para Windows/Linux y Node 22/24; esa matriz se verificará cuando se suba el repositorio.

Consulta la [revisión antes de la siguiente prueba](docs/review-before-pilot.md), [arquitectura](docs/architecture.md), [validación](docs/validation.md) y [dependencias/licencias](THIRD_PARTY_NOTICES.md).

### Módulos nativos de Rust

El servidor y la interfaz usan TypeScript. Doce módulos nativos de Rust se cargan mediante N-API para procesar consejos, pautas, revisiones, almacenamiento, protocolos y eventos. `npm run native:build` compila los módulos con las versiones fijadas en Cargo.lock. Si falta un binding, el servidor indica cómo recompilarlo.

Para ejecutar las comprobaciones de Cargo, usa `npm run native:check`. La reversión explícita a TypeScript para diagnóstico sigue disponible mediante `RUST_ANYTHING_MODE=old`.

### Credenciales desde el navegador

Con el servidor en marcha abre **http://localhost:3003/settings** (si activaste TLS, usa `https`). Puedes guardar, reemplazar o eliminar las claves de OpenAI y OpenRouter. La pantalla muestra si hay una clave guardada y si había una activa al iniciar, sin devolver su valor. Reinicia el servidor para aplicar cada cambio. La página no comprueba las claves ni realiza llamadas de pago.

Las claves de la página se guardan en `.env.credentials`, excluido de Git, npm y el ZIP de fuentes, y prevalecen sobre `.env` y el entorno al arrancar. Eliminar desde la página borra solo la copia guardada allí: si existe otra clave en `.env` o en el entorno, se utilizará tras reiniciar; elimínala también allí si quieres desactivarla. El archivo es texto sin cifrar: protégelo con los permisos de tu cuenta del sistema. En Unix se crea con modo 0600; en Windows hereda los permisos de la carpeta. No compartas ni respaldes el archivo sin protección. El servidor está pensado para un usuario local y no protege contra otros procesos de tu misma cuenta. Codex y Claude CLI conservan sus propias sesiones; Whisper, Kokoro y Ollama no requieren claves en esta pantalla.

### Modelos de razonamiento

En **http://localhost:3003/settings** puedes elegir un ejemplo o escribir el identificador de un modelo para OpenAI, OpenRouter, Codex, Claude CLI u Ollama. OpenAI, Codex y Claude CLI ofrecen campos separados para consejo y análisis profundo. Guarda cada ajuste, reinicia el servidor y selecciona el proveedor en la pantalla principal. Los nombres se guardan en `.env.models`, excluido de Git y de las exportaciones, y prevalecen sobre `.env` y el entorno al arrancar. **Quitar ajuste** elimina la selección de esta página; vuelve a usarse el valor de entorno o predeterminado tras reiniciar.

Para razonamiento local, instala y ejecuta [Ollama](https://ollama.com/download), descarga un modelo compatible —por ejemplo `ollama pull llama3.2:3b`, `ollama pull qwen3:4b` o `ollama pull gemma3:4b`— y escribe ese identificador en la sección Ollama. La descarga necesita red y espacio; memoria, velocidad y calidad dependen del modelo y del equipo. Selecciona **Local** en la pantalla principal. La página no descarga ni comprueba modelos; la compatibilidad y la disponibilidad deben probarse en el equipo. Ollama también admite modelos en la nube: para mantener el razonamiento local utiliza un modelo descargado y un servidor local, y evita modelos cloud o una URL remota. La transcripción es independiente: selecciona Whisper si también la quieres local.

Los modelos de API requieren acceso de la cuenta y pueden tener costos; sus nombres y disponibilidad cambian. Codex y Claude CLI usan sus propias sesiones. Introducir un identificador no garantiza compatibilidad con los parámetros de esta aplicación. No hay cambio automático a otro proveedor si una inferencia falla.

### Transcripción y voz

En **Configuración → Transcripción y voz** elige el modo inicial (Whisper o Realtime). Para Whisper puedes ajustar modelo, idioma, dispositivo y precisión. Para Kokoro puedes elegir voz, código de idioma y velocidad. Usa una voz compatible con el idioma elegido. Tras guardar, vuelve a iniciar el servicio Python correspondiente con los comandos de instalación y arranque anteriores. Los ajustes de la página prevalecen sobre las variables de la terminal del servicio. Si usas `COPILOT_ROOT` personalizado, usa el mismo valor en ambas terminales.

El modelo **Realtime** se usa para transcribir la reunión. El modelo **Live Lab** se usa para conversación en `/live-lab`. Reinicia el copiloto para aplicar estos cambios. Cada campo acepta un identificador compatible con el contrato existente del servicio. Guardar no verifica el acceso ni la compatibilidad con tu cuenta.

Al conectar OpenAI u OpenRouter, Configuración consulta el catálogo con la clave en el servidor. Los selectores de consejo y análisis profundo aceptan modelos distintos. Live y transcripción Realtime tienen selectores propios. El catálogo es orientativo y cada integración verifica compatibilidad al usar el modelo. Whisper escucha en 15003 y Kokoro en 15002 por defecto tras reiniciar.
