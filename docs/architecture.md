# Arquitectura

El servidor Node se ejecuta localmente y sirve una interfaz web. Conserva memoria y transcripciones en `data/`, y pautas en `Pautas/`. La captura del navegador separa micrófono propio y audio de la reunión. OpenAI Realtime transcribe cada canal cuando se selecciona `realtime`; el modo `whisper` usa el servicio local incluido. No se cambia de proveedor automáticamente.

El razonamiento puede usar la API de OpenAI o Codex CLI autenticado con la cuenta del usuario. La pauta, memoria y conversación alimentan las sugerencias. Las tarjetas normales se conservan hasta avanzar manualmente; las alertas críticas tienen prioridad. Kokoro produce voz local opcional.

La grabación reutiliza el video compartido y mezcla micrófono/audio de reunión. Los bloques se guardan en IndexedDB del navegador. Comenzar, pausar y finalizar coordinan captura y grabación. Al reanudar se crea un segmento nuevo. Con audio del sistema se silencia la voz del asistente para evitar incluirla; con audio de una pestaña se admite voz del asistente separada. Se requieren audífonos para evitar recaptura acústica.

`/live-lab` es una prueba experimental separada y pagada. Sus modelos y disponibilidad dependen de la cuenta. No reemplaza automáticamente la captura principal.

El servicio Whisper incluido trabaja con canales conocidos; no incluye identificación biométrica ni enrolamiento de voces.

El núcleo de interpretación de consejos y memoria usa el crate `rust/copilot-companion-rs` mediante N-API. La fachada conserva las firmas públicas y el cuerpo TypeScript como referencia/reversión explícita. Todos los exports de ese núcleo usan Rust por defecto; la ausencia del binding es un error visible. Los permisos y captura del navegador, el servidor, los proveedores y los prompts permanecen en sus runtimes actuales.
