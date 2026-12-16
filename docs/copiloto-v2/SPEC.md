# Nexus Echo · Asistencia comercial en tiempo real

Especificación de producto y desarrollo · 15 de diciembre de 2026 · Propuesta para el piloto de Windows x64

**Resultado esperado.** Preparar una conversación con antecedentes verificables, recibir una sola sugerencia pertinente sin perder el foco de la llamada y salir con compromisos que se puedan comprobar en la grabación.

Este documento amplía el [spec de captura](../../tmp/nexus-echo/SPEC.md). Conserva sus requisitos de recuperación, permisos y rendimiento. Las imágenes ilustran datos ficticios. Los requisitos escritos prevalecen ante discrepancias visuales.

## Decisión de producto

| Vía | Ventaja | Desventaja | Jornadas-persona |
|---|---|---|---|
| A · Grabador con revisión básica | Permite probar la confiabilidad antes | Aporta poco durante la conversación | 13–25 |
| **B · Copiloto en vivo con memoria local** | Vincula cada consejo con un objetivo y evidencia | Exige medir pertinencia y latencia | 27–49 hasta el modo en vivo, 36–64 con revisión y memoria |
| C · Plataforma con CRM compartido | Facilita continuidad entre vendedores | Añade permisos, sincronización y operación de servidor | 45–80 preliminares |

Recomiendo B. La primera entrega valida la captura de A y mantiene la arquitectura GPUI con servicios bajo demanda. Los rangos son alternativas, no partidas acumulables. Quedan fuera la sincronización con sistemas externos, los envíos automáticos, el instalador firmado y la validación física en Mac.

## Punto de partida

- **Comprobado en el código.** El piloto usa GPUI 0.3.0, WASAPI 0.28.0 y una adaptación local de windows-capture 1.5.0. La UI ya separa módulos de reunión, captura, voz y transcripción. El arranque raíz apunta a rust/app y la interfaz experimental vive en tmp/nexus-echo. Conservar los contratos del supervisor y el manifiesto de segmentos.
- **Documentado por el proyecto.** Las [mediciones visibles](../../tmp/nexus-echo/VISUAL-MEASUREMENT.md) registran 242,5–252,3 MiB privados agregados con cobertura parcial. El [informe del piloto](../../tmp/nexus-echo/README.md) recoge una exportación de 600,021 s. Esa prueba no certifica audio audible ni sincronía.
- **Pendiente.** Probar equipos físicos, fuente estática integrada, pérdida de dispositivos, picos completos y compatibilidad de ventana flotante. El [adaptador de macOS](../../tmp/nexus-echo/SPEC-STATUS.md) tiene pruebas pendientes en Mac. Las estimaciones siguientes son propuestas de alcance.

## Recorrido y requisitos verificables

### 01 · Preparar la reunión


**M02 · Diagnóstico previo · 2–4 jornadas.** Al elegir una reunión, mostrar objetivo y pauta a la izquierda. A la derecha, seleccionar ventana, micrófono y aplicación de audio por separado. Permitir solo micrófono. Mostrar el nombre real de cada dispositivo y el alcance de captura. Distinguir audio de aplicación de audio de todo el sistema, aunque la ilustración combine ambas etiquetas. Nunca ampliar la fuente automáticamente.

Probar niveles localmente durante ocho segundos sin guardar ni transmitir la muestra. Mostrar «Sin señal todavía» ante silencio y «Dispositivo desconectado» ante pérdida real. Revisar permisos, escritura, espacio estimado y disponibilidad del proveedor seleccionado. El consentimiento parte desmarcado. Antes de transmitir, identificar proveedor, datos y posible costo. La grabación local debe poder iniciarse sin IA si el usuario elige ese modo.

**Aceptación.** Denegar permiso, cancelar y volver a probar sin reiniciar. Un resultado tardío no abre una fuente cancelada. Doble clic crea una sesión. Si falta un recurso obligatorio, indicar cómo corregirlo. Si falla solo el proveedor, ofrecer continuar localmente. Confirmar que no se envió audio durante el diagnóstico.

**M06 · Memoria por cliente · 5–8 jornadas.** Desde Clientes, crear o elegir una ficha por identificador estable. Presentar hasta tres antecedentes confirmados con fecha, origen y enlace a la sesión. Permitir revisar el resto, excluir datos de la preparación, editar y eliminar. Una reunión sin cliente sigue disponible en el historial. Vincularla después exige selección explícita.

