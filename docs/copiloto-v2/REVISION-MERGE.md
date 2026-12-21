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
