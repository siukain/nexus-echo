# Validación del paquete

El paquete es una extracción independiente del prototipo. Conserva captura, selección de micrófono, pautas, memoria, consejos, grabación, proveedores y revisión posterior. Los ejemplos contienen datos ficticios.

## Comprobado localmente

La instalación y las pruebas se realizan sin copiar `node_modules` del proyecto original ni sus configuraciones privadas. Se verifican compilación TypeScript y la suite de comportamiento con HTTP/audio simulados. No se realizan llamadas pagadas como parte del empaquetado.

Verificación local del 11 de diciembre de 2026, Windows / Node 24.13.0:

- `npm ci`: instalación limpia del lockfile, 45 dependencias; no se copiaron dependencias de OpenClaw.
- `npm run check`: TypeScript correcto y **66 pruebas aprobadas**; revisión de fuentes distribuibles sin secretos/rutas personales detectados.
- `npm run build`: compilación correcta.
- Servidor compilado: arrancó con datos aislados y entregó la página, estado y controles esperados, sin inferencias.
- `python -m py_compile`: sintaxis correcta de ambos servicios opcionales.
- ZIP de fuentes generado por lista explícita, sin `.env`, datos, grabaciones, modelos ni `node_modules`.

## Pendiente de verificar por plataforma

La matriz de GitHub Actions para Windows/Linux y Node 22/24 queda preparada; no se afirma que haya ejecutado remotamente. La captura y permisos de dispositivos reales deben verificarse desde Chrome/Edge en cada equipo. Los servicios Python opcionales requieren instalación y descarga de sus modelos; la disponibilidad de modelos API depende de la cuenta.

La prueba automatizada de grabación y mezcla del prototipo usó fuentes sintéticas. No acredita por sí sola la selección correcta de una pantalla, un micrófono ni permisos en el equipo de otra persona.

El adaptador Whisper incluido usa CPU/int8 y el contrato `/transcribe` para canales conocidos. Su sintaxis se valida; la transcripción con modelos descargados no se ejecuta durante el empaquetado. No incluye pyannote ni enrolamiento biométrico.

## Referencias oficiales revisadas

- [npm pack](https://docs.npmjs.com/cli/v11/commands/npm-pack/): contenido distribuible y lista `files`.
- [GitHub Actions para Node](https://docs.github.com/en/actions/tutorials/build-and-test-code/nodejs): instalación reproducible con lockfile y matriz.
- [Codex CLI](https://developers.openai.com/codex/cli/): instalación e inicio de sesión.
- [faster-whisper](https://github.com/SYSTRAN/faster-whisper): CPU/int8 y requisitos GPU.
- [Kokoro](https://github.com/hexgrad/kokoro): instalación y modelos de voz.

Revisión posterior: ver [hallazgos, correcciones y siguiente prueba](review-before-pilot.md).

El primer módulo Rust está activo por defecto. El servidor compilado volvió a arrancar con el módulo nativo y datos aislados. La matriz remota de CI sigue pendiente de ejecutarse en GitHub.

La instalación limpia desde el ZIP aprobó npm ci, compilación nativa desde fuentes, TypeScript y las 66 pruebas. Durante esta prueba se detectó y corrigió el fallo de MSVC con rutas largas mediante una caché corta por checkout. No se copiaron binarios nativos de desarrollo a esa instalación.

## Cierre de los 12 núcleos nativos

La entrega ampliada aprobó 87 pruebas de aplicación, TypeScript, compilación de los 12 núcleos y arranque HTTP del servidor compilado. Los gates estrictos aprobaron 10.111 casos registrados y la revisión independiente verificó las fachadas compiladas.

Una instalación independiente desde el ZIP verificó todos los hashes, instaló las 45 dependencias con npm ci y volvió a compilar los 12 núcleos desde fuentes, sin copiar binarios nativos. También aprobó las 87 pruebas, build y arranque con datos aislados. Se conservaron Node y los runtimes de navegador/modelos. Las cifras de 66 pruebas anteriores corresponden a la primera entrega.