**Aceptación.** Crear dos clientes homónimos, reiniciar y comprobar que cada uno recupera únicamente sus antecedentes. Una corrección prevalece sobre un resumen regenerado. Un dato eliminado desaparece de búsquedas y del contexto futuro. Desvincular una ficha conserva las grabaciones y explica ese efecto antes de confirmar.

### 02 · Acompañar la conversación


**M01 · Panel compacto · 3–5 jornadas.** Abrir en 360 × 540 unidades lógicas, redimensionable y con opción de fijar encima. Recordar posición dentro del área visible. Mantener siempre accesibles duración, estado de grabación, pausa y detener. Si falta altura, contraer la pauta antes de ocultar controles. Cerrar el panel vuelve a la ventana principal con indicador de grabación. Detener finaliza la sesión. Ofrecer atajos configurables para mostrar, avanzar y marcar, con controles locales si el sistema rechaza el registro global.

**Aceptación.** Probar a 100 %, 150 % y 200 % de escala, desconectar el monitor secundario y navegar por teclado. Una sugerencia entrante conserva el foco de la videollamada. Verificar en la grabación de ventana que el panel queda fuera. Advertir que compartir el escritorio completo desde otra aplicación puede mostrarlo.

**M04 · Consejos oportunos · 4–7 jornadas.** Reutilizar las políticas de consejos y los prompts existentes. Procesar intervenciones finales, asociar objetivo, fuente y versión de pauta. Antes de mostrar, descartar respuestas de otra sesión, repetidas, resueltas o de tema superado. Mantener una tarjeta estable y hasta tres pendientes. Solo una alerta crítica respaldada puede desplazarla. «Siguiente» avanza, «Ya resuelto» suprime el tema hasta nueva evidencia y el menú registra «Útil» o «Irrelevante». Sin evidencia, esperar.

**Aceptación.** Reproducir 20 diálogos etiquetados con repeticiones, cambios de tema y respuestas tardías. Exigir cero consejos cruzados entre sesiones y cero preguntas ya resueltas en los casos deterministas. Registrar pertinencia con revisión humana, latencia desde el turno final y llamadas por minuto. Meta inicial de 16 de 20 decisiones adecuadas, incluyendo los casos donde corresponde callar.

**M05 · Pauta dinámica · 3–5 jornadas.** Cada objetivo admite pendiente, parcial o cubierto. El indicador de tema activo es independiente. Solo los cubiertos suman al progreso. Toda transición automática necesita evidencia navegable. La edición manual queda protegida hasta que la persona reactive la evaluación. Si se conoce la hora de cierre, recordar una sola vez los pendientes a cinco minutos del final.

**Aceptación.** Con tres de cinco cubiertos, preguntar por el presupuesto no aumenta el contador. Una respuesta que satisface el criterio del objetivo lo lleva a cuatro. Corregirlo a parcial devuelve el contador a tres y resiste una respuesta tardía. Sin pauta, ocultar el progreso y mantener los controles.

### 03 · Revisar y validar


**M07 · Línea de tiempo · 4–7 jornadas.** Sincronizar reproductor, búsqueda, transcripción, marcadores, consejos y tareas mediante tiempos relativos de la sesión. Seleccionar una frase posiciona el video y viceversa. Mantener el desplazamiento manual hasta pulsar «Seguir reproducción». Sin video, abrir la evidencia textual. Si falta un intervalo, mostrarlo rayado, con texto accesible y sin inventar contenido.

**Regla de evidencia.** A las 24:18, «Necesitamos entregar antes de enero» expresa una necesidad. La primera fila ilustrada debe aparecer como «Por validar» hasta que haya aceptación explícita comprobable. No asignar responsable ni fecha por inferencia. Distinguir validación del usuario de confirmación del cliente. Exportar MP4 o resumen local en Markdown, separando propuestas de acuerdos confirmados.

**Aceptación.** Buscar «enero», saltar a 24:18 con error de navegación máximo de 500 ms y volver al marcador después de una pausa. Comprobar que una frase sin tiempo importada no ofrece salto falso. Cancelar una exportación conserva el destino anterior. El resumen conserva fuente y estado de cada acuerdo.

## Diseño transversal

Usar fondo grafito, superficies carbón, texto blanco suave y lima para acción principal, selección y progreso. Reservar rojo para grabación, detención y fallos graves. Acompañar color con icono y texto. Mantener foco visible, nombres accesibles, lectura por teclado y contraste objetivo de 4,5 a 1 para texto normal. En ventanas estrechas apilar columnas y mantener la acción principal visible. En todas las pantallas distinguir cargando, vacío, error recuperable y contenido disponible.

