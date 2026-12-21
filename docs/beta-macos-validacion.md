# Nexus Echo · Beta local de macOS

Validación del 16 de diciembre de 2026 en Apple Silicon. [Guía de uso](mac-pilot.md) y [alcance aprobado](plan-copiloto-macos.md).

## Resultado

La aplicación optimizada se encuentra en `artifacts/release/Nexus Echo.app`. El archivo `artifacts/Nexus-Echo-0.1.0-macOS-arm64.zip` conserva la versión del proyecto. En `artifacts/pre-beta` se conservan el ZIP y el comprobante SHA-256 de la compilación anterior. Ambos comprobantes se verificaron. La firma del paquete nuevo es local, sin notarización.

| Prueba | Resultado |
|---|---|
| Aplicación Rust y GPUI | 64 en el conjunto normal y 3 adicionales de reinicio, Whisper y reproducción con audio simulado |
| Proceso de captura | 22 en el conjunto normal y una exportación sintética adicional de 600,021 s |
| Node | 21 pruebas de memoria, eventos y CRM con datos locales o simulados |
| Swift | PCM a 48 kHz, sincronía sintética, silencio, saturación y escala 4K |
| Servidor Rust | 25 aprobadas. Se omitieron dos pruebas que requieren componentes de Windows |
| Proveedor simulado | Pauta, importación, aprobación, cita original, informe y rechazo de un extracto obsoleto |
| Transcripción local | Whisper small en CPU reconoció el presupuesto y la intención de hacer un piloto en voz sintética. Se verificaron canal, duración, aislamiento y reintento sin duplicados |
| Entrega | Compilación optimizada, firma local, ZIP, SHA-256 y revisión de espacios en el diff |

Dos pruebas iniciales de reconexión del servidor fallaron porque el emisor compartido solo generaba identificadores en Windows. Tras incorporar el generador de Unix pasaron la cancelación durante la reconexión y la verificación de que un bloque incierto no se reenvía. En la versión macOS ese emisor forma parte de las pruebas del servidor. La compilación conserva advertencias de código sin usar y de concurrencia de Swift.

## Evaluación de la guía local

Los casos se diseñaron para comprobar las reglas declaradas. No constituyen una estimación independiente del rendimiento en conversaciones reales.

| Categoría | Aciertos | Omisiones | Falsas alertas |
|---|---:|---:|---:|
| Precio | 5 | 0 | 0 |
| Plazo | 4 | 0 | 0 |
| Aprobación | 4 | 0 | 0 |
| Competencia | 4 | 0 | 0 |
| Compra | 4 | 0 | 0 |
| Pregunta abierta | 4 | 0 | 0 |
| Cierre | 4 | 0 | 0 |
| Piloto | 3 | 0 | 0 |
| Cotización | 3 | 0 | 0 |
| Consentimiento | 3 | 0 | 0 |
| Sin señal | 12 | 0 | 0 |

En una ejecución de desarrollo con 5.000 intervenciones aceleradas, el percentil 95 de la evaluación de reglas fue de 15 µs y el máximo de 2.816 µs. El flujo alternó temas que caducaban en el turno siguiente, por lo que el máximo observado fue de cero sugerencias en espera. Otra prueba verifica el límite de tres en espera además de la visible. Estos tiempos excluyen la transcripción, la interfaz y las consultas a proveedores.

## Límites

El modo demo reproduce un guion y una minuta predefinida. El recorrido con el proveedor simulado se verificó por separado. La guía usa expresiones explícitas y puede omitir paráfrasis. Los borradores editados se guardan en el perfil sin cifrado adicional. Python y el modelo se deben instalar aparte en otros equipos.

No se usaron dispositivos de captura ni cuentas reales. Quedan sin validar las videollamadas reales, el comportamiento visual sobre aplicaciones de terceros, las credenciales de producción y la escritura en CRM reales. Las pruebas de interfaz se realizaron con GPUI simulado.
