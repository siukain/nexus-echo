# Nexus Echo en macOS

La aplicación de desarrollo queda en `artifacts/Nexus Echo.app`. La versión optimizada queda en `artifacts/release/Nexus Echo.app`. Ambas usan el mismo perfil salvo que definas `GPUI_EVAL_PROFILE` al arrancar desde una terminal.

## Copiloto en la barra de menús

Haz clic en la onda para mostrar el copiloto. Otro clic lo oculta, incluso si está fijado. Al cambiar de ventana, el copiloto se oculta salvo que lo hayas fijado. También puedes usar Esc o ⌘ W mientras el panel tiene el foco. También puedes hacer clic derecho en la onda y elegir **Cerrar copiloto**. Con el clic derecho puedes abrir la ventana principal, preparar una reunión, buscar en el historial, consultar clientes, pausar sugerencias, ocultar el contenido del panel o detener la captura. En Mac la captura no admite pausa.

La indicación **REC** identifica la captura activa. Ocultar el panel o cerrar la ventana principal no la detiene. Cuando termine el procesamiento, usa **Salir de Nexus Echo** desde el menú de la onda para cerrar la aplicación.

En **Configuración → General → Barra de menús** puedes desactivar la ejecución en segundo plano al cerrar la ventana y el aviso de los últimos cinco minutos antes de la próxima reunión. El aviso usa el calendario que ya cargaste y cambia el indicador de la barra sin publicar el nombre de la reunión. El inicio automático en segundo plano y el atajo ⌘ ⇧ Espacio son opcionales. Si mueves la aplicación a otra carpeta, desactiva y vuelve a activar el inicio automático para actualizar la ruta.

## Configurar la aplicación

En **Configuración → General**, abre **Guía de inicio** para preparar el asistente, el audio y el calendario. La demo usa una reunión simulada. En ventanas pequeñas, pulsa el nombre de la sección para cambiar de panel.

- **Inteligencia artificial** permite elegir el proveedor de análisis de reuniones. Local usa Ollama, Equilibrado usa Codex y Avanzado usa la API de OpenAI con cobro por uso. Se comprueba la presencia del modelo en Ollama, la sesión de Codex o la configuración de la clave de OpenAI. Esto no verifica el saldo ni ejecuta una consulta de IA. Las tarjetas no cambian la voz, el calendario, los avisos ni la transcripción. Revisa esos ajustes por separado para controlar qué datos salen del equipo.
- **Audio y voz** permite abrir Sonido en macOS y consultar el nivel máximo al hablar durante tres segundos. El medidor descarta las muestras. Para escuchar las voces locales hace falta que el servicio Kokoro actualizado esté activo. Reinicia el servicio si estaba ejecutándose antes de actualizar. La voz Realtime utiliza OpenAI y puede generar cargos.
- **Transcripción** muestra los idiomas de entrada cuando eliges Realtime. La grabación nativa con Whisper en el Mac sigue requiriendo activación antes de cada reunión.
- **Integraciones** reúne Calendario del Mac, invitaciones ICS y conexiones web. **Privacidad**, **Atajos** y **Almacenamiento** agrupan los controles del equipo.
- En [**Cuentas de IA**](cuentas-ia.md) puedes iniciar sesión, migrar claves y elegir modelos. En **Avanzado** puedes personalizar el proveedor, ajustar el rendimiento de Whisper y elegir el servicio para resumir avisos.

El resumen **En uso ahora** muestra la configuración activa. Si aparece un aviso de reinicio, cierra y vuelve a abrir Nexus Echo para aplicar las preferencias guardadas.

## Espacio de trabajo

- **Inicio** muestra actividad local y compromisos por validar de las revisiones vigentes. La fecha de actualización identifica las reuniones sin hora de inicio. Para ver próximos eventos, carga un ICS o consulta Google Calendar u Outlook. Se conserva el último calendario cargado durante la sesión. **Actualizar** vuelve a consultar solo los datos locales.
- **Buscar** permite consultar las transcripciones, los resúmenes vigentes, los responsables y las notas validadas del perfil local. Escribe la consulta y pulsa Enter. Usa ⌘K para abrir la búsqueda y Esc para limpiar el campo.
- **Clientes** agrupa las reuniones por el identificador de la ficha vinculada. Dos personas con el mismo nombre conservan historiales distintos.
- En **Reuniones → En reunión**, el **Modo enfoque** oculta la transcripción y mantiene la pauta, las sugerencias disponibles y los controles para detener la captura.
- En **Revisar**, las posibles decisiones se muestran como citas de intervenciones que empiezan con fórmulas explícitas como «Acordamos» o «Decidimos». Revisa el contexto antes de asumir que hubo acuerdo. El informe añade responsables, fechas y oportunidades de mejora cuando están disponibles.