## Arquitectura y confiabilidad

**M03 · Captura y memoria · 5–10 jornadas.** Comparar el camino actual y un prototipo de codificación nativa acelerada usando la misma ventana, resolución, cadencia y audio. Reutilizar buffers, limitar cuadros en espera y liberar procesos al terminar. Mantener la ruta existente seleccionable hasta demostrar estabilidad, calidad y ahorro. Si el hardware no admite el perfil, informar el modo alternativo. Descartar el prototipo si pierde segmentos o empeora la sincronía.

**Prueba de salida.** Tres ejecuciones release visibles desde perfiles nuevos en el mismo equipo. Medir arranque, 30 s de reposo, 30 s de ventana estática, 30 s de movimiento, 10 min continuos, recuperación y exportación. Registrar cada segundo memoria privada y residente por proceso, CPU y GPU separada. Complementar con trazas de procesos breves. Objetivo agregado de memoria privada ≤85 MiB en reposo y ≤150 MiB de pico en captura y exportación local sin inferencia. Con cobertura incompleta, declarar resultado inconcluso. Verificar audio audible y desfase absoluto ≤150 ms con marcadores al inicio y final. Reportar por separado la ejecución con IA.

**M08 · Recuperación · 3–6 jornadas.** Estados de sesión previstos: preparación → inicio → activa ↔ pausada → finalización → revisión. Un cierre inesperado abre recuperación. Mantener estados independientes para grabación, transcripción y consejos. Pausar detiene adquisición y envío, confirma el segmento abierto y conserva el mapa de tiempos. Reanudar revalida las fuentes. Finalizar dos veces devuelve el mismo resultado.

| Incidente | Conducta exigida | Prueba |
|---|---|---|
| Cae la red o el proveedor | Seguir grabando localmente. Reintentar tras 1, 2, 4 y 8 s, después ofrecer reintento manual | Cortar red 30 s, recuperar sin duplicar texto |
| Falta audio para transcripción | Ampliar transcription_gap con fuente, inicio, fin y motivo. Indicar incertidumbre si falta el tiempo exacto | Saturar la cola y verificar que la grabación no se bloquea |
| Se pierde un dispositivo o ventana | Avisar, preservar lo confirmado y solicitar nueva selección explícita | Reconectar otra fuente sin capturarla automáticamente |
| Disco lleno | Detener escritura de forma controlada y ofrecer recuperar el prefijo | Simular límite de espacio y reproducir lo confirmado |
| Cierre del proceso | Reabrir el manifiesto y validar segmentos antes de exportar | Conservar todos los confirmados, perder como máximo 3 s de cola y no dejar procesos huérfanos |

Reprocesar un intervalo solo si existe audio conservado y el usuario elige proveedor y autoriza el procesamiento. Si el audio no existe, mantener el intervalo marcado. No volver a enviar automáticamente una grabación histórica.

**M09 · Separación del estado · 4–7 jornadas.** Extraer gradualmente de Demo los controladores de sesión, captura, inteligencia, reproducción y configuración. La ventana conserva navegación y foco. Cada controlador publica cambios con identificador de sesión, generación, secuencia y tiempo monotónico. Descartar eventos antiguos. Consolidar actualizaciones de niveles y estados reemplazables en el último valor. Separar los eventos de cierre, error y confirmación de segmento en una vía fiable con capacidad acotada y recuperación desde manifiesto. Evitar esperas de disco en la UI.

**Aceptación.** Inyectar 10.000 actualizaciones de nivel con un cierre intercalado. Verificar límites de cola, último valor vigente y un solo cierre registrado. Cambiar de sesión durante una inferencia y comprobar aislamiento. Al quedar en reposo, no deben persistir procesos de captura o transcripción.

**M10 · Producto nativo y pruebas · 3–5 jornadas.** Añadir primero una tarea de CI Windows para el manifiesto de tmp/nexus-echo con dependencias bloqueadas. Conservar la matriz existente. Ejecutar pruebas de estado, recuperación con datos sintéticos y compilación release. Mantener pruebas con permisos y hardware en un equipo físico identificado. Documentar un único comando de inicio nativo y comprobarlo desde una copia limpia antes de trasladar el piloto a apps/desktop. Revisar rutas del proveedor local, recursos y scripts. Conservar la versión previa hasta demostrar paridad.

