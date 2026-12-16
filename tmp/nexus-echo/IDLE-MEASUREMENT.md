# Medición preliminar de reposo

Una ejecución en Windows, compilación `cargo build --release --offline --bin nexus-echo`, perfil aislado `pilot-profile`, servidor `server-bin/pilot.exe`. GPUI se lanzó con ventana oculta. Se tomaron 30 muestras a intervalos de un segundo con `Get-Process`, usando `PrivateMemorySize64` y `WorkingSet64`; GPU no se midió. Se identificó el servidor como el único proceso `pilot` nuevo frente al inventario anterior al arranque (CIM no estaba disponible). No había worker de captura iniciado por esta instancia.

| Medida | GPUI | Servidor | Agregado |
|---|---:|---:|---:|
| Privada, segundo 30 | 66,47 MiB | 2,87 MiB | 69,34 MiB |
| Residente, segundo 30 | 55,37 MiB | 11,04 MiB | 66,41 MiB |
| Pico agregado muestreado, privada | — | — | 70,45 MiB |
| Pico agregado muestreado, residente | — | — | 67,35 MiB |

Se cerró GPUI al terminar; el servidor aún figuraba inmediatamente después y ya no aparecía en la comprobación posterior. Esta muestra no acredita los criterios del piloto: falta ventana visible, tres ejecuciones, GPU, captura, recuperación, exportación y prueba de 10 minutos. No compara con Tauri.