Finder y el Dock usan el mismo [logo de Nexus Echo](../assets/NexusEcho.png). El paquete incluye el icono en varios tamaños y la aplicación lo asigna al Dock al iniciar. Para actualizar una copia abierta, termina la reunión, sal con ⌘Q y abre la versión nueva. Si habías fijado una copia anterior en el Dock, retira ese acceso y fija la nueva desde Finder.

## Prueba sin cuentas ni grabación

1. Ejecuta `npm run doctor:desktop` y después `npm run dev:desktop`. El proyecto requiere Node 24 para la memoria local. La app busca Node 24 en la instalación habitual de nvm antes de usar el PATH.
2. En **Preparar → Calendario y CRM → Abrir ICS**, selecciona [el evento ficticio](../examples/reunion-demo.ics). Elige su título para ver una propuesta de pauta. Guardarla modifica la reunión actual. El importador toma hasta 25 eventos con título y fecha de un archivo de 2 MB como máximo. Conserva la zona horaria indicada y omite eventos cancelados. No expande reglas de recurrencia.
3. En **Reuniones → Preparar → Contexto del cliente**, pulsa **Nuevo cliente**, escribe un nombre ficticio y elige **Crear y vincular**. También puedes crear la ficha desde **Clientes → Nuevo cliente → Crear cliente** y elegirla más tarde en Preparar. Al recuperar la misma reunión se consulta el vínculo de SQLite y se cargan los antecedentes vigentes, validados e incluidos. Los conectores de calendario y CRM no reciben esa memoria.
4. En **Grabación**, pulsa **Comprobar almacenamiento**. Se verifica la escritura temporal en la carpeta de grabaciones y se consulta el espacio libre. Esta acción no abre el micrófono.
5. En **Revisar**, importa una transcripción de prueba. La revisión con un proveedor se solicita por separado y puede tener costo. Con un informe vigente, copia un borrador de seguimiento o exporta propuestas a CSV. El CSV incluye cliente, acción, responsable, fecha, estado pendiente e identificadores de evidencia. Ajusta el mapeo a los campos de tu CRM antes de importarlo. Copiar y exportar solo generan contenido local.
6. En **Revisar → Grabación local → Ver historial**, selecciona una de las últimas 50 grabaciones del perfil para recuperar o exportar sus tramos. La existencia de un manifiesto no certifica la integridad del archivo. La recuperación comprueba los segmentos.

## Primer recorrido sin dispositivos

En **Reuniones → Preparar → Antes de empezar**, elige **Probar demo sin grabar**. Avanza las cinco intervenciones de Demo Andes y abre la minuta de ejemplo. La conversación, la pauta y el resumen de la simulación son ficticios y viven en memoria. No necesitas iniciar Whisper ni configurar una cuenta para esta prueba. Sal de la demo para volver a los controles de preparación.

**Diagnóstico** comprueba el servicio local, el entorno, la caché del modelo y el estado de los permisos sin solicitarlos. Un permiso pendiente puede estar sin conceder o denegado. La comprobación de pantalla puede variar al usar el selector de ventanas de macOS. El resultado muestra el estado en el momento de la consulta.

## Copiloto flotante

Abre **Copiloto flotante** desde la barra lateral o desde **En reunión**. El panel se abre fijado sobre las ventanas normales y conserva su posición y tamaño al cerrarlo. Usa **Desfijar** si quieres que otras ventanas lo cubran. Abrirlo o cerrarlo no inicia ni detiene una captura.

- **Guía** muestra la sugerencia actual con su fuente. Cuando falta evidencia, muestra el primer objetivo pendiente de la pauta. Puedes avanzar, resolver o marcar la última intervención. **Deshacer** recupera la última sugerencia omitida si su evidencia sigue vigente. **Pausar guía** silencia las sugerencias comerciales y deja activas las alertas de consentimiento. No interrumpe la captura. Si Whisper lleva más de 18 segundos sin confirmar un bloque, el panel indica el retraso.
- **Pauta** muestra los objetivos y su avance.
- **IA** permite revisar el extracto y autorizar una consulta al proveedor configurado.
- **Ajustes** incluye el recordatorio de cierre y los atajos del panel.

**Ocultar** sustituye el contenido de la reunión por una pantalla neutra y conserva los controles de captura. Solo afecta al panel. Al compartir el escritorio podrían verse el panel y la ventana principal. Para limitar lo que se ve, comparte únicamente la ventana que necesitas presentar.

## Copiloto y seguimiento

En **En reunión → Copiloto contextual**, revisa el extracto antes de enviarlo al proveedor configurado. La vista previa incluye hasta 12 intervenciones de 800 caracteres y ocho objetivos pendientes. Puedes incluir hasta tres notas vigentes del cliente. Las notas quedan fuera de cada consulta nueva salvo que las actives. Cada envío requiere confirmación y puede generar costos. Las intervenciones posteriores quedan fuera del extracto aprobado. La respuesta propone una interpretación, una pregunta, una oportunidad y una sugerencia basada en una intervención citada. Verifica la interpretación con el cliente.