**Aceptación.** Un fallo introducido en una prueba del piloto debe impedir que la validación figure aprobada. Restaurar la prueba, iniciar desde perfil limpio y verificar que el paquete excluye claves, grabaciones y datos personales. Mantener un procedimiento probado para volver al ejecutable anterior.

## Decisiones técnicas alternativas

Las opciones resaltadas son recomendaciones. Los esfuerzos de esta tabla se solapan con los módulos anteriores.

| Decisión | A | B | C |
|---|---|---|---|
| Codificación | Optimizar CPU, cambio menor con ahorro limitado, 2–4 días | **Nativa acelerada**, menor copia potencial con dependencia del equipo, 5–10 días | Motor común, comparte lógica pero suma dependencias, 7–14 días |
| Memoria de clientes | JSON, simple pero con consultas limitadas, 2–3 días | **SQLite local**, transacciones y búsqueda con migraciones, 5–8 días | Servidor, sincroniza equipos pero exige permisos y operación, 10–20 días |
| Estado | Agrupar campos, rápido pero acoplado, 1–2 días | **Controladores**, pruebas aisladas y migración gradual, 4–7 días | Actores, buen aislamiento con mayor complejidad, 10–15 días |

### Contratos mínimos de datos

| Registro | Campos esenciales | Invariante |
|---|---|---|
| Sesión | id, cliente opcional, inicio UTC, estado, versión, ruta al manifiesto | El manifiesto sigue siendo autoridad sobre archivos reproducibles |
| Tramo | sesión, fuente, inicio y fin en ms, posición en medio, estado | Una pausa o pérdida no desplaza las intervenciones posteriores |
| Evidencia | sesión, segmento, versión de texto, rango opcional | Si cambia el texto, revisar referencias afectadas |
| Objetivo y consejo | id, sesión, estado, evidencia, origen, revisión | La corrección manual prevalece |
| Antecedente | cliente, sesión de origen, evidencia, texto, vigencia, validación | Solo información vigente y validada entra en nuevas sesiones |

Usar SQLite inicialmente como índice local y almacenamiento de antecedentes. Activar [claves externas](https://www.sqlite.org/foreignkeys.html) en cada conexión. Mantener medios fuera de la base. Migrar sobre una copia, comprobar conteos y relaciones, repetir sin duplicados y probar reversión antes de cambiar el lector. No registrar credenciales, transcripciones o audio en métricas. Ofrecer eliminación por sesión con detalle de archivos y antecedentes afectados.

## Plan de entrega

| Hito | Secuencia | Jornadas | Condición para avanzar |
|---|---|---:|---|
| 1 · Grabación fiable | M10 → M02 → M08 → M03 | 13–25 | CI cubre el piloto, se recupera el MP4 y quedan documentadas las mediciones. Un presupuesto incumplido sigue abierto |
| 2 · Asistencia en vivo | M09 → M01 → M05 → M04 | 14–24 | Prueba de foco, pauta corregible y evaluación de diálogos superadas |
| 3 · Continuidad | M07 → M06 | 9–15 | Evidencia navegable, migración reversible y aislamiento entre clientes |

**Prueba integral.** Preparar una reunión ficticia con cinco objetivos, iniciar una llamada de diez minutos, alternar contenido estático y móvil, pausar, reanudar, perder la red y corregir un objetivo. Finalizar, localizar un marcador, validar un compromiso y preparar una segunda sesión del mismo cliente. Repetir con otro cliente y comprobar que no aparece el compromiso. Adjuntar versión, equipo, resultados, mediciones y fallos pendientes sin contenido real de clientes.

## Referencias para implementación

- [Rust 1.100.1, canal estándar](https://doc.rust-lang.org/std/sync/mpsc/fn.channel.html) y [Cargo test](https://doc.rust-lang.org/cargo/commands/cargo-test.html) para revisar el canal actual y las pruebas por manifiesto.
- [Microsoft, captura de audio en bucle](https://learn.microsoft.com/en-us/windows/win32/coreaudio/loopback-recording) para distinguir la mezcla del dispositivo del audio de una aplicación.
- [GPUI](https://github.com/zed-industries/zed/tree/main/crates/gpui) como referencia general. Verificar las APIs de ventana y audio contra las versiones bloqueadas antes de implementar. La documentación exacta de GPUI 0.3.0 y WASAPI 0.28.0 no se pudo comprobar en línea.
