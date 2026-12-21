# Copiloto v2 · Revisión posterior al merge 1f3ec2c

Windows x64, Rust 1.100.1, Node 24.13.0 y FFmpeg 8.1.1. Pruebas sintéticas sin micrófono, proveedor real ni escritura en sistemas externos. Los resultados históricos de [VALIDACION.md](VALIDACION.md) corresponden a otra compilación.

| Spec | Evidencia local | Pendiente de aceptación |
|---|---|---|
| M01 | Pruebas GPUI de apertura, navegación y cierre del panel | Escalas, desconexión de monitor y foco en videollamada |
| M02 | Consentimiento inicial desactivado en el flujo de OpenAI. Diagnóstico de dependencias correcto | Permisos, niveles, aislamiento y desconexión de dispositivos reales |
| M03 | Compilación optimizada y prueba de exportación de diez minutos de contenido generado | Tres series completas con cobertura de procesos breves y comparación de codificadores |
| M04 y M05 | Pruebas deterministas de sugerencias y pauta dentro de la suite de escritorio | Evaluación humana de pertinencia y latencia real |
| M06 | Siete pruebas Node de memoria y recorrido GPUI → servidor → SQLite → reinicio | Validar con perfiles representativos |
| M07 | Minuta Markdown con identificadores de segmento y estado por validar. La revisión detallada conserva citas. El borrador no incluye citas privadas | Verificar navegación física y distinción entre validación del usuario y confirmación del cliente |
| M08 | Pruebas de interrupción, reconexión, preservación de destino y reinicio aislado | Pérdida de dispositivos y desfase con señales reales |
| M09 | Prueba de 10.000 actualizaciones, último nivel y cierre único | Cobertura de controladores y ciclo completo de procesos en hardware |
| M10 | 88 pruebas de interfaz, 44 de captura, 82 de servidor y biblioteca, 23 de Node. Pruebas opcionales adicionales de reproducción simulada, exportación e integración. Paquete con 11 recursos y manifiesto | CI remota, instalación limpia y retorno al ejecutable previo |

El calendario web requiere actualización manual. La publicación directa de minutas en CRM permanece bloqueada. El lanzamiento de escritorio se realiza con `npm run dev:desktop`.

La validación de macOS en hardware y la firma de distribución siguen fuera de esta ejecución. El informe de la beta de Mac no sustituye las pruebas del código integrado.

## Medición del perfil eficiente

Una ejecución visible con perfil nuevo, sin inferencia y con ventana y audio sintéticos. Comando usado desde PowerShell 7

```powershell
./scripts/measure-release.ps1 -Seconds 60 -Idle 30 -Runs 1 -PipeVideo -Markers -Resume
```

| Fase | Pico privado agregado en MiB | Meta en MiB |
|---|---:|---:|
| Reposo | 79,76 | 85 |
| Captura | 169,51 | 150 |
| Reanudación | 168,93 | 150 |
| Recuperación | 101,66 | — |
| Exportación | 107,37 | 150 |

En el pico de captura la interfaz consumió 71,38 MiB, el proceso de captura 57,62 y FFmpeg 30,36. Solo esos tres procesos sumaron 159,36 MiB. La captura excede el presupuesto incluso sin contar los procesos auxiliares. El muestreo puede omitir procesos breves. [Resultados por fase y proceso](medicion-merge.json).

Se recuperaron 33 segmentos y se decodificó el MP4 completo de 66,026 s. Se observaron 34 pulsos en cada pista. Al comparar las transiciones a blanco (luminancia media superior a 125 a 15 fps) con el inicio de audio más próximo (PCM mono de 8 kHz, pico absoluto superior a 250 en ventanas de 10 ms), el desfase fue de +63 ms al inicio y +30 ms al final. Máximo absoluto de 73 ms. La prueba no acredita diez minutos de captura continua ni el comportamiento de un micrófono físico.

## Actualización del perfil eficiente de Windows · 21 de diciembre de 2026

Estas tres series sustituyen la medición corta para evaluar el modo **Nexus-Echo-eficiente.cmd** en este equipo. La ruta estándar conserva el controlador gráfico de hardware. En el modo eficiente, Windows Graphics Capture usa [D3D11 WARP](https://learn.microsoft.com/en-us/windows/win32/direct3darticles/directx-warp) para entregar imágenes a CPU. Se inicia el siguiente FFmpeg unos 533 ms antes de cerrar el segmento. Un hilo escribe a su entrada sin bloquear el acceso a la imagen actual. La cola admite seis imágenes pendientes por codificador y comparte los píxeles mientras no cambien. Al saturarse falla de forma explícita. La cola de audio admite 200 paquetes, unos 375 KiB si cada paquete contiene 10 ms mono a 48 kHz en f32.

Los intentos previos detectaron bloqueos de escritura de video y cierre del canal sintético de audio. Se descartaron las series incompletas y se repitió el conjunto con el mismo ejecutable para las tres mediciones finales.

| Serie | Reposo MiB | Estática y movimiento MiB | Captura 600 s MiB | Reanudación MiB | Exportación MiB | Desfase máximo ms |
|---|---:|---:|---:|---:|---:|---:|
| 1 | 79,39 | 143,75 | 147,75 | 139,95 | 111,11 | 87 |
| 2 | 79,55 | 146,96 | 146,79 | 139,95 | 111,47 | 70 |
| 3 | 79,75 | 146,26 | 147,35 | 139,85 | 111,23 | 74 |

Cada ejecución abrió GPUI con un perfil nuevo. El proceso de captura recibió por línea de comandos una ventana sintética de 640 × 360 y audio generado. La fase independiente de 64 s incluyó imagen fija y movimiento. Luego se grabaron diez minutos continuos con marcadores, una pausa y seis segundos adicionales. Se comprobaron 32 segmentos en la primera fase y 303 consecutivos en la segunda, recuperación y decodificación de los tres MP4 de 606,026 s. El análisis omite pulsos incompletos a menos de medio segundo de los extremos o de la pausa. Sin micrófono, IA ni datos reales.

Los máximos observados de memoria privada agregada cumplen las metas. El margen mínimo fue de 2,25 MiB. La certificación de picos instantáneos sigue inconclusa. No se trazaron todos los procesos breves y hubo intervalos entre muestras de hasta 1,618 y 1,680 s en las series 2 y 3. La CPU es la suma de incrementos observados por proceso como porcentaje de un núcleo. La GPU y memoria residente se informan aparte. No extrapolar a otras resoluciones, equipos o perfiles.

[Resultados por fase y hash del proceso de captura](captura-warp.json). Para repetir desde PowerShell 7 con Cargo en PATH y Node 24, usar el directorio que imprime la medición como argumento del último comando.

~~~powershell
npm run build:windows
./scripts/measure-release.ps1 -Seconds 600 -Idle 30 -Runs 3 -PipeVideo -Markers -Resume -FullSeries
node scripts/check-capture-series.mjs RUTA_DE_RESULTADOS
~~~
