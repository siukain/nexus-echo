# Pruebas visibles y medición exploratoria

Tres capturas de la fuente controlada desde GPUI release, en la misma sesión de Windows. Se seleccionó la ventana desde la lista, se pulsó Grabar, Detener y Exportar. Los MP4 duraron 55,69, 46,15 y 47,75 segundos y FFmpeg los decodificó sin errores. La UI informó que los prefijos estaban completos. La fuente de ensayo y el entorno tenían acceso al micrófono; no se verificó una señal audible ni se midió desfase físico con marcadores.

El árbol de procesos de GPUI se muestreó por CIM/Get-Process a intervalos promedio de un segundo. Picos simultáneos durante muestras en que estaba presente el worker de captura:

| Ejecución | Muestras del worker | Privada agregada máxima | Residente agregada máxima | CPU media del worker, un núcleo |
|---|---:|---:|---:|---:|
| 1 | 56 | 245,1 MiB | 226,6 MiB | 14,3 % |
| 2 | 47 | 242,5 MiB | 224,3 MiB | 13,7 % |
| 3 | 48 | 252,3 MiB | 225,7 MiB | 14,6 % |

Máximos privados individuales en las tres ejecuciones: GPUI 86,6 / 89,2 / 89,4 MiB; worker 156,5 / 149,0 / 158,7 MiB; servidor 3,0 MiB; conhost 1,5 MiB. Los máximos por proceso pueden no ser simultáneos; no deben sumarse para obtener el pico agregado. El working set incluye páginas compartidas. Los procesos breves de FFmpeg/FFprobe no aparecieron en estas muestras, de modo que los picos reales pueden ser mayores. Las capturas usaron la misma instancia de GPUI, no tres arranques completos con perfiles nuevos.

Los contadores GPU Engine se consultaron por separado a intervalos superiores a un segundo. El máximo individual de motor observado fue 0,97 % para el worker de la primera captura y 1,00 % para el de la tercera; no se obtuvo muestra del worker de la segunda. Estos valores no son uso total de GPU, ni memoria de GPU, y pueden omitir picos. No están sumados a memoria privada.

Archivos de datos: `visual-run-30b.metrics.csv`, `visual-runs-2-3.metrics.csv`, `visual-run-30b-gpu.csv`, `visual-run-2-gpu.csv`, `visual-run-3-gpu.csv`. La medición no incluye perfiles completos de inicio, recuperación y exportación en las tres repeticiones. La ejecución previa de diez minutos muestreó solo worker e hijos y figura en README.md.

El límite de 150 MiB privados agregados se superó ampliamente. El perfil aislado anterior atribuyó la mayor parte al camino de video; el parche local de `windows-capture` redujo una prueba de video de 167,7 a 141,9 MiB privados, sin resolver el presupuesto. La codificación inicial aún procesa la resolución nativa de la ventana, aunque la salida se limita a 1280×720.
