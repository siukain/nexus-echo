# Sesiones de implementación · Nexus Echo V2

Modelo solicitado para todas las sesiones: gpt-6.1-terra. Se ejecutaron las once sesiones con Terra 6.1. El estado indica aceptación funcional, no actividad del agente. Cada fila corresponde a una sesión independiente de implementación o validación.

| Sesión | Encargo | Líneas de [SPEC.md](SPEC.md) | Estado |
|---|---|---|---|
| S01 | M10 · CI y arranque del piloto | 93–95 | Verificación local |
| S02 | M02 · Diagnóstico | 31–35 | Falta dispositivo real |
| S03 | M08 · Recuperación | 77–87 | Pruebas sintéticas |
| S04 | M03 · Captura y memoria | 73–75 | Excede objetivo |
| S05 | M09 · Estado | 89–91 | Pruebas de eventos |
| S06 | M01 · Panel | 45–47 | Falta prueba de uso |
| S07 | M05 · Pauta | 53–55 | Pruebas locales |
| S08 | M04 · Consejos | 49–51 | Falta evaluación humana |
| S09 | M07 · Revisión | 61–65 | Prueba de reloj |
| S10 | M06 · Clientes | 37–39 | Pruebas SQLite |
| S11 | Prueba integral y auditoría M01–M10 | 119–127 | Validación parcial |

Encargos detallados para [S01–S04](01-base.md), [S05–S08](02-vivo.md) y [S09–S11](03-continuidad.md). Las líneas corresponden a la versión del 15 de diciembre de 2026. Si cambian, localizar por identificador. Prevalecen el spec y sus criterios de aceptación.

## Instrucción reutilizable para cada sesión

> Ejecuta solo la fila asignada en SESIONES.md y su encargo. Lee el apartado completo del spec, las evidencias previas necesarias y los contratos afectados (107–117). Para UI añade diseño transversal (67–69) y solo la imagen pertinente. Respeta AGENTS.md, consulta documentación oficial de la versión usada y reutiliza integraciones existentes. Implementa y prueba en la carpeta indicada. Registra por criterio el resultado y la ubicación de la evidencia. Si falta hardware, deja la prueba física pendiente. Actualiza tu fila y entrega al siguiente módulo los cambios de contrato o bloqueos. No declares aprobado lo que no se haya probado.

## Coordinación y consumo

- Empezar por S01 y seguir el orden del spec. Evitar escrituras simultáneas en el mismo árbol. Si falta equipo físico, avanzar en tareas independientes dejando el hito abierto.
- Usar contexto nuevo sin historial de chat. Buscar símbolos antes de cargar archivos grandes. Guardar logs localmente y comunicar solo errores relevantes. Ejecutar pruebas específicas al cambiar código y la suite de integración al cierre de cada hito.
- Al cerrar, añadir debajo una entrada breve con ID, criterio, resultado, comando o evidencia, pendiente y efecto en la sesión siguiente. Estados permitidos: pendiente, en curso, parcial, bloqueada o verificada.
- S11 revisa los diez registros y repite pruebas afectadas por cambios posteriores. Reportar por separado fallos, cobertura incompleta y requisitos satisfechos. La evidencia de Windows no valida macOS.

## Registro de ejecución

Corte del 15 de diciembre de 2026. Se reutilizaron las integraciones del piloto y se compilaron los cambios juntos. La [validación](VALIDACION.md) separa las pruebas locales de la aceptación en reunión real.

| Sesión | Entrega y evidencia |
|---|---|
| S01 | Flujo de CI para Windows, compilación y paquete por lista permitida con SHA-256. Prueba local de reinicio con perfil aislado. |
| S02 | Selección de micrófono y aplicación, nivel durante ocho segundos, cancelación, autorización y comprobación de almacenamiento y proveedor. |
| S03 | Pausa y continuación sobre el manifiesto, registro de huecos, reconexión sin reenviar audio y descarte de eventos tardíos. Recuperación ante interrupciones y disco lleno probado por simulación. |
| S04 | Captura convencional y ruta opcional por tubería. Comparación de procesos en Windows. El codificador NVENC superó la tolerancia de inicio y quedó desactivado por defecto. |
| S05 | Estado SSE consolidado, canales acotados, generación y secuencia. Prueba de 10.000 actualizaciones y cierre único. La extracción de controladores de Demo sigue siendo gradual. |
| S06 | Ventana compacta, fijación, controles y atajos. Falta verificar foco y comodidad con la aplicación real de llamadas. |
| S07 | Pauta corregible, revisión de informes y recordatorios. Cinco objetivos, avance 3 → 4 → 3 y respuesta tardía. |
| S08 | Cola de tres pendientes, fuente, descarte y valoración. Veinte diálogos etiquetados y casos de alertas. La prueba de reglas locales no demuestra relevancia en reuniones reales. |
| S09 | Búsqueda, marcadores, citas, propuestas por validar, anclas de medios y reloj de WPF. Salto a 24 min 18 s dentro del margen de 500 ms. |
| S10 | Fichas locales SQLite, validación de intervenciones, antecedentes, exclusión, desvinculación y borrado. Pruebas de migración, reinicio y clientes homónimos. |
| S11 | Integración sintética, exportación, medición y verificación de sincronía con pulsos. Ver los límites en la matriz de validación. |
