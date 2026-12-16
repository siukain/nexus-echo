# Hito 1 · Encargos para Terra 6.1

Fuente y criterios completos: [SPEC.md](SPEC.md). Ejecutar en orden; cada sesión entrega cambios, pruebas, evidencia y pendientes a la siguiente. Antes de implementar, revisar documentación oficial pertinente a las versiones bloqueadas y documentación e integraciones existentes; distinguir lo documentado, comprobado y pendiente. No acceder a Environment de EasyPanel.

## S01 · M10: base verificable (3–5 jornadas)

Revisar `tmp/nexus-echo/Cargo.toml`, `tmp/nexus-echo/Cargo.lock`, `tmp/nexus-echo/README.md`, `scripts/native-verify.mjs` y los flujos existentes en `.github/workflows/`. Incorporar CI Windows del piloto con dependencias bloqueadas, pruebas sintéticas y release, conservando la matriz. Documentar un comando nativo y preparar reversión sin retirar la versión anterior.

**Salida:** demostrar que una prueba fallida bloquea CI; restaurarla, probar inicio en copia y perfil limpios y revisar que el paquete excluya secretos y datos personales. **Dependencia:** ninguna. **Pendiente físico:** permisos y hardware en equipo identificado; registrar resultado y versión.

## S02 · M02: diagnóstico (2–4 jornadas)

Partir de M10. Revisar `tmp/nexus-echo/src/meeting_ui.rs`, `capture_ui.rs`, `session_ui.rs` y contratos del supervisor. Implementar selección explícita de fuentes, diagnóstico local de ocho segundos, permisos y consentimiento según el spec, con modo local sin IA.

**Salida:** probar denegación, cancelación y reintento, resultado tardío, doble clic y ausencia de envío; verificar alternativa local ante fallo del proveedor. **Dependencia:** CI y arranque de M10. **Pendiente físico:** niveles, permisos y desconexión de dispositivos reales.

## S03 · M08: recuperación (3–6 jornadas)

Partir de M02. Revisar `tmp/nexus-echo/src/supervisor/`, `session_activity.rs` y `SPEC-STATUS.md`; conservar el manifiesto como autoridad. Implementar estados independientes, pausa, revalidación, finalización idempotente y recuperación de incidentes conforme al spec.

**Salida:** ensayar red, saturación, pérdida de fuente, disco lleno y cierre inesperado con datos sintéticos; comprobar segmentos confirmados, límite de cola y ausencia de procesos huérfanos. **Dependencia:** selección y cancelación de M02. **Pendiente físico:** reconexión de dispositivos, reproducción y recuperación de captura real.

## S04 · M03: captura y memoria (5–10 jornadas)

Partir de M08. Revisar `tmp/nexus-echo/VISUAL-MEASUREMENT.md`, `IDLE-MEASUREMENT.md`, `capture_ui.rs` y el supervisor. Comparar ruta actual y prototipo acelerado en condiciones equivalentes; conservar ruta anterior seleccionable y descartar el prototipo si pierde segmentos o empeora sincronía.

**Salida:** tres ejecuciones release con perfiles nuevos y cobertura por proceso según el spec; medir memoria, CPU, GPU, audio audible y desfase. Cobertura incompleta implica resultado inconcluso; presupuesto incumplido queda abierto. **Dependencia:** recuperación M08. **Pendiente físico:** mediciones completas y sincronía en equipo identificado; reportar IA separadamente.
