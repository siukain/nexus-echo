# Evaluación aislada de GPUI en Windows

## Inicio nativo del piloto

Desde la raíz de la copia, con Rust 1.100.1 y dependencias de compilación de Windows instaladas:

```powershell
node scripts/pilot-desktop.mjs
```

Para el piloto con memoria de clientes usa Node 24 (node:sqlite experimental), Rust 1.100.1 y el árbol de fuentes completo. Compila la interfaz, el servidor y ambos procesos auxiliares. Para aislar datos, definir GPUI_EVAL_PROFILE con una ruta absoluta nueva antes de iniciar. Para volver a la versión anterior, cerrar el piloto y ejecutar npm start desde la raíz con el perfil anterior. Para captura y reproducción se necesitan FFmpeg, FFprobe y FFplay en PATH. El reinicio del servidor con perfil temporal se probó localmente. El inicio visual desde copia limpia, la distribución y la reversión aún requieren verificación; conserve el ejecutable anterior hasta completar esas pruebas.

## Estado actual de desarrollo

El piloto descrito en `SPEC.md` todavía no está terminado. El worker y la interfaz incorporan un flujo experimental de captura, recuperación y exportación. La interfaz ofrece una lista propia de ventanas y exige una elección expresa; tres pruebas visibles desde GPUI seleccionaron, grabaron, detuvieron y exportaron la fuente controlada. Los requisitos y límites de persistencia están en `fixtures/README.md`. Las mediciones históricas siguientes no corresponden a esta nueva funcionalidad.

Fuera del aislamiento, una prueba controlada de 30 segundos confirmó 15 segmentos H.264/AAC durante la captura y exportó un archivo de 30,02 segundos que FFmpeg decodificó. En otra prueba, un cierre forzado tras el primer commit permitió recuperar y exportar ese prefijo. No se ha medido la sincronía con marcadores ni comprobado que el audio sea audible. El selector del sistema se canceló inmediatamente en esta sesión. Una medición release del worker sin la adaptación local alcanzó 190,4 MiB privados durante captura, sin contar procesos auxiliares ni GPU, sobre el presupuesto agregado inicial de 150 MiB. En pruebas separadas, el pico privado de video bajó de 167,7 a 141,9 MiB con la adaptación local de `windows-capture`; falta medir de nuevo el agregado completo. La prueba usa FFmpeg y FFprobe instalados en PATH. La ejecución dentro del aislamiento devolvió acceso denegado para la ventana de prueba.

Prueba controlada release posterior: 600 segundos, 300 segmentos confirmados y exportación de 600,021 segundos, decodificada sin errores por FFmpeg. Las 477 muestras del worker registraron un máximo de 156,5 MiB privados; la media de 40 muestras tras el arranque fue 152,2 MiB y la de las últimas 40, 151,5 MiB. El pico del worker y sus hijos observados fue 158,4 MiB privados y 155,0 MiB residentes, sin GPUI, servidor ni GPU. El muestreo original tardó más de un segundo por iteración y pudo omitir procesos breves; no satisface la medición requerida por el spec. Se corrigió el reloj del script para futuras ejecuciones. Resultados y muestras: `stability-release-600.metrics.csv`, `stability-release-600.stderr.log` e `IDLE-MEASUREMENT.md`. En reposo, una ejecución separada y con ventana oculta midió un pico agregado de 70,45 MiB privados; tampoco constituye la prueba visible de aceptación.

El selector de Windows conserva la ventana propietaria y el apartamento WinRT durante el uso de la selección, pero en esta sesión devuelve un elemento vacío. Como alternativa, GPUI enumera ventanas y envía al worker la identidad elegida: HWND, proceso, hilo, creación del proceso, clase y título. El worker comprueba esos campos antes y después de crear el elemento WGC. Esto reduce el riesgo de reutilización de HWND, pero no puede eliminar una sustitución idéntica entre comprobaciones. La lista muestra título, PID, clase y HWND para distinguir ventanas con nombres iguales. `test-window-choice.ps1` comprueba sin intervención la lista, el rechazo de una identidad alterada y la grabación, detención y exportación de la ventana controlada; pasó en debug y release y el archivo release se decodificó con FFmpeg. Las pruebas de estado y clics de GPUI cubren elección y limpieza. La interacción visible de grabación se verificó; la comprobación física de sincronía y audio audible sigue pendiente.

La salida se limita a 1280×720 con dimensiones pares; se comprobó con una ventana de ensayo grande. El primer encoder procesa aún la resolución nativa. Si la ventana no entrega fotogramas durante un segundo, la prueba se detiene con error para preservar lo confirmado; aún no admite grabación continua de una ventana estática. Un prototipo separado de duplicación de fotogramas redujo los huecos entre segmentos, pero excedió el presupuesto y no se ha integrado; véase `src/capture/CPU_PROBE.md`. Se comprobó visualmente en 900×620 que la lista se desplaza, que Cancelar limpia la elección y que cerrar la última ventana termina GPUI. Véase `VISUAL-MEASUREMENT.md` para las tres capturas visibles y las limitaciones de muestreo de CPU y GPU.

La primera versión de esta evaluación usaba GPUI 0.3.0 y datos ficticios, sin servidor ni captura. Las secciones históricas siguientes describen esa versión inicial y la primera prueba conectada; no representan por completo el código actual.

## Medición inicial

Compilación `cargo build --release --jobs 2` con Rust 1.100.1, caché Cargo y target aislados en esta carpeta. Ejecutable: 12.322.304 bytes (11,75 MiB). Una ejecución, sin interacción, iniciada con `Start-Process -WindowStyle Hidden`; se observó el proceso con `System.Diagnostics.Process`:

| Tiempo | Working set | Memoria privada | CPU acumulada |
| --- | ---: | ---: | ---: |
| 5 s | 54,2 MiB | 66,1 MiB | 0,34 s |
| 15 s | 54,2 MiB | 66,1 MiB | 0,38 s |
| 30 s | 54,2 MiB | 66,1 MiB | 0,45 s |

Estas cifras son solo del proceso de este prototipo, no incluyen memoria de GPU ni atribución de memoria compartida a otros procesos, no establecen una cifra para la aplicación completa y no son comparables directamente con experimentos medidos usando otra métrica o funcionalidad. Falta verificar la interfaz visible y medir una captura real, además de la integración con el servidor.

## Prueba conectada al servidor

`run-test.ps1` copia el ejecutable Rust existente a un directorio sin el ejecutable del worker de avisos, usa un directorio de datos nuevo y un puerto local efímero, y retira la configuración de proveedores del entorno de los procesos de prueba. El cliente GPUI usa HTTP exclusivamente a `127.0.0.1`. La prueba guarda contexto y modo, importa una transcripción ficticia y verifica que se recupera después de reiniciar el servidor. No activa proveedores, micrófono ni captura de pantalla.

Primera ejecución conectada, 15 s después de abrir la interfaz con `Start-Process -WindowStyle Hidden`: GPUI 54,7 MiB de working set / 66,1 MiB privados; servidor 11,2 MiB de working set / 2,9 MiB privados. Se trata de una muestra puntual de ambos procesos en reposo, no del pico durante grabación, y no incluye memoria de GPU. El texto y controles de la ventana no se han verificado visualmente. El botón invoca el mismo flujo que `--self-test`; esa invocación desde la interfaz no se ha probado todavía.

La importación ficticia no equivale a grabación, recuperación ni exportación de un archivo audiovisual. El cliente HTTP y la interfaz son solo para la prueba: faltan captura, reproducción/exportación, streaming de eventos, integración de proveedores y manejo robusto de conexión antes de considerarlos parte del producto.


