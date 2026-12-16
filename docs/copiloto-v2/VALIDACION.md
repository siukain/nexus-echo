# Validación de Windows · 15 de diciembre de 2026

[Once sesiones](SESIONES.md) · [Muestras agregadas](recursos.json) · [Pulsos medidos](marcadores.json) · [Arranque](ARRANQUE.md)

## Resultado local

El piloto se compiló en release. Pasaron 44 pruebas del worker, 48 de la interfaz, 49 de biblioteca, 24 del servidor y 5 de memoria local. Los conteos son por ejecutable y excluyen las pruebas opcionales. Por separado pasaron reinicio aislado, reproducción con SDL simulado, proveedor simulado, flujo GPUI → worker → servidor → revisión → SQLite → reinicio y exportación sintética de 600,032 s con decodificación. Node 24.13.0 advierte que SQLite es experimental. El paquete tiene diez archivos y un manifiesto SHA-256. La CI remota no se ejecutó.

El reloj de WPF informó 24 min 18,176 s al buscar 24 min 18 s. Al concatenar AAC por copia, el audio acumulaba 297 ms de retraso en 28 s. Se corrigió la exportación alineando el audio con las marcas de tiempo y codificándolo una sola vez al unir los archivos, conservando el video. En la compilación final, los 29 pulsos quedaron con el video 43 ms después del audio, dentro del límite de 150 ms. Se verificaron los hashes del manifiesto y del MP4. La precisión está limitada por 15 fps y ventanas de audio de 10 ms.

## Medición de recursos

Windows 11, i7-12700F, 20 procesadores lógicos, RTX 2070 SUPER, FFmpeg 8.1.1. Memoria privada máxima agregada en MiB. CPU media de captura expresada como porcentaje de un procesador lógico. GPU indica memoria dedicada máxima en MiB.

| Ejecución | Reposo | Captura | CPU | GPU | Exportación |
|---|---:|---:|---:|---:|---:|
| Estándar 600 s | 76,61 | 456,90 | 20,95 % | 75,42 | 106,02 |
| Estándar 60 s + 6 s | 76,77 | 445,14 | 22,52 % | 66,41 | 101,66 |
| Eficiente 1 con pausa | 76,24 | 165,36 | 13,33 % | 32,61 | 100,77 |
| Eficiente 2 con pausa | 76,19 | 164,45 | 12,81 % | 32,61 | 101,23 |
| Eficiente 3 con pausa | 76,82 | 165,96 | 12,18 % | 32,61 | 101,32 |
| Final eficiente con pulsos 60 s | 76,03 | 164,59 | 7,77 % | 32,61 | 102,50 |

Las primeras cinco filas corresponden a compilaciones previas al ajuste final de audio. Las filas 2 a 5 usan 30 s estáticos, 30 s en movimiento, 3 s de pausa y 6 s de reanudación. El promedio de picos eficientes bajó 62,9 % frente a una referencia comparable. El modo sigue siendo opcional. En la última captura hubo 633 muestras, 162,70 MiB privados medios y 210,83 MiB residentes de pico. En el pico privado la interfaz aportó 67,71 MiB, el worker 56,63 y FFmpeg 30,30.

Se lanzó la interfaz visible en perfiles nuevos y el worker por línea de comandos sobre una ventana sintética de 640 × 360 y audio generado. Se incluyeron servidor, avisos, consola y descendientes observados. Sin inferencia, llamadas personales ni uso de micrófono. Hubo compilaciones simultáneas y el muestreo puede omitir procesos breves. La serie larga tuvo un intervalo máximo de 2,588 s. La cobertura es insuficiente para certificar las tres series completas de diez minutos del spec. Reposo y exportación estuvieron bajo 85 y 150 MiB respectivamente. Captura excedió 150 MiB. Quedan abiertos el presupuesto de memoria y la certificación completa de rendimiento.

## Pruebas que necesitan al usuario

- Autorizar micrófono y aplicación, escuchar ambos canales y comprobar aislamiento, cambios de dispositivo y permisos.
- Probar una reunión consentida con el proveedor real, su costo, cortes de conexión, foco, atajos y utilidad de los consejos.
- Revisar las citas, compromisos y separación de clientes con datos autorizados. Los diálogos sintéticos no acreditan relevancia humana.

## Reproducción local desde la raíz de la copia

~~~powershell
./scripts/measure-release.ps1 -Seconds 60 -Idle 30 -Runs 1 -PipeVideo -Markers
# Sustituir RUTA por la carpeta impresa por la medición
node scripts/check-markers.mjs RUTA/run1
node scripts/summarize-release.mjs RUTA
~~~

Con Node 24, Cargo en PATH, herramientas de compilación Windows y FFmpeg, FFprobe y FFplay disponibles, ejecutar en PowerShell.

~~~powershell
node scripts/pilot-desktop.mjs --build-only
cargo build --locked --manifest-path tmp/nexus-echo/Cargo.toml --bin capture-worker
cargo test --locked --manifest-path tmp/nexus-echo/Cargo.toml
cargo test --locked --manifest-path rust/app/Cargo.toml --bin pilot
node --test tmp/nexus-echo/client_memory.test.mjs
node scripts/test-pilot-synthetic.mjs
cargo test --locked --manifest-path tmp/nexus-echo/Cargo.toml --bin capture-worker -- --ignored ten_minute_static_motion_export --nocapture
$env:GPUI_EVAL_PROFILE = 'isolated-test'
$env:SDL_AUDIODRIVER = 'dummy'
cargo test --locked --manifest-path tmp/nexus-echo/Cargo.toml --bin nexus-echo -- --ignored isolated_server_restart popup_follows_owned_player
node scripts/check-package.mjs
~~~

Usar una consola separada para las pruebas con variables temporales. Para el arranque normal ejecutar **node scripts/pilot-desktop.mjs** desde la raíz de la copia. La prueba integral pendiente está en [SPEC.md](SPEC.md), sección Plan de entrega. No hay validación en macOS.
