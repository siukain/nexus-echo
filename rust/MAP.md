# Mapa de migración integral con bindings permanentes

Objetivo autorizado (2026-12-11): continuar todos los módulos del paquete conservando bindings permanentes y comportamiento público. No implica un instalador de escritorio ni retirar Node durante esta fase.

## Estado por unidad

El anfitrión sigue siendo Node con bindings permanentes. `Núcleo activo` significa lógica comprobada en Rust, no la eliminación del módulo anfitrión ni sus handles de runtime.

| Unidad | Estado | Rust activo / adaptador conservado |
|---|---|---|
| copilot-companion | nativo activo | Tres exports; cuerpo TS como referencia/reversión explícita |
| meeting-agenda-context | nativo activo | Contexto completo; excepción de tamaño ADR-003 aprobada hasta150 líneas |
| copilot-codex | núcleo activo | Extracción/fallos de eventos; V8 JSON.parse, procesos, sesión y cancelación Node |
| copilot-openai | núcleo activo | Parámetros y errores públicos; SDK, stream, callbacks y AbortSignal Node |
| copilot-live | núcleo activo | Payload y políticas de loopback/origen; URL/HTTP/fetch y cooldown Node |
| copilot-realtime | núcleo activo | Configuración y validación de finales; leases, reloj, clave, HTTP/fetch Node |
| copilot-events | núcleo activo | Registro/selección de destinatarios; identidad y escritura/live iteration Node |
| copilot-store | núcleo activo | Fusión, tails, truncamiento y validación de datos; fs/crypto/ICU/reloj Node |
| meeting-review-store | núcleo activo | Progreso y cobertura; fs/Zod/UUID/seguridad de rutas Node |
| meeting-review | núcleo activo | Partición por índices y cuatro predicados de evidencia Rust; Zod/JSON/evaluador Node |
| meeting-review-api | núcleo activo | Cache/versiones; rutas, handles, AbortController y callbacks Node |
| meeting-review-client | núcleo activo | Selección de resumen vigente; HTTP/TLS Node |
| copilot-server | núcleo activo | Contexto no resumido y ensamblado de prompts; orquestación/SDK/reloj/JSON Node |
| UI y AudioWorklet | runtime navegador | DOM, permisos, WebRTC, MediaRecorder, IndexedDB y renderizado continúan allí |
| servicios Python de audio | runtime externo | Motores/modelos no se reemplazan con stubs ni se presentan como Rust |

Registro compilable: `rust/native-modules.json`. El registro incluye los 12 módulos que compila npm.

## Alcance de aplicación completa

No se ejecutó `app lift` ni se retiró Node. El inventario de migración a una aplicación Rust pura detecta 191 elementos sin vinculación/evidencia suficiente y 6 familias pendientes de revisión humana (foto anterior al núcleo de evidencia). No se firmó ninguna attestation, waiver ni binding manual para ocultarlos. Esa contabilidad incluye adaptadores y exports del navegador, y no equivale al resultado de los gates de los bindings ya activos.

## Criterio de cierre

Cada export migrado requiere grabación del original, comparación exacta, gate y revisión independiente, build y suite de la aplicación. Mantener por separado el estado de módulo completo y el de un núcleo parcial: un payload o una función auxiliar migrada no completa un módulo de servidor.

No se aceptan diferencias, tolerancias, waivers ni attestations para esconder regresiones. Las partes no migrables mediante el bridge deben documentarse con evidencia antes de decidir una arquitectura distinta. No publicar el proyecto ni sustituir el asistente de OpenClaw en uso.
