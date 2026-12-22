# Reunión sintética de diez minutos en Windows

El cuarto intento pasó la [prueba integral del spec](SPEC.md) a nivel de integración de componentes. Se usó la base 1962288 con cambios locales, Windows 10.0.26300, i7-12700F, WARP, FFmpeg 8.1.1, Node 24.13.0 y el proceso de captura en release. El [resultado de la ejecución](prueba-integral-windows.json) incluye el SHA-256 del ejecutable.

## Reproducción

Desde la raíz de Nexus-Echo, con escritorio de Windows desbloqueado, Rust con dependencias de ambos proyectos en caché, Node 24 y FFmpeg y FFprobe en PATH, ejecutar `node scripts/test-meeting-full.mjs`. Mantener abierta la ventana de prueba hasta que se cierre sola. La variante `--smoke` dura un minuto activo y sirve para diagnóstico.

El script imprime el directorio temporal de cada ejecución. Allí quedan el MP4, el manifiesto, la base SQLite aislada, los eventos de red, la revisión, el marcador y, al pasar, summary.json. No requiere clave de API. El servidor WebSocket escucha en loopback y la revisión usa respuestas programadas.

## Resultados

| Comprobación | Resultado observado |
| --- | --- |
| Consentimiento y canales | Inicio sin consentimiento rechazado. 21 intervenciones sintéticas únicas entre ambos canales. |
| Fuente estática y móvil | Variación media de luminancia entre fotogramas de 0 y 0,1945 en las muestras de los segundos 4 y 40. |
| Corte simulado del proveedor | 30,001 s con 14 segmentos completos dentro del corte. Ambos canales informaron incertidumbre y reintentos de 1, 2, 4 y 8 s. Reconexión manual simulada sin repetir el turno ambiguo. |
| Pausa y reanudación | 120 s activos, 7,106 s de separación entre anclas y 480 s activos. El manifiesto permaneció estable durante la pausa. |
| Agenda | Cinco objetivos. Se programó el cambio de 3 a 4 completos y la corrección a 3. La revisión posterior respetó el bloqueo manual de Plazo en parcial. |
| Recuperación y exportación | 300 segmentos contiguos de 2 s. MP4 de 600,026 s decodificado completo. Tiempo total desde el arranque de la simulación de 642,765 s. |
| Marcador | Posición 02:02,810. El primer fotograma decodificado quedó a 10 ms del destino, dentro de los 500 ms admitidos. |
| Compromiso | Cita, segmento y marcador coincidentes. Tras validación explícita simulada, la siguiente sesión de A recuperó el compromiso y el cliente homónimo B recibió cero. |

## Fallos corregidos

Los dos primeros intentos se interrumpieron durante el cierre de video, tras 79 y 251 segmentos confirmados en los registros. Se unificó la inspección de duración y formato, se reutilizó el perfil del primer segmento por sesión y se permitieron dos cierres de FFmpeg en paralelo con publicación en orden. Recuperación y exportación siguen inspeccionando los archivos.

El tercer intento saturó el finalizador tras confirmar 242 segmentos en el registro. Se amplió la cola de uno a cuatro archivos pendientes usando referencias a archivos cerrados. Se mantuvieron las comprobaciones de sincronización y compatibilidad. La exportación espera la respuesta del proceso antes de cerrar la entrada para evitar una cancelación accidental.

Las suites de regresión de Rust y Node sumaron 235 pruebas aprobadas, 0 fallidas y 12 omitidas por defecto. La integral invoca expresamente las dos pruebas de integración marcadas como ignoradas que requieren este escenario.

## Alcance pendiente

La grabación usa tono sintético. El transcriptor recibe bloques PCM programados por separado. El guion inyecta los intervalos sin transcripción según el corte medido, ejecuta las acciones de usuario por API y comprueba la lógica de la línea de tiempo. Quedan fuera los clics de extremo a extremo, la detección automática de esos intervalos en la interfaz, los permisos y dispositivos físicos, la calidad de reconocimiento y el servicio real de OpenAI.

Esta ejecución terminó normalmente. Las pruebas siguientes cubren memoria y cierres abruptos por separado.

## Revalidación de captura tras los cambios de cola

El mismo ejecutable release se usó para las [tres series](captura-post-integral.json) y los [seis cierres forzados](cierres-sinteticos.json). Su hash difiere del de la reunión anterior. Se añadió escritura con búfer antes de sincronizar y reemplazar el manifiesto, y se instrumentó el instante de publicación con el reloj monotónico QPC. Se mantuvo la validación de cada segmento.

Cada serie abrió GPUI con un perfil nuevo en Windows, sin inferencia, con una ventana sintética de 640 × 360 y tonos generados. Incluyó reposo, 64 s de imagen fija y movimiento, 600 s continuos, pausa, otros 6 s, recuperación y exportación. Los tres MP4 de 606,026 s se decodificaron sin errores.

| Serie | Reposo MiB | Fija y móvil MiB | Captura MiB | Reanudación MiB | Recuperación MiB | Exportación MiB | Cola máxima ms | Desfase máximo ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 79,51 | 142,46 | 148,84 | 141,23 | 105,41 | 111,25 | 2300 | 74 |
| 2 | 79,00 | 143,71 | 146,03 | 139,35 | 105,02 | 110,72 | 2244 | 67 |
| 3 | 79,24 | 140,74 | 146,31 | 140,39 | 105,04 | 110,34 | 2241 | 40 |

**Memoria.** Se tomó el mayor valor de memoria privada agregada entre el registro principal y el muestreo rápido del árbol. Ambos validan las fechas de creación de los procesos padre e hijo para evitar atribuciones por reutilización de PID observadas en ensayos previos. El máximo observado dejó 1,16 MiB de margen. El registro principal tuvo intervalos de hasta 1,635 s y el rápido de hasta 64 ms. La certificación del pico instantáneo sigue inconclusa según M03 por cobertura incompleta de procesos breves y métricas por segundo. El muestreo rápido registra memoria privada, sin CPU ni GPU.

**Cierre.** En 1.005 segmentos se midió el intervalo desde el primer paquete de audio del segmento hasta la publicación durable de su manifiesto. Esta medición sustituye la aproximación por fecha del archivo de sincronización, que en una serie exploratoria llegó a 3.028 ms e incluía trabajo posterior a la confirmación. En seis capturas independientes se terminó por la fuerza solo el worker alrededor de límites de segmento. Se comparó la hora de salida con la primera ancla y el final recuperado. Se recuperaron y exportaron las 16 confirmaciones, con una pérdida máxima de 2.071 ms. Dos segundos después de cada cierre no quedaban hijos directos. No se ensayó un corte de energía.

Para repetir en PowerShell 7 con las dependencias instaladas, ejecutar desde la raíz y conservar el directorio que imprime la medición.

~~~powershell
npm run build:windows
./scripts/test-capture-crash.ps1
./scripts/measure-release.ps1 -Seconds 600 -Idle 30 -Runs 3 -PipeVideo -Markers -Resume -FullSeries
node scripts/check-capture-series.mjs RUTA_DE_RESULTADOS
~~~
