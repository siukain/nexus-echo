# Continuidad · encargos para Terra 6.1

Referencia y criterios completos: [SPEC.md](SPEC.md), módulos M07, M06, contratos mínimos y prueba integral. Ejecutar en orden; registrar versión, cambios, comandos, resultados y pendientes en cada entrega. Antes de implementar, consultar documentación oficial de las versiones bloqueadas y revisar integraciones existentes; distinguir lo documentado, comprobado y pendiente.

## S09 · M07 · Línea de tiempo

Revisar `tmp/nexus-echo/src/session_ui.rs`, `src/session_activity.rs`, `src/main.rs`, el supervisor y el manifiesto existente. Reutilizar tiempos relativos y conservar el manifiesto como autoridad de medios. Implementar navegación entre reproducción, texto y marcadores, interrupciones visibles y revisión de acuerdos con evidencia y estado; no inferir responsables ni fechas.

**Salida:** buscar «enero» y navegar a 24:18 con error máximo de 500 ms; recuperar marcador tras pausa; texto sin tiempo sin salto; cancelar exportación conserva destino; Markdown conserva fuente y estado. Comprobar modo sin video y desplazamiento manual. Entregar resultados y evidencia pendiente con entorno identificado.

## S10 · M06 · Memoria por cliente

Depende de evidencia navegable de M07. Revisar `tmp/nexus-echo/Cargo.toml`, `Cargo.lock` y almacenamiento existente. Usar SQLite local como índice, medios fuera de la base, claves externas por conexión y migración sobre copia con conteos, relaciones, idempotencia y reversión comprobados. Solo antecedentes vigentes y validados entran al contexto; la corrección manual prevalece.

**Salida:** dos clientes homónimos aislados tras reinicio; corrección resiste regeneración; eliminación desaparece de búsqueda y contexto; vinculación explícita y desvinculación conservan grabaciones con explicación previa. Registrar cualquier migración o prueba pendiente.

## S11 · Prueba integral

Depende de M07, M06 y de los hitos previos operativos. En equipo identificado ejecutar el recorrido ficticio del spec: cinco objetivos, diez minutos con imagen estática y móvil, pausa, reanudación, pérdida de red y corrección; finalizar, localizar marcador, validar compromiso y preparar segunda sesión. Repetir con otro cliente y verificar aislamiento.

**Salida:** adjuntar versión, equipo, mediciones, resultados y fallos pendientes sin datos reales. Declarar inconcluso lo no ejecutado; la exportación previa documentada no demuestra audio audible ni sincronía. Verificar ambos en hardware antes de afirmar conformidad.
