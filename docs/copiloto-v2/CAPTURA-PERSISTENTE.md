# Captura persistente en Windows

La ruta experimental CPU con `MC_EXPERIMENTAL_ENCODER=pipe` conserva un FFmpeg por tramo continuo. Recibe video y audio entrelazados, produce MP4 de un segundo y usa el reloj de video para concatenar sin acumular el relleno de AAC. Las otras rutas permanecen seleccionables.

## Resultados sintéticos de M03 y M08

Tres perfiles de lanzamiento nuevos, ventana sintética de 640 × 360, 15 fps y audio de prueba. Cada serie incluye arranque visible, 30 s de reposo, 64 s de imagen estática y movimiento, 600 s de captura, pausa, 6 s de reanudación, recuperación, exportación y decodificación. Se comprobaron 2.010 segmentos y sus anclas.

| Serie | Reposo MiB | Pico MiB | Desfase máximo | Cola hasta diario | Cola hasta manifiesto |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1 | 78,69 | 122,49 | 107 ms | 1.239 ms | 1.245 ms |
| 2 | 77,92 | 122,11 | 74 ms | 1.178 ms | 1.202 ms |
| 3 | 78,63 | 123,32 | 40 ms | 1.163 ms | 1.191 ms |

[Datos de las series](captura-persistente.json). Los procesos se incorporan al Job de Windows al crearlos. El pico acumulado del grupo complementa dos muestreos del árbol y una reserva para consolas externas. El pico acumulado incluye el arranque y no se atribuye en bloque al reposo. La GPU se registra por separado. Las tres series cumplen la cadencia de un segundo. La ventana y el tono de prueba reemplazan las entradas reales. El presupuesto excluye inferencia.

## Cierre abrupto

Antes del diario se observaron demoras de confirmación de hasta 4,412 s bajo carga, además de intentos con colas llenas, marcadores insuficientes o cobertura incompleta. La versión final registra el segmento cerrado y validado en un diario de una entrada antes de reemplazar el manifiesto. El tiempo hasta que el diario es recuperable incluye su propia escritura. El verificador conserva también la latencia hasta el manifiesto.

En los [siete cierres](cierres-persistente.json) la peor pérdida fue de 1.513 ms. En el último se introdujeron 2.500 ms de espera después del diario. Al matar el proceso a los 6.513 ms se recuperaron y exportaron cinco segundos, cuatro desde el manifiesto y uno desde el diario. No quedaron procesos hijos activos. La recuperación comprueba secuencia, continuidad, ubicación, tamaño, SHA-256, duración y códecs. La lectura respeta las grabaciones antiguas. La reanudación incorpora la entrada validada si el estado permite reanudar.

Un segmento rescatado antes de crear su ancla puede carecer de navegación por cita. La exportación que incluye una entrada aún ausente del manifiesto omite la prueba que depende únicamente de ese manifiesto. Los ensayos cubren cierre del proceso. Un corte eléctrico, un disco detenido durante más de tres segundos, otras resoluciones y el uso de dispositivos reales siguen sin verificarse.

## Reproducción

Con los binarios release compilados, FFmpeg y FFprobe disponibles, ejecutar por separado en PowerShell 7. Usar la ruta temporal impresa por el medidor como argumento del verificador.

```powershell
./scripts/test-capture-crash.ps1
./scripts/measure-release.ps1 -Seconds 600 -Idle 30 -Runs 3 -PipeVideo -Markers -Resume -FullSeries
node scripts/check-capture-series.mjs <directorio>
node scripts/test-meeting-full.mjs
```

## Reunión con OpenAI simulado

La [prueba integral](reunion-persistente.json) confirmó 600 segmentos y 21 turnos. Durante el corte de 30,011 s se conservaron 29 segmentos completos. Hubo 19,3 ms de desfase y se verificó el aislamiento entre clientes. La revisión de Git identifica el código medido en 9f3695a. Los tres informes identifican el mismo ejecutable por SHA-256.
