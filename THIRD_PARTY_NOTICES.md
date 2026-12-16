# Dependencias externas

Este proyecto no incorpora pesos de modelos ni binarios de terceros. Las dependencias se instalan mediante npm/pip y mantienen sus propias licencias. OpenAI SDK, dotenv y Zod se incluyen como dependencias de ejecución; TypeScript y tsx se usan para desarrollo. Los servicios opcionales usan Flask, NumPy, SoundFile, faster-whisper/CTranslate2 y Kokoro/PyTorch.

Revisa sus licencias y las de los modelos descargados antes de redistribuir un producto. Referencias: https://github.com/SYSTRAN/faster-whisper y https://github.com/hexgrad/kokoro.

La licencia del código de esta aplicación queda pendiente de elección por su propietario (`UNLICENSED`); subir a GitHub no concede automáticamente una licencia de código abierto.

El piloto GPUI incluye una copia modificada de `windows-capture` bajo licencia
MIT. Se conserva el texto de licencia original en
[`tmp/nexus-echo/vendor/windows-capture/LICENCE`](tmp/nexus-echo/vendor/windows-capture/LICENCE).
Las demás dependencias Rust se resuelven mediante sus manifiestos y archivos
`Cargo.lock`; sus licencias deben revisarse para cualquier redistribución.


Los bindings generados por Rust Anything incluyen su [aviso MIT](rust/copilot-companion-rs/LICENSE-RUST-ANYTHING-MIT). El crate incorpora dependencias N-API, serde/serde_json y rusty_alloc, con versiones fijadas en Cargo.lock y sus propias licencias. No se incluyen binarios de esas dependencias en el ZIP de fuentes.
