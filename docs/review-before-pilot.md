# Revisión antes de la siguiente prueba

Revisión realizada el 11 de diciembre de 2026 sobre el paquete independiente. Estado: prototipo en validación; pendiente prueba completa con dispositivos y reunión reales.

## Correcciones realizadas

| Hallazgo | Corrección | Evidencia |
|---|---|---|
| Reanudar podía dejar audio capturándose tras fallar el grabador; doble clic podía solapar operaciones | Inicio coordinado, limpieza de fuentes ante error y bloqueo mientras cambia el estado | Regresión con fallo de grabador y doble reanudación |
| El panel de grabaciones quedaba dentro de la vista que se oculta al finalizar | Panel accesible desde el espacio principal, también después de finalizar | Chrome real: panel visible con vista de reunión oculta |
| El guardado automático no actualizaba el selector del historial | Evento de guardado que actualiza la lista al completar la escritura | Chrome real: dos sesiones guardadas y dos entradas en el selector |
| La prueba de micrófono podía recibir permisos después de cancelarse o de iniciar otra captura | Cancelación por versión; los streams tardíos se detienen; se bloquea el botón durante la prueba | Regresión con resultado de permisos tardío |
| Tras reconectar, el consejo podía verse sin quedar disponible para lectura por voz; una respuesta de voz tardía podía cruzar un reinicio | Restauración de la tarjeta visible, coalescencia de clics y descarte de voz obsoleta | Regresión de snapshot, doble clic y reset |
| El navegador podía perder la activación del clic antes de abrir el selector de pantalla | Solicitud de pantalla antes de las comprobaciones de red; reutilización de esa misma fuente y liberación al cancelar | Regresiones de orden y limpieza; pendiente validar selector nativo con dispositivos reales |
| Un bloqueo de reproducción podía quedar oculto | La reproducción propaga el error al control de lectura | Revisión del flujo; pendiente probar bloqueo real de autoplay |

## Comprobado

- 64 pruebas automatizadas aprobadas, compilación TypeScript y arranque del servidor compilado con datos aislados.
- Dos grabaciones de unos dos segundos en Chrome con video y tonos sintéticos, MediaRecorder e IndexedDB reales. Ambas completaron; historial actualizado; descarga accesible; fuentes originales conservadas; sin nuevos selectores desde el grabador.
- La prueba de Chrome confirmó la política de silenciar el asistente cuando la fuente se declara como audio del sistema. No acredita por sí sola exclusión acústica ni selección correcta de dispositivos físicos.
- No se realizaron inferencias pagadas durante esta revisión.

## Siguiente prueba propuesta

| Prioridad | Prueba | Criterio para aprobar |
|---|---|---|
| P0 | Reunión de 10 minutos con audífonos y la aplicación de videollamada habitual | Voz propia y cliente inteligibles; pantalla correcta; grabación desde el inicio |
| P0 | Pausar, reanudar y finalizar; descargar y reproducir todos los segmentos | Ningún segmento perdido; archivos reproducibles con ambos audios y cierre correcto |
| P0 | Cancelar permisos de pantalla/micrófono y volver a iniciar | Error visible y fuentes liberadas; el segundo intento funciona |
| P0 | Desconectar el micrófono y detener compartir pantalla | Aviso claro; no se presenta como captura completa; se conserva lo grabado |
| P1 | Cliente hablando de forma continua y después cambiando de tema | Tarjeta estable, siguiente consejo relevante y contexto correcto; registrar consejos tardíos o ya resueltos |
| P1 | Consejos de voz con audio de pestaña y con audio del sistema | Voz manual audible en pestaña; silenciada con audio del sistema; sin voz del asistente en el archivo |
| P1 | Sesión de 30–60 minutos y recarga tras finalizar | Exportación reproducible, recuperación local y consumo de memoria aceptable |
| P1 | Instalación en otro computador | Ejecutar README desde cero sin rutas, claves ni dependencias del equipo original |

Las mejoras siguientes dependen de esos resultados: una comprobación previa más visible de dispositivos/almacenamiento; marcas de antigüedad para consejos pendientes; y un inicio guiado para reducir errores de permisos. Se recomienda priorizar fiabilidad antes de añadir más proveedores o funciones.

## Documentación consultada

- [MediaRecorder.stop](https://developer.mozilla.org/en-US/docs/Web/API/MediaRecorder/stop): el guardado final llega mediante eventos; no basta con llamar a stop.
- [getUserMedia](https://developer.mozilla.org/en-US/docs/Web/API/MediaDevices/getUserMedia): permisos y resolución de la solicitud de captura.
- [showSaveFilePicker](https://developer.mozilla.org/en-US/docs/Web/API/Window/showSaveFilePicker): interacción explícita para seleccionar destino.
- [getDisplayMedia](https://developer.mozilla.org/en-US/docs/Web/API/MediaDevices/getDisplayMedia): activación del usuario y elección de pantalla en el navegador.
