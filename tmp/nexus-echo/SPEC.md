# Nexus Echo nativo con servicios bajo demanda

Estado: spec para implementación. Decisión de Sebastián: opción 3 de organización de procesos. El producto debe funcionar en Windows y macOS; el primer piloto sigue aislado en `tmp/nexus-echo` y se valida inicialmente en Windows. En ambas plataformas debe grabar micrófono y una ventana seleccionada, recuperar la parte confirmada tras una interrupción y exportar un archivo reproducible. macOS es alcance obligatorio, no está implementado ni validado todavía.

## Decisión

| Opción | Ventaja | Desventaja | Esfuerzo inicial estimado |
|---|---|---|---|
| 1. GPUI y servidor único | Reutiliza la API y tiene pocos procesos | Captura y transcripción comparten ciclo de vida si se agregan al servidor | 6–10 jornadas |
| 2. GPUI y núcleo en un proceso | Simplifica el transporte y el paquete | Obliga a extraer el núcleo y un fallo de captura puede cerrar la interfaz | 10–16 jornadas |
| **3. GPUI y servicios bajo demanda (elegida)** | Aísla fallos y permite descargar captura y transcripción de memoria | Exige supervisión, contratos y pruebas entre procesos | **10–18 jornadas** |

Estimaciones en jornadas-persona para la prueba Windows de alcance equivalente, excluyendo macOS, instalador y paridad total de proveedores. Se recomienda la opción 3 por el control de cuándo inicia y termina cada función. El ahorro en RAM se decide por medición.

La opción 3 de esta tabla organiza procesos; no presupone cambiar el codificador ni demuestra un ahorro de memoria durante la grabación. La anterior estimación conversacional de 120–200 MiB para una nueva arquitectura carecía de mediciones comparables que la respaldaran y se retira como proyección. No se acepta ninguna vía de codificación solo por ese supuesto ahorro.

## Vía de captura y codificación multiplataforma

La organización de procesos ya elegida es independiente de esta decisión técnica. Estimaciones orientativas en jornadas-persona adicionales, sujetas a una prueba de viabilidad y a disponibilidad de equipos; no incluyen instaladores firmados ni una garantía de memoria.

| Alternativa | Ventaja | Desventaja | Esfuerzo estimado |
|---|---|---|---|
| A. Copia CPU y duplicación del último fotograma | Reutiliza el prototipo y simplifica la propiedad de memoria | La prueba 640×360 excede el presupuesto; costo de copia y resolución limitada | 2–4 jornadas para ampliar y evaluar, sin garantía de cumplir memoria |
| B. Adaptadores y codificadores nativos por plataforma | Reutiliza aceleración y selección nativas; núcleo y contratos comunes | Exige implementación y validación separadas, con gestión específica de buffers y permisos | 5–10 jornadas para prototipos comparables en ambas plataformas |
| C. Capa común de medios multiplataforma con adaptadores nativos | Puede compartir más procesamiento y codificación entre sistemas | Dependencias y empaquetado adicionales; no elimina las APIs ni pruebas específicas y puede aumentar memoria | 7–14 jornadas para elegir y evaluar una implementación en ambas plataformas |

Recomendación provisional: B, empezando por un prototipo medible y reutilizando la persistencia y los contratos existentes. Su justificación es compatibilidad, aislamiento de las diferencias entre sistemas y acceso a funciones nativas; no hay evidencia de que reduzca la RAM respecto de C o cumpla 150 MiB. Evaluar C con el mismo escenario si B no cumple; A sirve como control experimental, no como solución aceptada. No integrar una alternativa como definitiva hasta medirla, incluidas fuentes estáticas y móviles. Los rangos son estimaciones de planificación sin prototipos comparativos y deben revisarse al obtener datos.

