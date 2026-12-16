# Propuesta de mejoras para Nexus Echo en GPUI

Documento complementario para una etapa posterior. El [spec multiplataforma vigente](../tmp/nexus-echo/SPEC.md) sigue en desarrollo y conserva su alcance y secuencia.

## Oportunidades del copiloto de reuniones

Esta ampliación conserva GPUI 0.3.0, los servicios bajo demanda y Windows y macOS como alcance obligatorio. El registro de implementación registra un release integrado en Windows con selectores y barras, grabación sintética exportable y avance manual de una pauta ficticia guardado. También registra controles separados de voz y resúmenes para Sesiones de Codex. Sigue pendiente demostrar audio remoto, transcripción y seguimiento automático en una llamada real. macOS tiene piezas experimentales sin validar en hardware. Las pruebas previas de esta sección conservan su alcance y fecha.

| Secuencia dentro de GPUI | Ventaja | Desventaja | Esfuerzo adicional |
|---|---|---|---|
| A. Windows primero, luego macOS | Obtiene pronto evidencia de una reunión real y reutiliza el piloto integrado | Un requisito de audio o permisos de macOS puede descubrirse tarde | 6–10 jornadas para el incremento Windows |
| B. Windows primero con prueba acotada de macOS en paralelo | Valida el flujo comercial pronto y prueba temprano las fronteras comunes de captura y transcripción | Depende de acceso a un Mac y suma coordinación | 8–14 jornadas para incremento Windows y prueba acotada Mac |
| C. Paridad de ambos antes del piloto comercial | Permite probar el mismo flujo en ambos sistemas desde el primer piloto | Retrasa el aprendizaje en Windows hasta integrar y validar captura en Mac | 15–25 jornadas para un primer piloto funcional en ambos |

Se recomienda B. Los rangos son de planificación, excluyen firma y conectores, y la prueba acotada de B no equivale a completar macOS. Mantener el contrato existente de medios, el servidor Rust local y el avance manual como control del usuario.

| Prioridad | Entrega y aceptación |
|---|---|
| P0 | Conectar audio remoto y micrófono como fuentes diferenciadas a la transcripción a demanda. En Windows evaluar el loopback por aplicación existente. En macOS comprobar captura de audio y permisos en un equipo real usando el adaptador correspondiente. Mostrar fuente ausente, pérdida de dispositivo y atraso del transcriptor por separado. Conservar fragmentos confirmados al fallar. |
| P0 | Validar una llamada real en español y un guion bilingüe. Medir por canal y proveedor desde fin de intervención hasta texto final y consejo disponible, separando el tiempo que el usuario tarda en avanzar. Registrar p50, p90, pérdidas de fuente y casos sin consejo. Comparar eco con audífonos y altavoces antes de elegir cancelación de eco. Aplicar los criterios de captura, sincronía y memoria ya definidos para cada plataforma. |
| P1 | Añadir señales de objeción, pregunta pendiente y compromiso y proponer avance de hitos en la pauta. Cada inferencia debe enlazar a un segmento o al objetivo que la origina. El usuario confirma o corrige el avance y la revisión respeta la corrección. Marcar consejos desactualizados sin reemplazar de forma inesperada la tarjeta visible. |
| P1 | Probar la revisión desde GPUI con una reunión finalizada. Reutilizar vía servidor los resultados por objetivo, citas y compromisos existentes. Añadir entrega en Markdown con referencias, responsables y plazos, mostrando los campos desconocidos como pendientes. Verificar que el informe coincida con un guion anotado y que la exportación audiovisual conserve sus criterios propios. |
| P2 | Empaquetar la app GPUI y sus componentes para cada plataforma después de validar el cierre, recuperación y arranque. Probar en un equipo limpio sin compiladores. Validar contexto documental con archivos elegidos para una reunión antes de sumar búsqueda indexada. Evaluar calendario o CRM cuando el piloto muestre trabajo repetitivo de preparación o seguimiento. |
