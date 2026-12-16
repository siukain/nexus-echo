# Evidencia y pendientes del spec para macOS

La validación de macOS sigue abierta. Esta revisión cubre los criterios del spec que afectan al adaptador nativo, con trazabilidad a sus dependencias compartidas. [Spec](SPEC.md)

| Requisito | Comprobado en código o documentación | Pendiente de validar |
|---|---|---|
| Selección de una ventana con consentimiento | Prototipo Swift con selector del sistema y modo de ventana única. Apple recomienda el selector | Typecheck y ejecución. Probar cancelación, permisos, selección inequívoca, TCC y ciclo de vida del filtro en el bundle real |
| Captura hasta 720p a 15 fps desde ventana 4K | Cálculo en píxeles desde el filtro, salida par limitada al perfil, profundidad de cola configurada a 3, un cuadro completo retenido en el adaptador | XCTest, dimensiones reales, proporción, ventana móvil y estática, resize y cierre. Medir referencias adicionales en encoder y WindowServer |
| Audio mono y sincronía ≤150 ms | El helper solicita PCM mono, convierte PTS al reloj host, fija origen común y divide y retima el PCM para AVAssetWriter | Formato efectivo, discontinuidades, cadencia y marcadores al inicio, al final y antes y después de cortes |
| Commit, recuperación y exportación MP4 | El helper implementa encoder H.264/AAC y mensaje privado de temporal finalizado con ACK. El núcleo Rust ya implementa manifiesto, verificación con FFprobe, publicación y exportación cancelable | Conectar el puente, verificar MP4 producidos por AVFoundation y probar procesos caídos, APFS, pérdida ≤3 s, reproducción y destino preservado al cancelar |
| Procesos bajo demanda | El supervisor contempla nombre de worker sin extensión y limita Job Objects a Windows. El binario de captura aún importa el backend de Windows directamente | Build por destino, integración con GPUI y cierre coordinado de procesos propios macOS al salir o caer el padre |
| Pico y estabilidad | Existe una matriz de medición para las fases y perfiles del spec | 3 corridas cortas y una de 10 min en Mac físico. Acordar métrica, capturar picos y atribución, registrar GPU/unificada y decidir cumplimiento |

El entorno de revisión fue Windows. No se compiló con Apple SDK, no se ejecutó Swift/XCTest y ninguna de las filas tiene evidencia de aceptación macOS. La primera ejecución requiere un Mac y la coordinación de la integración del worker. El procedimiento, los límites y la recomendación de arquitectura están en [MACOS-STATUS.md](MACOS-STATUS.md).
