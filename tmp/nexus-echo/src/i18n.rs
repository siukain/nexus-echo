//! Interface language is independent of meeting content, speech and API settings.
use std::{
    fs,
    io::{self, Write},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};
static ENGLISH: AtomicBool = AtomicBool::new(false);
pub fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}
fn read(root: &Path) -> bool {
    fs::read_to_string(root.join("ui-language")).is_ok_and(|s| s.trim() == "en")
}
pub fn load() {
    ENGLISH.store(read(&crate::pilot_profile()), Ordering::Relaxed);
}
fn save(root: &Path, en: bool) -> io::Result<()> {
    fs::create_dir_all(root)?;
    let mut tmp = tempfile::NamedTempFile::new_in(root)?;
    tmp.write_all(if en { b"en" } else { b"es" })?;
    tmp.flush()?;
    tmp.persist(root.join("ui-language"))?;
    Ok(())
}
pub fn select(en: bool) -> io::Result<()> {
    ENGLISH.store(en, Ordering::Relaxed);
    save(&crate::pilot_profile(), en)
}
pub fn text(s: &'static str) -> &'static str {
    if !english() {
        return s;
    }
    LABELS
        .iter()
        .find(|(es, _)| *es == s)
        .map_or(s, |(_, en)| *en)
}
#[macro_export]
macro_rules! ui_format {
    ($es:literal,$en:literal $($args:tt)*)=>{
        if $crate::i18n::english(){format!($en $($args)*)}else{format!($es $($args)*)}
    }
}

static LABELS: &[(&str, &str)] = &[
    (
        "Usa el atajo indicado o Siguiente para avanzar; marca hitos en la ventana principal.",
        "Use the shortcut or Next to advance. Mark milestones in the main window.",
    ),
    (
        "Proveedor: clave y puente configurados; conexión remota aún sin verificar.",
        "Provider: key and bridge configured. Remote connection not yet verified.",
    ),
    (
        "No se pudieron registrar; usa los controles locales.",
        "Could not register shortcuts. Use the controls in this window.",
    ),
    (
        "Elige un modelo; su disponibilidad depende de tu cuenta.",
        "Select a model available to your account.",
    ),
    (
        "Voces recomendadas por OpenAI: Marin y Cedar. No hay una clasificación validada por idioma; prueba el acento que prefieras.",
        "OpenAI recommends Marin and Cedar. Try different accents to find the one you prefer.",
    ),
    (
        "Eventos desconectados; intentando reconectar",
        "Event stream disconnected. Reconnecting…",
    ),
    (
        "Servidor reconectado; estado actualizado",
        "Server reconnected. Status updated.",
    ),
    (
        "Servidor desconectado; funciones de reunión no disponibles",
        "Server disconnected. Meeting features unavailable.",
    ),
    (
        "Exportación cancelada; no se modificó ningún archivo.",
        "Export canceled. No files changed.",
    ),
    (
        "La intervención cambió; vuelve a elegirla.",
        "The turn changed. Select it again.",
    ),
    (
        "La grabación cambió; vuelve a vincularla.",
        "The recording changed. Link it again.",
    ),
    (
        "Marcador recuperado; se mostrará si la intervención sigue disponible.",
        "Bookmark restored. It will appear if the turn is still available.",
    ),
    ("desconocido", "unknown"),
    ("Grabación confirmada", "Recording confirmed"),
    (
        "El proceso de captura se desconectó",
        "Capture process disconnected",
    ),
    (
        "El proceso de transcripción se desconectó",
        "Transcription process disconnected",
    ),
    (
        "Grabación pausada; segmento confirmado. La transcripción debe iniciarse de nuevo al reanudar.",
        "Recording paused and segment saved. Start transcription again when you resume.",
    ),
    (
        "Seleccione una ventana antes de grabar",
        "Select a window before recording",
    ),
    ("La grabación está pausada", "Recording is paused"),
    ("Transcripción detenida", "Transcription stopped"),
    (
        "La captura actual no admite pausa",
        "This capture cannot be paused",
    ),
    (
        "No se pudo detener transcripción",
        "Could not stop transcription",
    ),
    (
        "Cerrando segmento y deteniendo transcripción…",
        "Closing segment and stopping transcription…",
    ),
    (
        "Reanuda o finaliza la grabación pausada",
        "Resume or finish the paused recording",
    ),
    ("No hay grabación pausada", "No paused recording"),
    (
        "Seleccione una ventana válida antes de grabar",
        "Choose a valid window before recording",
    ),
    ("Finalización en curso", "Finishing up"),
    (
        "Confirme o cancele la selección actual",
        "Confirm or cancel the current selection",
    ),
    (
        "Operación no disponible en el estado actual",
        "Action unavailable in the current state",
    ),
    (
        "No hay grabaciones con archivos para recuperar o exportar",
        "No recordings to recover or export",
    ),
    (
        "Elija una ventana en el selector de macOS",
        "Choose a window in the macOS picker",
    ),
    (
        "Cancelación de exportación solicitada…",
        "Canceling export…",
    ),
    ("Exportación cancelada", "Export canceled"),
    ("error desconocido", "unknown error"),
    ("Seleccione una ventana", "Choose a window"),
    ("Ventana sin título", "Untitled window"),
    ("Diagnóstico cancelado", "Check canceled"),
    (
        "Sin señal todavía. Habla y vuelve a probar.",
        "No signal yet. Speak and try again.",
    ),
    ("Micrófono seleccionado", "Selected microphone"),
    ("Predeterminado del sistema", "System default"),
    (
        "No se encontraron ventanas disponibles.",
        "No windows available.",
    ),
    ("Ventana elegida en macOS", "Window selected on macOS"),
    ("Selección cancelada", "Selection canceled"),
    ("Cancelando selección…", "Canceling selection…"),
    ("Selector de macOS", "macOS picker"),
    (
        "Elige una ventana en el selector de macOS.",
        "Choose a window in the macOS picker.",
    ),
    ("Preparando grabación…", "Preparing to record…"),
    ("Preparando captura…", "Preparing capture…"),
    ("Revalidando fuentes…", "Checking sources again…"),
    ("Confirmando segmento…", "Saving segment…"),
    ("Preparando captura", "Preparing capture"),
    ("Ventana seleccionada", "Selected window"),
    ("Confirmando pausa", "Pausing"),
    ("Grabación pausada", "Recording paused"),
    ("Deteniendo captura", "Stopping capture"),
    ("Recuperando grabación", "Recovering recording"),
    ("Exportando grabación", "Exporting recording"),
    ("Grabación detenida", "Recording stopped"),
    ("Captura detenida", "Capture stopped"),
    ("Captura inactiva", "Capture idle"),
    ("Cancelar selección", "Cancel selection"),
    ("Cancelar inicio", "Cancel start"),
    ("Detener", "Stop"),
    ("Grabar ventana seleccionada", "Record selected window"),
    ("Grabar", "Record"),
    ("Reanudar grabación", "Resume recording"),
    ("Pausar grabación", "Pause recording"),
    ("Reanudar", "Resume"),
    ("Pausar", "Pause"),
    ("Deteniendo captura…", "Stopping capture…"),
    ("Cancelar exportación", "Cancel export"),
    ("Cancelando exportación…", "Canceling export…"),
    ("Captura de ventana", "Window capture"),
    (
        "El asistente de captura de macOS no está instalado en esta versión.",
        "The macOS capture helper is not installed in this build.",
    ),
    (
        "Elegir ventana con el selector de macOS",
        "Choose a window with the macOS picker",
    ),
    ("Elegir ventana", "Choose window"),
    ("Selecciona una ventana…", "Select a window…"),
    ("Fuentes de grabación", "Recording sources"),
    (
        "Prueba local del micrófono predeterminado: no guarda ni transmite audio.",
        "Local microphone test. Audio is neither saved nor sent.",
    ),
    ("Cancelar prueba", "Cancel test"),
    (
        "Probar micrófono · 8 segundos",
        "Test microphone · 8 seconds",
    ),
    ("Ventana", "Window"),
    ("Buscando ventanas…", "Finding windows…"),
    ("Motor de captura", "Capture engine"),
    ("Estándar", "Standard"),
    ("Motor anterior", "Legacy engine"),
    ("Micrófono", "Microphone"),
    ("Empezar reunión", "Start meeting"),
    ("Grabación local", "Local recording"),
    (
        "No hay grabaciones locales disponibles.",
        "No local recordings available.",
    ),
    ("Recuperar grabación", "Recover recording"),
    ("Recuperando…", "Recovering…"),
    ("Recuperar", "Recover"),
    ("Exportar archivo parcial", "Export partial file"),
    ("Exportar MP4", "Export MP4"),
    ("Exportando…", "Exporting…"),
    ("Ventanas disponibles", "Available windows"),
    ("Cancelar", "Cancel"),
    ("Detalles técnicos de las ventanas", "Window details"),
    ("Ocultar detalles técnicos", "Hide technical details"),
    ("Mostrar detalles técnicos", "Show technical details"),
    ("Elige una ventana", "Choose a window"),
    ("Aplicación sin identificar", "Unknown application"),
    ("Desplazar ventanas", "Scroll windows"),
    ("Buscando micrófonos…", "Finding microphones…"),
    ("Elige un micrófono", "Choose a microphone"),
    ("Desplazar micrófonos", "Scroll microphones"),
    ("Entrada local no disponible", "Local input unavailable"),
    (
        "Copiloto flotante · Nexus Echo",
        "Floating coach · Nexus Echo",
    ),
    ("Reunión en vivo", "Live meeting"),
    ("Desfijar", "Unpin"),
    ("Fijar encima", "Keep on top"),
    (
        "Cerrar panel compacto y volver a la ventana principal",
        "Close compact panel and return to the main window",
    ),
    ("Volver", "Back"),
    (
        "Esperando evidencia para sugerir",
        "Waiting for evidence before suggesting a question",
    ),
    ("Siguiente", "Next"),
    ("Ya resuelto", "Resolved"),
    ("Útil", "Helpful"),
    ("Irrelevante", "Irrelevant"),
    ("Marcar última intervención", "Bookmark latest turn"),
    (
        "Marcar: disponible al recibir una intervención.",
        "You can bookmark a turn once someone speaks.",
    ),
    ("Desactivar atajos globales", "Disable global shortcuts"),
    ("Activar atajos globales", "Enable global shortcuts"),
    (
        "Ctrl+Mayús+V/N/M: mostrar / siguiente / marcar",
        "Ctrl+Shift+V/N/M: show / next / bookmark",
    ),
    (
        "Ctrl+Alt+V/N/M: mostrar / siguiente / marcar",
        "Ctrl+Alt+V/N/M: show / next / bookmark",
    ),
    (
        "Desactiva los atajos globales antes de cambiar la combinación.",
        "Disable global shortcuts before changing the shortcut keys.",
    ),
    ("Siguiente: Alt+N (cambiar)", "Next: Alt+N (change)"),
    ("Siguiente: Ctrl+N (cambiar)", "Next: Ctrl+N (change)"),
    (
        "Aplicación automática de informes: activada",
        "Apply reports automatically: on",
    ),
    (
        "Aplicación automática de informes: desactivada",
        "Apply reports automatically: off",
    ),
    ("Cierre estimado:", "Expected end:"),
    (
        "Al compartir el escritorio completo, otras personas podrían ver este panel.",
        "Others may see this panel if you share your entire desktop.",
    ),
    ("Selecciona una aplicación válida", "Select a valid app"),
    ("La fuente no respondió a tiempo.", "The source timed out."),
    ("Nivel de micrófono inválido", "Invalid microphone level"),
    (
        "No se pudo comprobar la fuente. Revisa permisos y conexión.",
        "Could not check the source. Check permissions and connection.",
    ),
    (
        "Consulta de espacio libre no disponible en esta plataforma",
        "Free space checks are unavailable on this platform",
    ),
    (
        "El servidor no devolvió una sesión de audio.",
        "The server did not return an audio session.",
    ),
    ("Inicio cancelado.", "Start canceled."),
    (
        "Escuchando · esperando la primera intervención",
        "Listening · waiting for the first speaker",
    ),
    ("Inactivo", "Idle"),
    ("1 intervención transcrita", "1 turn transcribed"),
    (
        "No se pudo transcribir este canal.",
        "Could not transcribe this channel.",
    ),
    ("Prueba cancelada", "Test canceled"),
    (
        "Sin señal todavía. Reproduce audio en la aplicación y vuelve a probar.",
        "No signal yet. Play audio in the app and try again.",
    ),
    (
        "La aplicación elegida se cerró o cambió. Selecciónala de nuevo.",
        "The selected app closed or changed. Select it again.",
    ),
    (
        "Elige otra vez la aplicación de los participantes.",
        "Select the participants’ app again.",
    ),
    (
        "Conectando con OpenAI Realtime…",
        "Connecting to OpenAI Realtime…",
    ),
    ("Abriendo las fuentes de audio…", "Opening audio sources…"),
    (
        "Inicio de transcripción cancelado.",
        "Transcription start canceled.",
    ),
    (
        "Cancelando la conexión. El micrófono y la aplicación aún no están abiertos.",
        "Canceling connection. Microphone and app audio are still closed.",
    ),
    ("Deteniendo la transcripción…", "Stopping transcription…"),
    (
        "La transcripción terminó. El proceso de audio se desconectó.",
        "Transcription ended. The audio process disconnected.",
    ),
    ("Transcripción detenida.", "Transcription stopped."),
    (
        "Transcripción reconectada · intervalo faltante marcado",
        "Transcription reconnected · gap marked",
    ),
    (
        "Transcripción en vivo · OpenAI Realtime",
        "Live transcription · OpenAI Realtime",
    ),
    (
        "El proceso de audio no confirmó el inicio. Vuelve a elegir la fuente e inténtalo de nuevo.",
        "The audio process did not confirm startup. Select the source and try again.",
    ),
    (
        "El proceso de audio no confirmó el cierre de la transcripción.",
        "The audio process did not confirm that transcription stopped.",
    ),
    (
        "Cancelar inicio de transcripción",
        "Cancel transcription startup",
    ),
    ("Detener transcripción", "Stop transcription"),
    ("Solo mi micrófono", "My microphone only"),
    ("Transcripción en vivo", "Live transcription"),
    (
        "OpenAI Realtime recibe el micrófono y, si eliges una aplicación, todo el audio que reproduce esa aplicación. Puede generar costos. Actívalo con permiso de las personas presentes.",
        "OpenAI Realtime receives microphone audio and all sound from the selected app. Charges may apply. Get permission from everyone present before enabling it.",
    ),
    (
        "El puente de transcripción no está disponible en esta instancia.",
        "The transcription bridge is unavailable in this instance.",
    ),
    (
        "Configura la clave de OpenAI en Configuración.",
        "Enter your OpenAI key in Settings.",
    ),
    (
        "Selecciona Realtime en Configuración y reinicia para aplicarlo.",
        "Select Realtime in Settings and restart the app.",
    ),
    (
        "Autorizo enviar audio a OpenAI",
        "I agree to send audio to OpenAI",
    ),
    (
        "✓ Autorizado · enviar audio a OpenAI",
        "✓ Authorized · send audio to OpenAI",
    ),
    (
        "Elegir aplicación para audio de participantes",
        "Choose an app for participant audio",
    ),
    ("Cerrar aplicaciones ▴", "Close apps list ▴"),
    ("Elegir aplicación ▾", "Choose app ▾"),
    ("Cancelar prueba de aplicación", "Cancel app test"),
    (
        "Probar audio de aplicación · 8 segundos",
        "Test app audio · 8 seconds",
    ),
    (
        "Buscando aplicaciones compatibles…",
        "Finding compatible apps…",
    ),
    (
        "Abre Discord o Zoom para seleccionar su audio.",
        "Open Discord or Zoom to select its audio.",
    ),
    (
        "Iniciar transcripción con OpenAI",
        "Start transcription with OpenAI",
    ),
    ("Mi micrófono", "My microphone"),
    ("Participantes", "Participants"),
    (" · cobertura parcial", " · partial coverage"),
    (
        "Participantes (identidad no verificada)",
        "Participants (identity unverified)",
    ),
    ("Respuesta HTTP inválida", "Invalid HTTP response"),
    (
        "transfer-encoding: chunked",
        "Chunked responses are unsupported in this build",
    ),
    (
        "Elija una ventana antes de grabar",
        "Choose a window before recording",
    ),
    ("Aviso demasiado grande", "Notification too large"),
    ("Aviso inválido", "Invalid notification"),
    (
        "El aviso no contiene un resumen",
        "Notification has no summary",
    ),
    (
        "Aviso sin sesión identificada",
        "Notification has no session ID",
    ),
    ("Voz detenida", "Speech stopped"),
    (
        "Kokoro no está disponible. Inicia el servicio local de voz.",
        "Kokoro is unavailable. Start the local speech service.",
    ),
    ("La voz no devolvió audio", "No speech audio returned"),
    ("Audio de voz inválido", "Invalid speech audio"),
    (
        "El audio excede el límite permitido",
        "Audio exceeds the size limit",
    ),
    ("Lectura terminada", "Finished reading"),
    ("No se pudo reproducir el audio", "Could not play audio"),
    ("No se recibió audio", "No audio received"),
    ("Audio inválido", "Invalid audio"),
    ("Audio demasiado grande", "Audio too large"),
    (
        "Voz detenida · reproducción automática pausada",
        "Speech stopped · autoplay paused",
    ),
    (
        "Resúmenes pausados · avisos nuevos en espera",
        "Summaries paused · new notifications on hold",
    ),
    ("Reanudando resúmenes…", "Resuming summaries…"),
    (
        "Procesador activo · solo avisos nuevos",
        "Processor running · new notifications only",
    ),
    ("Servidor local no disponible", "Local server unavailable"),
    ("Buscando pautas…", "Finding agendas…"),
    (
        "No hay pautas en el perfil de la app. Puedes pegar una pauta JSON.",
        "No agendas in this profile. Paste a JSON agenda to get started.",
    ),
    (
        "Elige una pauta para cargarla en esta reunión.",
        "Choose an agenda for this meeting.",
    ),
    ("Cargando pauta…", "Loading agenda…"),
    ("Pauta cargada.", "Agenda loaded."),
    (
        "Pega primero una pauta JSON válida.",
        "Paste a valid JSON agenda first.",
    ),
    ("Guardando pauta…", "Saving agenda…"),
    ("Pauta guardada.", "Agenda saved."),
    ("Guardando avance…", "Saving progress…"),
    ("Avance manual guardado.", "Manual progress saved."),
    (
        "Registrando atajos globales…",
        "Registering global shortcuts…",
    ),
    (
        "Atajos globales desactivados.",
        "Global shortcuts disabled.",
    ),
    (
        "Aún no hay intervención para marcar.",
        "No turns to bookmark yet.",
    ),
    ("Atajos globales activos.", "Global shortcuts enabled."),
    ("Selecciona una reunión primero.", "Select a meeting first."),
    (
        "Avance actualizado con evidencia del informe.",
        "Progress updated using report evidence.",
    ),
    ("Reactivando evaluación…", "Resuming assessment…"),
    ("Evaluación reactivada.", "Assessment resumed."),
    ("Guardando voz…", "Saving voice…"),
    (
        "Preferencias de voz guardadas para nuevas lecturas.",
        "Voice preferences saved for future playback.",
    ),
    (
        "Copia la clave y usa Pegar clave antes de guardar.",
        "Copy your key and select Paste key before saving.",
    ),
    ("Guardando clave…", "Saving key…"),
    (
        "Clave guardada. Reinicia la app para aplicarla a reuniones.",
        "Key saved. Restart the app to use it in meetings.",
    ),
    ("Servidor no disponible", "Server unavailable"),
    ("Consultando catálogo…", "Fetching catalog…"),
    (
        "No hay modelos disponibles en el catálogo.",
        "No models available in the catalog.",
    ),
    (
        "Elige el modelo para los avisos.",
        "Choose a model for notifications.",
    ),
    ("Guardando…", "Saving…"),
    (
        "Guardado en el perfil de prueba. Reinicia la app para aplicar el cambio.",
        "Saved to test profile. Restart the app to apply the change.",
    ),
    ("Abrir copiloto flotante", "Open floating coach"),
    ("Copiloto flotante", "Floating coach"),
    ("Centro de trabajo", "Workspace"),
    ("Reuniones", "Meetings"),
    ("Sesiones de Codex", "Codex sessions"),
    ("Configuración", "Settings"),
    ("Detener voz actual", "Stop speech"),
    ("■ Detener voz actual", "■ Stop speech"),
    (
        "Voz para reuniones y sesiones",
        "Voice for meetings and sessions",
    ),
    ("Seleccionado: Kokoro local", "Selected: local Kokoro"),
    ("Voz y API de pago", "Voice and paid API"),
    (
        "Realtime envía texto a OpenAI y puede generar costos. Kokoro conserva tu configuración local.",
        "Realtime sends text to OpenAI and may incur charges. Kokoro uses your local settings.",
    ),
    ("Idioma de salida", "Output language"),
    ("Español", "Spanish"),
    ("Kokoro local", "Local Kokoro"),
    ("Tono y personalidad", "Tone and personality"),
    (
        "Estos controles se aplican a Realtime. Kokoro mantiene sus propios ajustes locales.",
        "These controls apply to Realtime. Kokoro uses its own local settings.",
    ),
    (
        "Personalidad: sin instrucciones adicionales",
        "Personality: no extra instructions",
    ),
    (
        "Pegar descripción de personalidad",
        "Paste personality description",
    ),
    (
        "Copia primero una descripción de voz.",
        "Copy a voice description first.",
    ),
    (
        "Pegar descripción personalizada",
        "Paste custom description",
    ),
    ("Velocidad", "Speed"),
    ("Probar voz", "Test voice"),
    ("Generando muestra de voz…", "Generating voice sample…"),
    ("▶ Probar voz", "▶ Test voice"),
    ("Proveedores y claves", "Providers and keys"),
    ("▾ Proveedores y claves", "▾ Providers and keys"),
    ("▸ Proveedores y claves", "▸ Providers and keys"),
    ("Proveedor", "Provider"),
    (
        "Copia tu clave y usa Pegar clave. No se mostrará en pantalla.",
        "Copy your key and select Paste key. It will stay hidden.",
    ),
    ("Clave preparada: ••••••••", "Key ready: ••••••••"),
    ("Pegar clave", "Paste key"),
    (
        "El portapapeles no contiene texto.",
        "No text on the clipboard.",
    ),
    ("Clave preparada. Pulsa Guardar.", "Key ready. Select Save."),
    ("Guardar clave", "Save key"),
    (
        "Las claves se guardan en el equipo. Reinicia la app para aplicarlas a reuniones.",
        "Keys are stored on this computer. Restart the app to use them in meetings.",
    ),
    ("Modelos y servicios", "Models and services"),
    ("Razonamiento", "Reasoning"),
    ("Transcripción", "Transcription"),
    ("Whisper local", "Local Whisper"),
    ("Realtime · transcripción", "Realtime · transcription"),
    (
        "Idiomas esperados en la reunión · Realtime",
        "Expected meeting languages · Realtime",
    ),
    (
        "El idioma de entrada es independiente de la voz. Reinicia la app para aplicarlo.",
        "Input language is independent of the voice. Restart the app to apply it.",
    ),
    (
        "Opciones locales de Whisper y Kokoro",
        "Local Whisper and Kokoro options",
    ),
    ("Procesamiento de Whisper", "Whisper processing"),
    ("Automático", "Automatic"),
    ("Voz local Kokoro", "Local Kokoro voice"),
    (
        "Proveedor y modelo para resumir avisos de Codex",
        "Provider and model for Codex notification summaries",
    ),
    ("Avisos: Codex", "Notifications: Codex"),
    ("Avisos: OpenAI", "Notifications: OpenAI"),
    ("Avisos: OpenRouter", "Notifications: OpenRouter"),
    ("Avisos: Ollama", "Notifications: Ollama"),
    ("Desplazar modelos de avisos", "Scroll notification models"),
    ("Desplazar configuración", "Scroll settings"),
    ("Iniciando servidor aislado…", "Starting isolated server…"),
    (
        "Servidor externo configurado para prueba",
        "External test server configured",
    ),
    ("Servidor aislado conectado", "Isolated server connected"),
    ("Eventos conectados", "Event stream connected"),
    (
        "No se pudo actualizar la reunión. Reintentando…",
        "Could not refresh the meeting. Retrying…",
    ),
    (
        "El procesador de avisos se detuvo",
        "Notification processor stopped",
    ),
    (
        "No hay avisos en la cola local.",
        "No notifications in the local queue.",
    ),
    ("Voz Kokoro", "Kokoro voice"),
    ("No disponible", "Unavailable"),
    ("Cargando avisos…", "Loading notifications…"),
    ("Iniciando procesador…", "Starting processor…"),
    ("Cargando configuración…", "Loading settings…"),
    ("Conectando eventos…", "Connecting to events…"),
    ("Esperando estado…", "Waiting for status…"),
    ("Catálogo de pautas inválido", "Invalid agenda catalog"),
    ("Pauta inválida", "Invalid agenda"),
    (
        "La pauta excede el tamaño permitido",
        "Agenda exceeds the size limit",
    ),
    (
        "La pauta debe ser un JSON válido",
        "Agenda must be valid JSON",
    ),
    ("Falta el cliente o proyecto", "Missing client or project"),
    (
        "La pauta necesita entre 1 y 40 objetivos",
        "An agenda needs 1 to 40 objectives",
    ),
    ("Un objetivo no tiene ID", "An objective has no ID"),
    ("Hay objetivos con el mismo ID", "Duplicate objective IDs"),
    ("Un objetivo no tiene texto", "An objective has no text"),
    ("Cliente demasiado largo", "Client name too long"),
    ("Avance inválido", "Invalid progress"),
    (
        "El objetivo ya no está en la pauta actual",
        "This objective is no longer on the current agenda",
    ),
    ("Avance no disponible", "Progress unavailable"),
    (
        "No se pudo actualizar el avance",
        "Could not update progress",
    ),
    ("Quedan cinco minutos para el cierre.", "Five minutes left."),
    ("No se pudo actualizar la pauta", "Could not update agenda"),
    (
        "El objetivo ya no está en la pauta",
        "This objective is no longer on the agenda",
    ),
    ("Cliente", "Client"),
    (
        "Evaluación obsoleta o bloqueada",
        "Outdated or locked assessment",
    ),
    ("Falta evidencia verificable", "No verifiable evidence"),
    ("Preparar", "Prepare"),
    ("En reunión", "In meeting"),
    ("Revisar", "Review"),
    ("Tratado por mí", "Covered by me"),
    ("En conversación", "Under discussion"),
    ("Por cubrir", "Not covered"),
    ("Cumplido", "Met"),
    ("Parcial", "Partial"),
    ("No observado", "Not observed"),
    ("No evaluable", "Cannot assess"),
    ("Sin evaluación", "Not assessed"),
    ("Sin resumen", "No summary"),
    ("Propuesta", "Proposal"),
    ("Hablante desconocido", "Unknown speaker"),
    ("sin identificador", "no ID"),
    ("\n## Pendientes\n\n", "\n## Open items\n\n"),
    (
        "Ficha creada. Elige su identificador para vincularla.",
        "Client created. Choose the ID to link it.",
    ),
    (
        "Antecedente validado guardado localmente.",
        "Verified note saved locally.",
    ),
    (
        "Reproductor sincronizado abierto. Usa sus controles para pausar y buscar.",
        "Synced player opened. Use its controls to pause and seek.",
    ),
    (
        "No hay un ancla verificable para esta intervención.",
        "No verified timestamp for this turn.",
    ),
    ("Nombre de segmento inválido", "Invalid segment name"),
    (
        "Reproduciendo desde el segmento verificado. Usa espacio en el reproductor para pausar o reanudar.",
        "Playing from the verified segment. Press Space in the player to pause or resume.",
    ),
    (
        "No hay marcador guardado para esta reunión.",
        "No bookmark saved for this meeting.",
    ),
    ("Marcador guardado localmente.", "Bookmark saved locally."),
    ("Memoria actualizada localmente.", "Local memory updated."),
    (
        "Abre una reunión antes de elegir cliente.",
        "Open a meeting before choosing a client.",
    ),
    ("Consultando memoria local…", "Reading local memory…"),
    (
        "Cliente vinculado explícitamente. Antecedentes vigentes y validados (solo lectura local).",
        "Client linked. Current verified notes are read locally.",
    ),
    (
        "No hay fichas locales disponibles.",
        "No local clients available.",
    ),
    (
        "Elige la ficha por identificador para vincular esta reunión.",
        "Choose a client ID to link this meeting.",
    ),
    (
        "No se pudo identificar el proveedor de revisión.",
        "Could not identify the review provider.",
    ),
    (
        "El proveedor cambió. Confirma nuevamente la revisión.",
        "Provider changed. Confirm the review again.",
    ),
    ("Solicitando revisión…", "Requesting review…"),
    (
        "Transcripción importada · cobertura no confirmada.",
        "Transcript imported · coverage unconfirmed.",
    ),
    ("Transcripción importada.", "Transcript imported."),
    ("Reunión actual", "Current meeting"),
    ("Reunión sin pauta", "Meeting without an agenda"),
    ("Seguimiento", "Follow-up"),
    ("Descubrimiento", "Discovery"),
    ("Cargando la reunión…", "Loading meeting…"),
    ("Desplazar reuniones", "Scroll meetings"),
    ("Pauta de la reunión", "Meeting agenda"),
    (
        "Busca una pauta guardada o pega tus objetivos.",
        "Find a saved agenda or paste your objectives.",
    ),
    ("Objetivo", "Objective"),
    ("Buscar pautas guardadas", "Find saved agendas"),
    ("Buscar pautas", "Find agendas"),
    ("Pegar pauta", "Paste agenda"),
    (
        "Revisa la pauta antes de guardarla.",
        "Review the agenda before saving.",
    ),
    ("Pauta preparada", "Agenda ready"),
    ("Guardar pauta preparada", "Save prepared agenda"),
    ("Memoria local de cliente", "Local client memory"),
    ("Elegir cliente local", "Choose local client"),
    ("Pegar nombre de nueva ficha", "Paste new client name"),
    ("Confirmar creación de ficha", "Confirm client creation"),
    ("Confirmar creación", "Confirm creation"),
    ("Cancelar ficha", "Cancel creation"),
    ("Desvincular esta reunión", "Unlink this meeting"),
    ("Desvincular reunión", "Unlink meeting"),
    (
        "Se quitará el vínculo con el cliente. La grabación y los antecedentes se conservan.",
        "The client link will be removed. The recording and notes will be kept.",
    ),
    ("Confirmar desvinculación", "Confirm unlink"),
    ("Cancelar desvinculación", "Cancel unlink"),
    ("Revisar todos los antecedentes", "Review all notes"),
    ("Antecedente", "Note"),
    ("sin origen", "no source"),
    ("sin evidencia", "no evidence"),
    (" · excluido", " · excluded"),
    ("Incluir antecedente", "Include note"),
    ("Excluir antecedente", "Exclude note"),
    ("Incluir", "Include"),
    ("Excluir", "Exclude"),
    (
        "Corregir con texto del portapapeles",
        "Correct using clipboard text",
    ),
    ("Corregir con texto copiado", "Correct with copied text"),
    ("Eliminar antecedente", "Delete note"),
    ("Eliminar", "Delete"),
    ("Hitos de la pauta", "Agenda milestones"),
    (
        "El avance se marca manualmente.",
        "Progress is marked manually.",
    ),
    (
        "Carga una pauta en Preparar para seguir sus hitos.",
        "Load an agenda in Prepare to track milestones.",
    ),
    (
        "Reactivar evaluación automática del objetivo",
        "Resume automatic assessment of this objective",
    ),
    (
        "Reactivar evaluación automática",
        "Resume automatic assessment",
    ),
    ("Pregunta del asistente", "Assistant question"),
    (
        "Pregunta sugerida en la revisión",
        "Question suggested in review",
    ),
    (
        "Pregunta de seguimiento · pauta",
        "Follow-up question · agenda",
    ),
    ("este hito", "this milestone"),
    ("Conversación", "Conversation"),
    (
        "Buscar texto copiado en la transcripción",
        "Find copied text in transcript",
    ),
    ("Buscar texto copiado", "Find copied text"),
    ("Recuperar marcador guardado", "Restore saved bookmark"),
    ("Seguir reproducción", "Follow playback"),
    (
        "Última intervención anterior a la posición",
        "Last turn before the current position",
    ),
    (
        "Volver al marcador de transcripción",
        "Return to transcript bookmark",
    ),
    ("Volver al marcador", "Back to bookmark"),
    ("Marcador · evidencia textual", "Bookmark · text evidence"),
    (
        "Grabación vinculada para esta revisión. Los saltos solo aparecen con anclas verificables.",
        "Recording linked to this review. Seeking is available only at verified timestamps.",
    ),
    (
        "Selecciona y confirma la grabación antes de reproducir una intervención.",
        "Select and confirm the recording before playing a turn.",
    ),
    (
        "No hay grabación local disponible.",
        "No local recording available.",
    ),
    ("Confirmar vínculo de grabación", "Confirm recording link"),
    ("Confirmar vínculo", "Confirm link"),
    ("Cancelar vínculo de grabación", "Cancel recording link"),
    ("motivo no disponible", "reason unavailable"),
    (
        "Todavía no hay transcripción. Puedes importarla en Revisar.",
        "No transcript yet. Import one in Review.",
    ),
    ("Cobertura sin confirmar", "Unconfirmed coverage"),
    ("Ver intervenciones anteriores", "Show earlier turns"),
    ("Ver últimas intervenciones", "Show latest turns"),
    ("Reproducir desde esta intervención", "Play from this turn"),
    ("Reproducir intervención", "Play turn"),
    ("Marcar esta intervención", "Bookmark this turn"),
    ("Marcar", "Bookmark"),
    (
        "Preparar antecedente de esta intervención",
        "Prepare note from this turn",
    ),
    ("Validar como antecedente", "Verify as client note"),
    ("Acuerdos y pendientes", "Agreements and open items"),
    (
        "Cambió la pauta o la transcripción. Genera otra revisión para actualizar los acuerdos.",
        "The agenda or transcript changed. Generate a new review to update agreements.",
    ),
    (
        "Aún no hay un informe para esta transcripción.",
        "No report for this transcript yet.",
    ),
    (
        "Aplicar evaluación respaldada a la pauta",
        "Apply evidence-based assessment to agenda",
    ),
    ("Aplicar evaluación a pauta", "Apply assessment to agenda"),
    ("Copiar resumen Markdown", "Copy Markdown summary"),
    ("Resumen Markdown copiado.", "Markdown summary copied."),
    (
        "Exportar resumen Markdown a un archivo nuevo",
        "Export Markdown summary to a new file",
    ),
    ("Exportar Markdown", "Export Markdown"),
    ("Compromiso", "Commitment"),
    (
        "Por validar · responsable y fecha sin validar",
        "To verify · owner and date unconfirmed",
    ),
    ("Revisión en curso", "Review in progress"),
    ("Revisión en curso…", "Review in progress…"),
    (
        "La revisión no pudo completarse.",
        "Review could not be completed.",
    ),
    (
        "Comprobando el proveedor de revisión…",
        "Checking review provider…",
    ),
    (
        "Se enviarán la pauta y la transcripción a Ollama para generar la revisión.",
        "The agenda and transcript will be sent to Ollama for review.",
    ),
    ("Cancelar envío de revisión", "Cancel review request"),
    ("Generar revisión", "Generate review"),
    ("Hitos y respaldo", "Milestones and evidence"),
    (
        "Esta reunión aún no tiene hitos.",
        "This meeting has no milestones yet.",
    ),
    ("Ocultar respaldo", "Hide evidence"),
    ("Ver respaldo", "Show evidence"),
    ("Sin explicación disponible", "No explanation available"),
    ("Importar transcripción", "Import transcript"),
    (
        "Detén la captura y la transcripción antes de importar.",
        "Stop capture and transcription before importing.",
    ),
    ("Pegar transcripción", "Paste transcript"),
    (
        "Copia una transcripción de hasta dos millones de caracteres.",
        "Copy a transcript of up to two million characters.",
    ),
    ("Reemplazar transcripción", "Replace transcript"),
    (
        "Descartar borrador de transcripción",
        "Discard draft transcript",
    ),
    ("Confirmar antecedente validado", "Confirm verified note"),
    (
        "Se guardará localmente para el cliente vinculado a esta reunión.",
        "This will be saved locally for the client linked to this meeting.",
    ),
    ("Confirmar antecedente", "Confirm note"),
    ("Cancelar antecedente", "Cancel note"),
    (
        "Aviso de Codex · Nexus Echo",
        "Codex notification · Nexus Echo",
    ),
    ("Servidor de voz no disponible", "Speech server unavailable"),
    ("Preparando audio…", "Preparing audio…"),
    ("Leyendo resumen…", "Reading summary…"),
    ("El reproductor se desconectó", "Player disconnected"),
    ("Codex · audio silenciado", "Codex · muted"),
    ("Codex · leyendo resumen", "Codex · reading summary"),
    ("Contraer resumen", "Collapse summary"),
    ("Ver resumen", "Show summary"),
    ("Restaurar audio", "Unmute"),
    ("Silenciar", "Mute"),
    ("Contraer", "Collapse"),
    ("Detener lectura", "Stop reading"),
    ("Lectura detenida", "Reading stopped"),
    ("Revisar permiso en Codex", "Review permission in Codex"),
    ("Desplazar resumen completo", "Scroll full summary"),
    (
        "Revisa la solicitud de permiso en Codex.",
        "Review the permission request in Codex.",
    ),
    ("Ver avisos de la sesión", "Show session notifications"),
    ("Cerrar aviso de audio", "Close audio notification"),
    ("Cerrar", "Close"),
    ("Sin fecha registrada", "No date recorded"),
    ("Hace menos de un minuto", "Less than a minute ago"),
    (
        "Fecha posterior al reloj local",
        "Date is ahead of the local clock",
    ),
    (
        "Solicitud de autorización · estado no confirmado",
        "Permission request · status unconfirmed",
    ),
    ("Turno terminado", "Turn completed"),
    (
        "Resumen del último mensaje del turno",
        "Summary of the last message in this turn",
    ),
    ("Resumen de la solicitud", "Request summary"),
    ("Descripción de la solicitud", "Request description"),
    (
        "Último mensaje del turno · texto original",
        "Last message of this turn · original text",
    ),
    ("Resumen pendiente", "Summary pending"),
    (
        "El procesador todavía tiene este aviso en cola.",
        "This notification is still queued.",
    ),
    ("Resumen no disponible", "Summary unavailable"),
    (
        "No hay texto guardado para este aviso.",
        "No text saved for this notification.",
    ),
    ("Resumen más reciente", "Latest summary"),
    ("Resumen anterior", "Earlier summary"),
    ("Reanudar voz automática", "Resume automatic speech"),
    (
        "Detener voz y pausar reproducción automática",
        "Stop speech and pause autoplay",
    ),
    (
        "Voz automática activada para avisos nuevos",
        "Automatic speech enabled for new notifications",
    ),
    ("Detener voz", "Stop speech"),
    ("Reanudar resúmenes", "Resume summaries"),
    ("Pausar resúmenes", "Pause summaries"),
    (
        "Actividad local · hasta 30 avisos recientes · las pausas duran hasta cerrar la app",
        "Local activity · up to 30 recent notifications · pauses reset when the app closes",
    ),
    ("Sesiones con avisos", "Sessions with notifications"),
    ("Desplazar sesiones", "Scroll sessions"),
    ("Volver a sesiones", "Back to sessions"),
    ("‹ Volver a sesiones", "‹ Back to sessions"),
    (
        "Selecciona una sesión para ver sus avisos.",
        "Select a session to see its notifications.",
    ),
    ("Del aviso más reciente al más antiguo", "Newest to oldest"),
    ("Aviso más reciente", "Latest notification"),
    ("Aviso anterior", "Previous notification"),
    (
        "Escuchar el aviso más reciente de esta sesión",
        "Play the latest notification in this session",
    ),
    (
        "Escuchar este aviso anterior",
        "Play this earlier notification",
    ),
    ("Escuchar este aviso", "Play this notification"),
    (
        "Desplazar avisos de la sesión",
        "Scroll session notifications",
    ),
    ("Detección automática", "Detect automatically"),
    ("Inglés", "English"),
    ("Portugués", "Portuguese"),
    ("Francés", "French"),
    ("Alemán", "German"),
    ("Español e inglés", "Spanish and English"),
    (
        "No se pudo bloquear la configuración",
        "Could not lock settings",
    ),
    ("Configuración inválida", "Invalid settings"),
    ("Configuración de voz inválida", "Invalid voice settings"),
    ("Ajuste de voz inválido", "Invalid voice preference"),
    ("Lenta", "Slow"),
    ("Un poco más lenta", "Slightly slower"),
    ("Un poco más rápida", "Slightly faster"),
    ("Rápida", "Fast"),
    ("Sin estilo adicional", "No added style"),
    ("Cálida", "Warm"),
    ("Serena", "Calm"),
    ("Profesional", "Professional"),
    ("Animada", "Lively"),
    (
        "Usa un texto de hasta 300 caracteres en una línea.",
        "Use a single line of up to 300 characters.",
    ),
];

// Only use this on application-owned status strings. Never translate transcript text.
pub fn status(value: &str) -> String {
    let en = english();
    LABELS
        .iter()
        .find_map(|&(es, eng)| {
            if en && value == es {
                Some(eng)
            } else if !en && value == eng {
                Some(es)
            } else {
                None
            }
        })
        .unwrap_or(value)
        .to_owned()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preference_is_private_to_the_profile_and_handles_invalid_files() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!read(dir.path()));
        save(dir.path(), true).unwrap();
        assert!(read(dir.path()));
        assert!(!read(&dir.path().join("other")));
        save(dir.path(), false).unwrap();
        assert!(!read(dir.path()));
        fs::write(dir.path().join("ui-language"), "bad").unwrap();
        assert!(!read(dir.path()));
    }
    #[test]
    fn catalog_has_unique_keys_and_nonempty_translations() {
        let mut keys = std::collections::HashSet::new();
        for &(es, en) in LABELS {
            assert!(keys.insert(es), "{es}");
            assert!(!en.trim().is_empty());
        }
    }
}
