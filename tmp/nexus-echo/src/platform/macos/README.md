# Adaptador macOS experimental

El helper Swift está aislado del ejecutable GPUI y del worker Rust. El objetivo provisional es macOS 14.2 o posterior por el selector y la comprobación de su estilo. Desde la raíz, usa `npm run dev:desktop` para compilar y abrir el paquete de desarrollo. Falta probar permisos, selección y captura en hardware.

## Interfaces

- `WindowSelector.present` usa el selector compartido del sistema para elegir una ventana y entrega un `SCContentFilter`, cancelación (`nil`) o error. Mantener vivo el selector hasta la respuesta. Presentar y completar en la cola principal. El proceso de medios debe poseer el selector compartido de forma exclusiva durante la operación. Comprobar selección, cancelación, permisos y efectos de desactivar el selector después de elegir. [Selector de ScreenCaptureKit](https://developer.apple.com/documentation/screencapturekit/sccontentsharingpicker)
- `WindowVideoSource.start(filter:)` calcula los píxeles iniciales a partir del rectángulo en puntos y su escala. Configura salida de hasta 1280×720, 15 fps, BGRA y profundidad de cola 3. El tamaño de salida queda fijo en cada grabación. Una ventana 3840×2160 produce un tamaño configurado de 1280×720. Falta verificar las dimensiones entregadas, el ajuste de proporción y el comportamiento al redimensionar. [Filtro](https://developer.apple.com/documentation/screencapturekit/sccontentfilter) · [Configuración de captura](https://developer.apple.com/documentation/screencapturekit/scstreamconfiguration)
- `snapshot()` conserva el último cuadro completo como `Frame(pixelBuffer, hostTime)`. El consumidor mantiene una referencia durante la codificación, trata la superficie como de solo lectura y acota sus propias referencias y colas. Ante un error terminal se vacía el cuadro y se expone el error en `failure()`. El propietario conserva la fuente y serializa el ciclo completo de `start` y `stop`, incluidos sus intervalos asincrónicos. [Recepción de cuadros en el ejemplo de Apple](https://developer.apple.com/documentation/screencapturekit/capturing-screen-content-in-macos)
- `MicrophoneSource` usa el dispositivo predeterminado y solicita PCM intercalado mono de 48 kHz y 16 bits. Entrega `CMSampleBuffer` y el PTS convertido al reloj host. Si el formato recibido difiere del requerido por el encoder, el helper falla antes de confirmar ese tramo. El propietario serializa `start` y `stop` fuera de main y de la cola del callback. El bundle requiere `NSMicrophoneUsageDescription`. Faltan selección explícita de dispositivo y notificación específica de desconexiones. [Configuración de audio](https://developer.apple.com/documentation/avfoundation/avcaptureaudiodataoutput/audiosettings) · [Permisos AVFoundation](https://developer.apple.com/documentation/avfoundation/requesting-authorization-to-capture-and-save-media)

Ambas fuentes convierten el PTS al reloj host de Core Media. Si falta el reloj o el tiempo es inválido, la muestra se descarta. `CaptureRun` fija el origen común, muestrea el último cuadro de video a 15 fps y divide y retima el PCM en los límites de cada segmento. Detecta pérdida de micrófono por discontinuidad o falta de muestras frescas. Verificar en Mac el comportamiento de una ventana estática, una suspendida y una cerrada. [Reloj de pantalla](https://developer.apple.com/documentation/screencapturekit/scstream/synchronizationclock) · [Reloj de micrófono](https://developer.apple.com/documentation/avfoundation/avcapturesession/synchronizationclock) · [División de muestras PCM](https://developer.apple.com/documentation/coremedia/cmsamplebuffercopysamplebufferforrange(allocator:samplebuffer:samplerange:samplebufferout:))

## Ejecutable y segmentos

En un Mac Apple Silicon, desde este directorio y para una primera compilación aislada:

```sh
xcrun swiftc -swift-version 5 -target arm64-apple-macosx14.2 -O \
  CaptureHelper.swift CaptureRun.swift SegmentAudio.swift SystemAudio.swift SegmentEncoder.swift \
  CaptureSize.swift MicrophoneSource.swift WindowSelector.swift WindowVideoSource.swift \
  -o meeting-capture-macos
```

La prueba de permisos requiere el bundle de ensayo con identidad y descripción de micrófono. `CaptureSizeTests.swift` corresponde al target XCTest. El helper se ha compilado y enlazado en Apple Silicon.

`SegmentEncoder` usa AVAssetWriter con H.264 Main 3.1 a 15 fps, 2,5 Mbps nominales y AAC mono de 48 kHz a 64 kbps. Mantiene la geometría durante la grabación. Cada escritor finaliza de manera independiente 30 cuadros (2 s) o un tramo final más corto. Los intervalos reportados parten de cero, son contiguos y redondean el final al milisegundo. Verificar formato efectivo, aceleración, AAC priming y coincidencia de parámetros para remux en Mac. [Finalización de AVAssetWriter](https://developer.apple.com/documentation/avfoundation/avassetwriter/finishwriting(completionhandler:)) · [Parámetros de video](https://developer.apple.com/documentation/avfoundation/video-settings)

El adaptador retiene un cuadro reciente y el consumidor puede retener el cuadro en uso. La cola del sistema se configura a tres. Hay como máximo 48 bloques de audio por cada cola de aplicación, con tope de 12 KiB por bloque. Un escritor activo puede coexistir con la finalización o el ACK de un solo temporal. El prototipo detiene con error si el escritor rechaza una muestra, si las colas se saturan, si el siguiente tick de video se atrasa 200 ms, si el audio recibido queda 200 ms por detrás del reloj host o si falta ACK al preparar el siguiente segmento. El plazo de finalización más ACK es de dos segundos desde que se cierra el escritor. Son límites iniciales de código, sin medición de la memoria de AVFoundation o WindowServer.

## Contrato privado con el worker Rust

El worker lanza `meeting-capture-macos <directorio-absoluto-existente>` como hijo de un solo intento de captura. Usar NDJSON **v1** en stdin y stdout.

| Dirección | Mensajes |
|---|---|
| Rust → Swift | `{"version":1,"command":"select"}`, luego `start` tras `selected`. Solo `systemAudio: true` activa el audio de aplicación. `stop` detiene o abandona selección. `shutdown` solicita salida. `segment_ack` incluye el campo `file` exacto |
| Swift → Rust | `ready`, `selected`, `selection_cancelled`, `recording`, `segment_ready`, `stopped`, `error`. Todos incluyen `version:1` y `event`. `error` incluye `message` y termina el helper |

`segment_ready` entrega `file` (basename `helper-<uuid>-<índice>.mp4.tmp`, índice desde cero), `start_ms` y `end_ms`. También entrega `origin_epoch_ms` para vincular el video a las intervenciones por hora. Se emite después de que AVAssetWriter confirma la finalización. Rust valida directorio reservado, basename, archivo regular sin symlink, índice y continuidad desde cero. Rust ejecuta `recording::commit` y solo tras publicar el manifiesto emite `fragment_committed` para GPUI y responde con `segment_ack`. Ante fallo de commit, cierra la entrada o termina el helper y preserva el prefijo confirmado. `stopped` espera el último ACK. EOF termina el helper y deja temporales para que Rust pueda identificarlos. Tras `selection_cancelled` el worker puede cerrar el helper o enviar `shutdown`.

El puente Rust fue acordado con su propietario y queda por conectar. Ver [MACOS-STATUS.md](../../../MACOS-STATUS.md) para compilación y pruebas de aceptación.