En Windows se conserva Windows Graphics Capture y WASAPI. En macOS investigar ScreenCaptureKit para selección y video, y captura de micrófono compatible con la versión mínima que se elija; evaluar VideoToolbox para codificación, sin asumir aceleración disponible. Apple documenta selección de ventanas y permisos de captura mediante [ScreenCaptureKit](https://developer.apple.com/documentation/ScreenCaptureKit) y aceleración de codificación opcional en [VideoToolbox](https://developer.apple.com/documentation/videotoolbox/kvtvideoencoderspecification_enablehardwareacceleratedvideoencoder). Confirmar disponibilidad por versión, arquitectura, permisos de pantalla y micrófono, comportamiento del selector, firma y empaquetado antes de fijar los mínimos. No asumir paridad funcional por compartir GPUI.

Compartir protocolo NDJSON, modelo de grabación, manifiesto versionado, recuperación, exportación y pruebas de contrato; encapsular selección, captura, relojes, permisos, codificación y cierre de procesos dependientes del sistema. No pasar buffers de medios por NDJSON. La propiedad y vida útil de los buffers, conversión de formatos y límites de colas deben estar documentados y verificados para cada adaptador. Cuando la fuente estática no produzca fotogramas nuevos, mantener una imagen válida con tiempos monotónicos sin falsear audio ni generar crecimiento de memoria; probar cierre y cambio de tamaño.

## Procesos y propiedad de datos

| Proceso | Arranque y cierre | Responsabilidad |
|---|---|---|
| GPUI 0.3.0 | Al abrir la app | Interfaz, selector de ventana, supervisor y estado visible. Trabajo de red y disco fuera del hilo de UI. |
| Servidor Rust existente | Al abrir el espacio de reuniones. Cierre por stdin, con plazo y terminación de respaldo | Estado de reunión, contexto, transcripción textual, revisiones y credenciales. Reutilizar API HTTP local y eventos SSE. |
| Worker de captura Rust | Tras confirmar la fuente y pulsar Grabar. Cierre después de confirmar el último fragmento | Micrófono, ventana, sincronización, codificación y único escritor del directorio audiovisual. También puede invocarse en modo recuperación o exportación, sin abrir dispositivos. |
| Servicio de transcripción | Solo al habilitar transcripción y llegar audio. Cierre tras vaciar la cola o cancelar | En la siguiente etapa, conectar Whisper existente o el proveedor configurado. El proveedor remoto y sus credenciales se manejan desde el servidor existente. Un servicio ya gestionado fuera de la app permanece bajo su propio supervisor. |

El piloto arranca con perfil explícito de prueba y almacenamiento propio. Lanzar el servidor copiado sin el ejecutable de avisos de Codex. API limitada a loopback con puerto efímero, sin proxy y con comprobación del origen real. El supervisor solo administra sus propios hijos. En Windows, validar Job Objects para el cierre ante caída del supervisor. [Job Objects](https://learn.microsoft.com/en-us/windows/win32/procthread/job-objects).

## Contratos

- Servidor: conservar `/state`, `/context`, `/mode`, `/events` y revisión. Al reconectar, consultar la instantánea y refrescar tras reconectar SSE. Mostrar estado degradado y desactivar comandos que requieren servidor. Reutilizar el anuncio de puerto y el cierre por stdin existentes.
- Captura: stdin/stdout con NDJSON v1, stderr para diagnóstico. Cada comando lleva versión, request_id y recording_id, salvo handshake. Comandos `hello`, `start`, `stop`, `recover`, `export`, `cancel_export`, `shutdown`. Respuestas correlacionadas y eventos `ready`, `recording`, `fragment_committed`, `stopped`, `exported`, `export_cancelled`, `error`. Los eventos llevan secuencia. Un solo comando activo que modifique cada grabación; la cancelación solicita detener la exportación activa y el evento terminal comunica el resultado real, incluida una publicación que ya terminó. Después de reconectar se consulta el manifiesto. Los fotogramas y el audio no cruzan este canal.
- En Windows, el selector del sistema devolvió una selección vacía en la sesión de prueba. El piloto usa por ahora una lista propia en GPUI con elección explícita y comprobación de identidad en el worker; conservar la alternativa del selector del sistema para reevaluación. Captura con Windows Graphics Capture y micrófono por WASAPI. El servidor ya usa `wasapi 0.28.0` para loopback por aplicación, que queda como integración posterior y distinta del micrófono. [Windows Graphics Capture](https://learn.microsoft.com/en-us/windows/apps/develop/media-authoring-processing/screen-capture), [WASAPI](https://learn.microsoft.com/en-us/windows/win32/coreaudio/wasapi). En macOS evaluar primero el selector recomendado por ScreenCaptureKit y respetar los permisos del sistema.

## Grabación y recuperación

- Perfil de referencia: hasta 1280×720 a 15 fps y micrófono mono. Probar segmentos MP4 independientes de 2 s con H.264/AAC y marcas de un reloj monotónico común. Validar encoder y remultiplexación en Windows antes de fijar el contenedor. Mantener colas acotadas. Ante retrasos, registrar discontinuidades y detener con error si la pérdida supera la tolerancia de sincronización.
- Cada grabación tiene identificador propio y manifiesto versionado con formato, secuencia, tiempos, tamaños y estado. Cerrar y sincronizar cada fragmento temporal, publicarlo en el mismo volumen y después confirmar su entrada en el manifiesto con reemplazo atómico. Solo entonces emitir `fragment_committed`. El piloto cubre cierre forzado de procesos.
- Recuperar en lectura secuencial los fragmentos confirmados y válidos. Informar por separado incompletos, segmentos huérfanos y huecos de tiempo. Si falla la validación de un segmento intermedio, permitir exportar el prefijo continuo y mostrar dónde se cortó.
- Exportar a MP4 por flujo, preservando sincronía y sin cargar la grabación completa. Escribir primero un temporal junto al destino y publicar al completar. Si se cancela o falla, conservar los fragmentos fuente y el destino previo. Mostrar errores de permisos y disco lleno.

## Entregas y subagentes de implementación

Lanzar tres subagentes `worker` con modelo explícito **`gpt-6.1-terra`**, en paralelo una vez acordado el contrato NDJSON. Compartir el spec y el contexto. Cada agente debe saber que los demás están editando el mismo workspace, respetar archivos ajenos y limitarse a su propiedad. El coordinador conserva Cargo.toml, Cargo.lock, protocolo compartido, integración y medición final.

| Subagente | Propiedad exclusiva dentro del experimento | Entrega |
|---|---|---|
| UI y supervisor | `src/main.rs`, `src/supervisor/` | Grabación desde la ventana real, estado visible, cliente asíncrono, lanzamiento y parada de hijos, manejo de desconexión. |
| Captura Windows | `src/bin/capture-worker.rs`, `src/capture/` | Captura de ventana de prueba y micrófono, sincronización, colas y emisión de segmentos. Probar primero con una fuente controlada. |
| Persistencia y exportación | `src/recording/`, `fixtures/` | Confirmación de segmentos, recuperación tras cierre forzado, exportación y validación con datos de prueba. |

Los tres trabajos pueden partir con fixtures del protocolo. Después de integrar, el coordinador ejecuta la prueba real desde GPUI y enruta cada fallo a su propietario. Diseñar el núcleo común desde el inicio; implementar y validar el adaptador macOS en una etapa propia antes de declarar completo el alcance multiplataforma. Incorporar transcripción a demanda, audio de reunión y revisión con proveedores en una etapa posterior mediante pruebas independientes.

## Criterios de aceptación del piloto

1. Arrancar en Windows x64 desde un perfil nuevo y usar la UI visible para capturar una ventana de prueba y micrófono durante 30 s. Confirmar video en movimiento, pista de audio audible y desfase absoluto de hasta 150 ms en un marcador al inicio y al final.
2. Repetir con cierre forzado del proceso de captura y reinicio de la app. Verificar la presencia de todos los segmentos confirmados, ausencia de procesos huérfanos y pérdida de cola de hasta 3 s con el perfil de referencia. Exportar un MP4 que abra el reproductor del sistema, con duración coherente con el prefijo recuperado.
3. Verificar cancelación del selector, desconexión del micrófono y disco lleno. La app debe informar el estado y preservar los segmentos confirmados. En reposo no debe haber worker de captura ni de transcripción.
4. Ejecutar tres veces en el mismo equipo con compilación release y ventana visible. Muestrear cada segundo memoria privada, memoria residente, CPU y GPU cuando esté disponible. Informar cada proceso y la suma, y registrar picos en arranque, 30 s en reposo, captura, recuperación y exportación. Añadir una captura de 10 minutos para comprobar que la RAM no crece proporcionalmente al tiempo.
5. Presupuesto inicial a validar: memoria privada agregada ≤85 MiB en reposo y ≤150 MiB de pico durante captura o exportación local, excluyendo inferencia y declarando GPU por separado. Si se supera, perfilar el responsable antes de ampliar el piloto. Comparar con Tauri solo con el mismo procedimiento, fuentes y métricas.
6. Repetir los criterios funcionales en macOS, incluidos permisos concedidos y denegados para pantalla y micrófono, selección explícita, ventana estática y móvil, cambio de tamaño/cierre, detención, cancelación de exportación y recuperación tras cierre forzado. Probar en un Mac real compatible, registrar versión de macOS, arquitectura y modelo; no declarar validación por compilación cruzada o por documentación.
7. Medir Windows y macOS por separado con el mismo perfil y fases. En macOS registrar además la huella física agregada de procesos propios y la memoria de GPU/unificada cuando las herramientas lo permitan, indicando definición, método, procesos excluidos y limitaciones para evitar sumas duplicadas. El límite de 150 MiB es una meta inicial por plataforma; la métrica equivalente y su aplicación en macOS deben definirse antes de declarar cumplimiento. Usar un muestreo que incluya procesos auxiliares breves y picos o declarar la cobertura insuficiente. Comparar alternativas con fuente, duración y perfil equivalentes; informar picos y estabilidad, no una proyección como resultado.
8. Grabar desde la interfaz una fuente estática durante al menos 30 s, además de la fuente móvil, sin interrupción por ausencia de fotogramas; verificar duración, reproducción y continuidad audiovisual. Probar cambio de tamaño y cierre de la ventana con estados informados y segmentos confirmados recuperables.

## Evidencia disponible

- Comprobado: GPUI 0.3.0 y servidor Rust de Windows intercambiaron contexto y modo. El texto importado se recuperó después del reinicio. La última muestra fue 66,3 MiB residentes y 69,6 MiB privados sumados, a los 15 s y con lanzamiento oculto. No mide captura ni GPU.
- Documentado: GPUI tiene APIs previas a 1.0. Fijar `gpui` y `gpui_platform` en 0.3.0 para el piloto. [GPUI oficial](https://github.com/zed-industries/gpui).
- Comprobado parcialmente en Windows: selección propia y grabación/exportación visibles, cancelación visual de exportación con destino previo preservado y pruebas de recuperación; ver `README.md` y `VISUAL-MEASUREMENT.md` para alcance y limitaciones. La ruta principal aún se detiene con una fuente estática; el prototipo de duplicación es experimental. Una muestra del prototipo estático alcanzó 222 MiB privados solo del worker, sin UI ni GPU. La línea base móvil a 1600×900 alcanzó 160,74 MiB privados del worker sin UI ni GPU (`bench-memory/README.md`). No son comparaciones equivalentes ni justifican una predicción para otra arquitectura.
- Pendiente: funcionamiento estático integrado, audio audible y sincronía medida con marcadores, pruebas de permisos y desconexión, presupuesto agregado, transcripción a demanda y empaquetado. macOS no se ha implementado ni probado; versiones mínimas y arquitecturas compatibles de ambos sistemas se fijan tras validar selección, permisos y encoder en equipos objetivo.
