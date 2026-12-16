# Nexus Echo V2 · Piloto Windows x64

**EN / ES** · Select EN or ES in the main window. The app remembers the interface language for this profile. Voice, transcription and meeting text stay unchanged. Extract the entire folder. Windows x64 requires Node.js 24, FFmpeg, FFprobe and FFplay in PATH. Launch nexus-echo.exe for standard capture or Nexus-Echo-eficiente.cmd for experimental low-memory capture.

Elige EN o ES en la ventana principal. El idioma de interfaz queda guardado en el perfil. La voz, la transcripción y los textos de la reunión se conservan.

Extrae la carpeta completa. Requiere Node 24 para la memoria de clientes y FFmpeg, FFprobe y FFplay en PATH para medios. La captura requiere una sesión gráfica de Windows con permisos y dispositivos disponibles. No está firmado ni incluye los runtimes externos.

Abre nexus-echo.exe. Mantén los ejecutables, los módulos de memoria, bundle.json y server-bin juntos. El perfil independiente se guarda en %LOCALAPPDATA%\NexusEcho\v2. Para una prueba sin tocar el historial, abre PowerShell en la carpeta extraída y ejecuta lo siguiente.

~~~powershell
$env:GPUI_EVAL_PROFILE = Join-Path $env:LOCALAPPDATA ("NexusEcho\prueba-" + [guid]::NewGuid())
.\nexus-echo.exe
~~~

El modo de transcripción nativa experimental requiere perfil explícito y GPUI_EVAL_NATIVE_TRANSCRIPTION=1 al iniciar. Actívalo solo si quieres usar ese proveedor. La transmisión requiere autorización en la interfaz, credenciales locales y puede tener costo. Para trabajar sin proveedor, deja la transcripción desactivada.

Para volver a una versión anterior, cierra la aplicación, conserva el perfil V2 y vuelve a abrir la versión anterior con su propio perfil. No mezcles perfiles con esquemas distintos. Antes de migrar una base conserva una copia y verifica conteos y referencias. Una copia de seguridad también puede contener datos del cliente.

Para probar la captura de menor consumo, abre Nexus-Echo-eficiente.cmd con la app cerrada. Usa FFmpeg por tubería y sigue en evaluación. Para volver a la captura estándar, cierra el piloto y abre nexus-echo.exe. El reproductor de revisión usa Windows PowerShell y WPF.