Con un informe vigente, abre **Revisar → Seguimiento**. Los borradores se generan localmente a partir del informe y la pauta. Edita la minuta, el correo o la propuesta con el teclado. Usa las flechas, Inicio y Fin para mover el cursor. Los cambios se guardan en archivos locales de texto JSON en la carpeta `drafts` del perfil. Se separan por reunión y versión del informe. El contenido puede ser sensible y no se cifra por separado. Con un nuevo informe vigente puedes exportar las ediciones anteriores o descartarlas con una segunda pulsación. Los destinos y las confirmaciones de CRM son temporales. El CSV usa las tareas y fuentes del informe original y no interpreta cambios del texto libre de la minuta. El correo queda como borrador y los términos comerciales quedan por confirmar. Usa **Próxima pauta** para exportar un JSON reutilizable con las preguntas y tareas pendientes. La pauta actual se conserva.

Para registrar una nota, revisa la minuta completa, elige **HubSpot** o **Salesforce** y selecciona la empresa por nombre e identificador. La consulta de empresas no comparte la minuta. **Confirmar y crear nota** envía el texto visible al destino indicado. Si no hay confirmación, verifica el CRM antes de intentarlo otra vez para evitar duplicados. Las pruebas de ambos conectores usan respuestas simuladas.

## Acceso web a Google Calendar y Outlook

En **Configuración → Integraciones**, cada persona puede conectar sus cuentas desde el navegador si la versión incluye el [registro de escritorio del proveedor](oauth-calendarios.md). Consulta la [guía de clientes y calendario](guia-clientes-calendario.md) para gestionar cuentas o usar un archivo ICS.

## Google Calendar y Outlook en macOS

En **Inicio → Próximas reuniones** o **Preparar → Calendario y CRM**, elige **Google Calendar** u **Outlook**. Ambos botones permiten usar Calendario del Mac sin acceder al código ni configurar claves.

1. Si ya ves los eventos en Calendario del Mac, pulsa **Elegir calendario**. Si faltan, pulsa **Abrir Calendario** y usa el menú **Calendario → Añadir cuenta**. Para Google elige Google. Para Outlook de empresa o Microsoft 365, elige Microsoft Exchange si la cuenta lo admite. Inicia sesión en el sistema y activa Calendarios.
2. Vuelve a Nexus Echo y pulsa **Elegir calendario**. macOS solicita acceso completo para poder leer eventos. La aplicación consulta los calendarios disponibles y solo recupera títulos y horarios del que selecciones. No modifica eventos.
3. Elige la cuenta y el calendario. Verás hasta 25 reuniones de los próximos siete días. Puedes actualizar la lista o quitar los eventos de Nexus Echo sin modificar la cuenta. La conexión de la cuenta queda en macOS. Vuelve a elegir el calendario al abrir una sesión nueva.
4. Si la organización bloquea la sincronización, la cuenta no es compatible o prefieres evitar el permiso, exporta una invitación y usa **Abrir ICS**.

## Configuración avanzada de conexiones directas y CRM

La siguiente sección solo corresponde a administradores que usan los conectores directos. No es necesaria para el selector de macOS ni para archivos ICS.

Las consultas se hacen al pulsar cada botón. Para habilitarlas, crea un archivo de texto `.env.integrations` en el perfil. En macOS el predeterminado es `~/Library/Application Support/Nexus Echo/v2`. El archivo contiene tokens en texto plano y solo debe ser accesible por el propietario. Para crearlo sin truncar uno existente, ejecuta lo siguiente.

```sh
profile="${GPUI_EVAL_PROFILE:-$HOME/Library/Application Support/Nexus Echo/v2}"
mkdir -p "$profile"
touch "$profile/.env.integrations"
chmod 600 "$profile/.env.integrations"
```

Agrega solo las variables de los proveedores que uses. Para consultar empresas y eventos basta con permisos de lectura. La creación opcional de notas requiere permisos de escritura en el CRM. Esta versión no inicia OAuth ni renueva los tokens.

