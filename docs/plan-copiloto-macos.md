# Nexus Echo · Plan para la beta local de macOS

Plan aprobado para ejecución local con pruebas sintéticas. La meta es completar una reunión de demostración desde Preparar hasta Seguimiento sin usar una cuenta externa ni una terminal durante la sesión.

## Punto de partida

La app ya tiene panel flotante, transcripción opcional con Whisper, reglas para detectar señales explícitas, análisis de extractos bajo confirmación, informes y borradores. Whisper requiere preparación y arranque manual. Los borradores pueden perderse al cambiar de reunión. La captura con dispositivos reales sigue pendiente de validación.

## Alcance de una aprobación conjunta

Implementar las fases 1 a 6 en orden, conservar los cambios existentes, editar código, pruebas y documentación, ejecutar pruebas sintéticas en perfiles temporales y generar una compilación local para Apple Silicon. Usar dependencias locales y servicios simulados en localhost. Mantener los permisos de captura y el consentimiento de cada envío. Si falta un recurso, documentar el bloqueo, probar la alternativa simulada y continuar con las fases independientes. No dar por verificado un paso omitido.

### 1. Preparación y diagnóstico

- Mostrar el estado del motor, el modelo local y el servicio de transcripción antes de empezar. Diferenciar permisos pendientes, servicio detenido y modelo ausente sin solicitar acceso a dispositivos al abrir la app.
- Permitir iniciar y detener Whisper desde la interfaz si ya está instalado. Reutilizar un servicio compatible, comprobar que responde y cerrar solo procesos iniciados por Nexus Echo.
- Añadir una demostración identificada como simulación con pauta y conversación ficticias, separada del historial real.

**Aceptación.** Simular un arranque correcto, un puerto ocupado, un modelo ausente y un fallo del servicio. En todos los casos se puede abrir la demo sin grabar.

### 2. Escucha inteligente local

- Evaluar cada intervención finalizada junto con las anteriores. Ampliar las reglas existentes para detectar precio, plazos, autoridad, competencia, intención de compra, preguntas abiertas y cierre.
- Distinguir negaciones, hipótesis y aclaraciones. Mantener la cita de origen, evitar atribuir al cliente lo dicho por el vendedor y retirar una sugerencia resuelta. Conservar la prioridad de las alertas de consentimiento.
- Proponer una sola acción visible. Evitar repeticiones y ofrecer pausa de sugerencias independiente de la captura. Mantener la IA externa bajo revisión y confirmación por extracto.

**Aceptación.** Crear al menos 40 diálogos sintéticos etiquetados, incluidos casos ambiguos y sin señal. Registrar aciertos, omisiones y falsas alertas por categoría. Exigir cero citas inventadas, cero cruces de sesión y cero solicitudes externas automáticas.

### 3. Copiloto flotante y accesibilidad

- Mostrar de forma diferenciada escucha activa, pausa, retraso de transcripción y falta de evidencia. Mostrar la pregunta sugerida antes de los detalles y permitir recuperar la última sugerencia descartada.
- Verificar teclado, lectura de controles, textos largos, cambio de idioma, pantalla pequeña y recuperación de posición al retirar un monitor.
- Comprobar que Ocultar cubre notas, fuentes y sugerencias aunque lleguen nuevos eventos. Mantener Detener accesible.

**Aceptación.** Probar en GPUI a 300 × 300, 360 × 540 y tamaño amplio. La prueba debe cubrir doble apertura, navegación, ocultación, cierre y continuidad de la sesión simulada.

### 4. Seguimiento y continuidad

- Guardar los borradores editados localmente por reunión y versión de informe. Recuperar después de reiniciar. Conservar versiones anteriores como desactualizadas y permitir descartarlas explícitamente.
- Permitir revisar tareas, responsable, fecha y fuente antes de exportar. Preparar la pauta siguiente sin sobrescribir la actual.
- Invalidar cualquier confirmación del CRM al editar, cambiar de destino o cambiar de reunión. No guardar autorizaciones ni reintentar escrituras automáticamente.

**Aceptación.** Editar y recuperar dos reuniones ficticias con el mismo cliente, regenerar un informe y simular un fallo de publicación. Verificar aislamiento, exportaciones y ausencia de duplicados. Probar cambios de almacenamiento sobre datos desechables.

### 5. Integraciones y privacidad

- Revisar estados de conexión y errores de Google Calendar, Outlook, HubSpot y Salesforce con respuestas simuladas. Mantener importación ICS y exportación CSV disponibles sin credenciales.
- Comprobar permisos insuficientes, credenciales caducadas, límites de solicitudes y tiempos de espera. Excluir texto de reuniones y secretos de los diagnósticos.
- Verificar que toda consulta de IA muestre el proveedor y el extracto, y que publicar una nota requiera destino y confirmación vigentes.

**Aceptación.** Probar cancelación, fallo y éxito con proveedores ficticios. Ningún envío con consentimiento ausente, destino modificado o contexto inválido.

### 6. Validación y entrega

- Ejecutar una reunión sintética de principio a fin, una sesión prolongada con eventos acelerados y pruebas de recuperación ante interrupciones. Medir tiempos de respuesta y crecimiento de la cola de sugerencias.
- Ejecutar pruebas de Rust, GPUI, Node y Swift, la prueba local del proveedor simulado y la de Whisper solo si los recursos están disponibles y el puerto está libre.
- Empaquetar con `npm run package:mac`, verificar firma local y SHA-256, revisar cambios con `git diff --check` y actualizar la guía.
- Entregar ZIP, resumen de cambios, resultados, pruebas omitidas y problemas reproducibles. Mantener la compilación anterior recuperable.

## Fuera del alcance aprobado

Pruebas físicas de micrófono, cámara, pantalla o llamadas, acceso a reuniones y cuentas reales, descarga de modelos, uso de servicios pagados, envío de correos, escrituras en CRM reales, migraciones sobre datos personales, publicación remota, firma con credenciales de Apple y notarización. La compatibilidad real con Zoom, Meet y Teams seguirá pendiente hasta una prueba autorizada por separado.
