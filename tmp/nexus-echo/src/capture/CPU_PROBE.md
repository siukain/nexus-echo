# Prototipo aislado de duplicación CPU

Estado: experimental. El worker permite solicitar esta vía mediante `experimental_cpu_static: true` en el comando NDJSON `start`, con una ventana seleccionada explícitamente o el selector del sistema. Usa la misma persistencia durable, pero esa integración aún no se ha probado con una ventana real. La interfaz no habilita la opción y la captura principal conserva el watchdog para ventana estática. La salida se reduce por CPU hasta 1280×720 con dimensiones pares, manteniendo aproximadamente la proporción; la textura y copia de entrada siguen teniendo la resolución original. No cumple el presupuesto de memoria en las pruebas siguientes.

La última copia BGRA ahora reutiliza su asignación en vez de reservar un nuevo vector para cada fotograma; esto reduce asignaciones temporales, pero no hay una medición que demuestre reducción del pico. Persisten varios encoders precalentados y su costo. No interpretar los resultados históricos como medición de esta versión. Falta verificar detención, desconexión, cierre, cambio de tamaño, recuperación, sincronía y memoria agregada de la ruta NDJSON.

Pruebas release posteriores, fuera del aislamiento, usando `capture-check.exe --durable-cpu-probe TITLE DIRECTORY 32` con ventanas propias estáticas y muestreo del proceso worker aproximadamente cada segundo: 640×360 registró un máximo de 253,8 MiB privados y 179,5 MiB residentes; una ventana grande registró 283,3 y 203,0 MiB, respectivamente. Se solicitó 3840×2160, pero Windows limitó su rectángulo a 3840×1460, comprobado en una ejecución separada; no es una prueba 4K completa. Cada prueba produjo 16 fragmentos recuperados sin huecos, un MP4 de 32,021 s decodificado por FFmpeg y video de 32,000 s (640×360 y 1280×486 respectivamente). El audio tenía duración 32,021 s; no se comprobó que fuera audible ni la sincronía con marcadores. Cada serie tuvo 33 muestras; no incluye FFmpeg, UI, servidor, GPU ni picos entre muestras, por lo que no es comparable al presupuesto agregado. Resultados y fixtures: `windows-static-check-df8b9d6ebb39487b94bbddfa99522a11/`. No se probó esta captura desde GPUI ni desde `start`.

El modo `--cpu-static-probe` acepta solo fotogramas 640×360, copia BGRA propia, invierte filas para el encoder, y envía fotogramas a 15 fps con marcas QPC. Captura micrófono y combina H.264/AAC al finalizar seis segundos. El modo `--cpu-segments-probe` prueba solo video: precalienta el encoder siguiente, cierra el anterior en otro hilo y admite a lo sumo un cierre pendiente. Si el siguiente encoder no está listo, el cierre anterior sigue ocupado o la cadencia se retrasa más de 150 ms, detiene con error. No crea manifiesto ni reproduce los requisitos de recuperación.

Comando de ejemplo, con una ventana de prueba propia visible y de tamaño de captura exacto 640×360 y un directorio nuevo:

```powershell
.\tmp\nexus-echo\target-capture-test\debug\capture-check.exe --cpu-segments-probe 'Nexus Echo - Fuente estatica' '.\tmp\nexus-echo\cpu-segments-nuevo'
```

Resultados medidos en este equipo, build debug:

- Prototipo audiovisual de seis segundos: 90 frames, video 6,000 s, audio 5,994 s, ambas pistas comienzan en 0; decodificación completa correcta. Pico del worker: 142.049.280 bytes privados y 110.260.224 bytes residentes; FFmpeg y GPU excluidos. La comparación de pistas no es una medición física con marcadores.
- Segmentación secuencial: tres archivos de 30 frames, pero huecos QPC de aproximadamente 284 y 259 ms entre segmentos; no apto.
- Segmentación precalentada: tres archivos de 30 frames y 1,999933 s cada uno; huecos QPC aproximados de 3,8 y 3,2 ms después de descontar la duración de un frame. Pico del worker: 221.396.992 bytes privados y 141.623.296 bytes residentes, sin audio, FFmpeg ni GPU; excede el presupuesto agregado de 150 MiB.

Pendiente antes de integrar: marcadores físicos de sincronía al inicio y al final; audio segmentado; prueba de cierre, cancelación y cambio de tamaño; backpressure bajo carga; recuperación ante proceso forzado y estabilidad de memoria prolongada. La copia CPU está acotada a 640×360 en este experimento; no extrapolar a resoluciones mayores. Los resultados de una prueba no aseguran un límite de sincronía durante toda la grabación.

Pruebas adicionales secuenciales con acceso a la sesión gráfica (debug, fuente estática propia, intervención a los 1,5 s):

- Cambio de tamaño de 640×360 a 800×450: **falló**. El proceso no detectó el cambio, terminó con código 0 y generó tres segmentos; la detección que depende de un nuevo fotograma no basta para una ventana estática.
- Cierre de la ventana: el proceso notificó error y terminó con código 1; quedaron un archivo de 11.856 bytes y otro vacío. No se comprobó su recuperación.
- Terminación forzada del worker: quedaron archivos de 10.614 bytes y cero bytes. No hay manifiesto ni recuperación implementados en este prototipo, por lo que no cumple el requisito de recuperación.
- La detención controlada sigue pendiente: este modo experimental no tiene interfaz de stop.

El guion `static-lifecycle-test.ps1` reproduce estas intervenciones; exige que el worker continúe activo antes de intervenir y trata como fallo que el cambio de tamaño termine sin error. Ejecutarlo fuera del aislamiento de captura gráfica. La prueba de tamaño expone un defecto pendiente y este experimento permanece aislado.

Tras modificar el fixture para que haga el cambio de tamaño o cierre desde su propio temporizador, se repitieron los tres casos: el cambio de tamaño volvió a terminar con código 0 y se consideró fallo; el cierre devolvió error y dejó un archivo parcial y otro vacío; la terminación forzada dejó igualmente archivos sin manifiesto. El resultado no cambia las limitaciones anteriores.