| Servicio | Variable | Qué consulta |
|---|---|---|
| [Google Calendar](https://developers.google.com/workspace/calendar/api/v3/reference/events/list) | `NEXUS_GOOGLE_TOKEN` | Hasta 25 eventos del calendario principal para los próximos 7 días |
| [Outlook](https://learn.microsoft.com/en-us/graph/api/calendar-list-calendarview?view=graph-rest-1.0) | `NEXUS_OUTLOOK_TOKEN` | Hasta 25 eventos de Microsoft Graph para los próximos 7 días |
| [HubSpot](https://developers.hubspot.com/docs/api-reference/crm-companies-v3/basic/get-crm-v3-objects-companies) | `NEXUS_HUBSPOT_TOKEN` | Hasta 25 nombres de empresas |
| [Salesforce](https://developer.salesforce.com/docs/atlas.en-us.api_rest.meta/api_rest/resources_query.htm) | `NEXUS_SALESFORCE_TOKEN` y `NEXUS_SALESFORCE_HOST` | Hasta 25 cuentas por modificación reciente. Usa un host como `empresa.my.salesforce.com`, sin protocolo ni ruta |

Elige una empresa y confirma la nueva ficha en Clientes. Comprueba antes si ya existe una ficha local con ese nombre. Los permisos o tokens incorrectos pueden producir HTTP 401 o 403.

## Audio y validación

La fuente predeterminada es el micrófono. Puedes activar **Audio de la app** antes de seleccionar la ventana. El audio que entregue ScreenCaptureKit podría incluir otras ventanas de esa misma aplicación. La mezcla usa el reloj del equipo y genera una pista mono a 48 kHz. La opción vuelve a desactivarse al regresar a reposo. Usa auriculares para evitar eco. La grabación física y la sincronía en equipos reales siguen pendientes de validación. La grabación local no activa la transcripción automática en macOS.

## Empaquetado

Ejecuta `npm run package:mac` para compilar en modo release, verificar la aplicación y generar un ZIP y su SHA-256. El paquete es para la arquitectura de compilación. Requiere Node 24 y FFmpeg con FFprobe y FFplay en el equipo de destino. Las pruebas se ejecutan con datos sintéticos y un perfil temporal. La compilación predeterminada se firma ad hoc. Para usar una identidad Developer ID instalada puede definirse `NEXUS_SIGN_IDENTITY`. La notarización y la publicación no se ejecutan. No distribuyas el piloto como una versión comercial validada.

## Copiloto local en macOS

En este equipo, pulsa **Preparar transcripción** en Preparar. El servicio escucha en `127.0.0.1:15003` y carga el modelo `small` ya disponible en la caché local. Activar el motor no inicia una grabación. **Detener motor de voz** solo aparece para un proceso iniciado por la app. Si ya hay un servicio compatible, se reutiliza. Al salir normalmente, la aplicación cierra el proceso propio. Si usas `npm run whisper:local` en una terminal, detenlo allí con Ctrl+C.

La distribución incluye los scripts del servicio. Python, sus dependencias y el modelo se instalan por separado. El lanzador busca primero `.venv/bin/python` dentro del perfil y después en la ruta del proyecto donde se compiló la app. En otro Mac, crea el entorno dentro del perfil o inicia el servicio manualmente.

En un Mac nuevo con Python 3.11 o 3.12 y uv, prepara el servicio antes del primer arranque. La última orden descarga el modelo si falta.

```sh
uv venv --python 3.11 .venv
uv pip install --python .venv/bin/python -r services/requirements-stt.txt
.venv/bin/python -c 'from faster_whisper import WhisperModel; WhisperModel("small", device="cpu", compute_type="int8")'
```

1. Elige Whisper en Configuración y reinicia si cambiaste el proveedor. En **Preparar → Grabación** activa **Transcribir en este Mac · Español (Chile)** únicamente con el consentimiento de los participantes. La opción se desactiva al terminar. El audio de la app es opcional y puede incluir otras ventanas de la misma aplicación.
2. La captura envía a Whisper por separado las fuentes habilitadas, en bloques de hasta unos seis segundos. Se identifica el canal, sin intentar distinguir las voces remotas individuales. La grabación final sigue siendo mono. La transcripción se guarda en la reunión local. La revisión con un proveedor de análisis es independiente.
3. Los medidores indican el pico de cada canal, los segundos con señal y diez segundos de silencio continuo. CPU y RAM máxima corresponden al proceso de captura. El tiempo hablado se estima con los intervalos devueltos por Whisper. Sin intervalos completos, el cálculo de participación usa palabras.
4. Las sugerencias usan frases explícitas. Un cambio de presupuesto solo se señala al detectar montos comparables. Las notas de contexto proceden de reuniones anteriores vinculadas a la misma ficha. Las notas excluidas no alimentan sugerencias. La clasificación comercial es orientativa.
5. Si falla el proceso mientras graba y existe un manifiesto, la app comprueba los segmentos guardados. No reanuda los dispositivos por su cuenta. Revisa el resultado antes de exportar. Si Whisper se retrasa o falla, puede faltar parte de la transcripción aunque el video se haya guardado.

Para verificar Whisper sin usar dispositivos, detén el servicio si estaba abierto y ejecuta `.venv/bin/python scripts/test-whisper-mac.py --release`. La prueba ocupa temporalmente el puerto 15003, usa una voz sintética de macOS y un perfil nuevo. Requiere el paquete de distribución, ffmpeg y el modelo en caché.
