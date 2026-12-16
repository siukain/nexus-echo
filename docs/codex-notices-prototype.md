# Prototipo de avisos de Codex

El ejecutable Rust `codex-notices` recibe hooks `Stop` y `PermissionRequest` y escribe una cola local. Por defecto usa Codex con `gpt-6-luna`. Se puede seleccionar Codex, OpenAI API, OpenRouter u Ollama y un modelo mediante `data/codex-notices/config.json`, por ejemplo `{"provider":"codex","model":"gpt-6-luna"}`. No hay fallback entre proveedores. OpenAI y OpenRouter requieren credenciales y pueden generar costos; la selección puede enviar a ese proveedor el contenido del evento. La disponibilidad del modelo depende del proveedor y la cuenta.

La opción de voz compartida vive en `data/codex-notices/voice.json`. En modo `local` (predeterminado) el resumen usa el proveedor de avisos elegido y la voz usa Kokoro; en modo `realtime`, OpenAI Realtime genera el resumen y audio, que se guardan localmente junto al aviso. La misma selección afecta la lectura de consejos de reuniones. Realtime requiere una clave OpenAI API, puede generar costos y envía a OpenAI el contenido del evento o texto leído. Si falla, no cambia automáticamente a otro proveedor. El piloto de escritorio inicia un único observador en modo de avisos nuevos; guarda una lista de la cola histórica para dejarla intacta y permitir reintentar eventos nuevos después de reiniciar. La reproducción automática requiere `ffplay`; el audio Realtime se reproduce al completarse la respuesta, no en streaming.

En Realtime, la voz, idioma de salida, personalidad breve y velocidad se comparten entre avisos y lectura de consejos. La personalidad orienta la interpretación y la velocidad modifica el audio; no garantizan un acento. Los ajustes no regeneran grabaciones ya guardadas. Kokoro conserva sus ajustes propios. El idioma esperado del audio de reunión es independiente: `realtimeLanguages` admite detección automática, un idioma o español e inglés, y se aplica al reiniciar el servidor. El selector de idioma de entrada y el resultado real con reuniones multilingües aún requieren validación con audio representativo.

El servidor inicia el procesador instalado en `data/codex-notices/bin` y la página del copiloto incluye un panel que consulta la cola local. El botón de notificaciones solicita permiso al navegador y permite mostrar avisos de sistema mientras la página esté abierta. Se comprobaron los dos tipos de eventos con sesiones locales de Codex Desktop. Una sesión con coordinación en la nube puede no ejecutar hooks locales.

## Preparación

Compilar desde la raíz del proyecto:

```powershell
cargo build --locked --manifest-path rust/app/Cargo.toml --bin pilot --bin codex-notices
```

El ejecutable admite `hook`, `watch` y `once`, seguidos de una carpeta absoluta. `hook` recibe un evento JSON por stdin y siempre responde `{}`: no aprueba ni deniega permisos. `watch` procesa la cola en un solo proceso; `once` procesa los eventos disponibles y termina. Por ejemplo, con una carpeta de prueba existente y aislada:

```powershell
$cola = Join-Path (Get-Location) 'tmp/codex-notices'
& ./rust/app/target/debug/codex-notices.exe watch $cola
```

El instalador `scripts/install-codex-notices.ps1` copia el ejecutable compilado a `data/codex-notices/bin`, añade ambas entradas al archivo de usuario y guarda una copia previa en `tmp/codex-hooks-before-notices.json`. Las definiciones instaladas se marcaron confiables. Una sesión que ya estaba abierta antes de habilitar los hooks no emitió un aviso en la prueba; cerrar y reanudar puede ser necesario, pero todavía no se ha comprobado. La copia instalada permanece fuera de la carpeta de compilación; actualizarla requiere volver a compilar y ejecutar el instalador.

## Datos y comportamiento

La cola solo conserva identificadores de sesión y turno, el último mensaje de `Stop` o la herramienta y descripción de `PermissionRequest`. No guarda argumentos arbitrarios de herramientas. Estos campos pueden contener información privada; la carpeta y sus avisos deben protegerse y borrarse cuando ya no se necesiten. El texto se envía al proveedor configurado para generar el resumen. No se registran credenciales deliberadamente, pero el contenido de una conversación podría incluirlas.

Un aviso se guarda por evento en `notices`, con el evento reducido, el modelo y el resumen. Si falla la inferencia, el evento sigue en la cola y se reintenta con espera creciente hasta cinco minutos; el panel informa el fallo. Los eventos pendientes sobreviven a reinicios y no se repite la inferencia si el aviso ya se guardó antes de una interrupción. Ejecutar un único observador por carpeta. El botón de limpieza borra únicamente avisos procesados, no los pendientes.

Las ejecuciones de Codex iniciadas por el propio copiloto establecen una marca para que sus hooks no generen más avisos y evitar bucles. En esta instalación se comprobó `gpt-6-luna` con eventos ficticios de los dos tipos fuera del aislamiento de esta sesión; el aislamiento impedía a Codex acceder a su estado local.

`Stop` indica el fin de un turno, no que la tarea esté completada. La descripción del permiso es opcional; cuando falta, hay que revisar la solicitud original en Codex. El aviso muestra el estado como no confirmado: el hook por sí solo no confirma si la solicitud sigue pendiente o si ya se resolvió. El protocolo app-server documenta eventos para seguir el estado en una conexión suscrita, pero no se ha verificado una conexión compatible como observador a las sesiones existentes de Desktop. No se ha verificado la cobertura de todas las solicitudes de autorización.
