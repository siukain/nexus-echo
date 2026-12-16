# Encargos Terra 6.1 · asistencia en vivo

Trabajar en orden y entregar evidencia y pendientes de cada sesión antes de iniciar la siguiente. La fuente normativa es [SPEC.md](SPEC.md), módulos y criterios de aceptación correspondientes. Conservar contratos del supervisor y manifiesto. Revisar documentación oficial de las versiones bloqueadas y las integraciones existentes antes de cambiar código; distinguir lo documentado, comprobado y pendiente.

## S05 · M09 · Separación del estado

Inspeccionar `tmp/nexus-echo/src/main.rs`, `src/supervisor/` y `src/capture/`. Extraer gradualmente controladores, manteniendo navegación y foco en la ventana. Identificar eventos por sesión, generación, secuencia y tiempo monotónico; consolidar valores reemplazables y asegurar cierre, error y segmentos mediante vía acotada y recuperación.

**Salida:** inyectar 10.000 niveles con cierre intercalado; comprobar cola acotada, último valor y cierre único. Cambiar sesión durante inferencia y verificar aislamiento y ausencia de procesos en reposo. Registrar comandos, resultados y límites. Dependencia: contratos actuales de captura y recuperación.

## S06 · M01 · Panel compacto

Sobre M09, revisar `tmp/nexus-echo/src/main.rs`, `src/session_ui.rs` y `src/meeting_ui.rs`. Implementar ventana compacta, controles persistentes, posición visible, fijación y atajos configurables con alternativa local, según el spec.

**Salida:** probar escalas 100 %, 150 % y 200 %, desconexión de monitor y teclado; documentar foco al llegar consejos y exclusión del panel en captura de ventana. Advertir exposición posible al compartir escritorio completo. Pendiente: verificar APIs GPUI bloqueadas y pruebas físicas Windows.

## S07 · M05 · Pauta dinámica

Sobre M09 y M01, revisar `tmp/nexus-echo/src/meeting_agenda.rs` y `src/meeting_ui.rs`. Separar tema activo del estado de objetivos; exigir evidencia para transiciones automáticas y proteger correcciones manuales. Implementar recordatorio único cuando exista hora de cierre.

**Salida:** ejecutar el caso de cinco objetivos del spec, incluida respuesta tardía tras corrección; verificar ausencia de progreso sin pauta. Adjuntar evidencia navegable y pruebas. Pendiente: comprobar integración real con tiempos y transcripción.

## S08 · M04 · Consejos oportunos

Sobre M09, M01 y M05, localizar y reutilizar políticas y prompts existentes junto con `tmp/nexus-echo/src/live_transcription_ui.rs` y `src/capture/transcription_session.rs`. Filtrar respuestas obsoletas o de otra sesión, conservar tarjeta estable y hasta tres pendientes; registrar acciones y evaluación.

**Salida:** evaluar 20 diálogos etiquetados según el spec, con cero cruces y preguntas resueltas en casos deterministas; registrar pertinencia humana, latencia y llamadas por minuto, incluida decisión de callar. Pendiente: construir corpus y verificar proveedor y condiciones reales sin datos de clientes.
