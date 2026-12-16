//! A bounded native Realtime transcription session. No microphone is opened here.
//! Audio remains in binary buffers inside the trusted process; callers opt in to
//! forwarding it to the provider and decide how to handle discontinuities.
use base64::Engine as _;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::{collections::HashMap, time::Duration};
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{Message, client::IntoClientRequest, protocol::WebSocketConfig},
};

pub const MIN_PCM_BYTES: usize = 4_800;
pub const MAX_PCM_BYTES: usize = 480_000; // 10 s, mono PCM16 at 24 kHz
const WIRE_CHUNK: usize = 9_600;
type Socket = WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;
pub struct Session {
    socket: Socket,
}

impl Session {
    pub async fn connect(key: &str, languages: &[&str]) -> Result<Self, String> {
        Self::connect_openai(key, session_update(languages)?["session"].clone()).await
    }

    pub async fn connect_openai(key: &str, session: Value) -> Result<Self, String> {
        Self::connect_at(
            "wss://api.openai.com/v1/realtime?intent=transcription",
            key,
            session,
        )
        .await
    }

    async fn connect_at(url: &str, key: &str, session: Value) -> Result<Self, String> {
        if key.is_empty() {
            return Err("Falta la clave OpenAI para transcribir".into());
        }
        let mut request = url.into_client_request().map_err(|_| "URL inválida")?;
        request.headers_mut().insert(
            "Authorization",
            format!("Bearer {key}")
                .parse()
                .map_err(|_| "Credencial inválida")?,
        );
        let config = WebSocketConfig::default()
            .max_message_size(Some(256_000))
            .max_frame_size(Some(256_000))
            .max_write_buffer_size(256_000);
        tokio::time::timeout(Duration::from_secs(15), async {
            let (socket, _) =
                tokio_tungstenite::connect_async_with_config(request, Some(config), false)
                    .await
                    .map_err(|_| "No se pudo conectar a transcripción Realtime")?;
            Self::configure(socket, session).await
        })
        .await
        .map_err(|_| "Tiempo de conexión de transcripción agotado".to_owned())?
    }

    /// Negotiate a transcription-only session on an established WebSocket.
    pub async fn configure(mut socket: Socket, session: Value) -> Result<Self, String> {
        let update = json!({"type":"session.update","session":session});
        socket
            .send(Message::Text(update.to_string().into()))
            .await
            .map_err(|_| "No se pudo configurar transcripción")?;
        while let Some(message) = socket.next().await {
            let Message::Text(text) =
                message.map_err(|_| "Se interrumpió la conexión de transcripción")?
            else {
                continue;
            };
            let event: Value =
                serde_json::from_str(&text).map_err(|_| "Evento de transcripción inválido")?;
            match event["type"].as_str() {
                Some("session.updated") => {
                    let requested = &session["audio"]["input"];
                    let acknowledged = &event["session"]["audio"]["input"];
                    if event["session"]["type"] != "transcription"
                        || acknowledged["format"]["type"] != requested["format"]["type"]
                        || acknowledged["format"]["rate"] != requested["format"]["rate"]
                        || acknowledged["transcription"]["model"]
                            != requested["transcription"]["model"]
                        || !acknowledged["turn_detection"].is_null()
                    {
                        return Err(
                            "Realtime confirmó una configuración de transcripción distinta".into(),
                        );
                    }
                    return Ok(Self { socket });
                }
                Some("error") => {
                    return Err("Realtime rechazó la configuración de transcripción".into());
                }
                _ => {}
            }
        }
        Err("La conexión de transcripción se cerró".into())
    }

    /// Process one audio turn at a time so its final text stays paired with its source.
    pub async fn transcribe(&mut self, pcm: &[u8]) -> Result<String, String> {
        tokio::time::timeout(
            Duration::from_secs(45),
            transcribe_turn(&mut self.socket, pcm),
        )
        .await
        .map_err(|_| "Tiempo de transcripción agotado".to_owned())?
    }
}

fn session_update(languages: &[&str]) -> Result<Value, String> {
    if languages.len() > 4
        || languages
            .iter()
            .any(|v| !matches!(*v, "es" | "en" | "pt" | "fr" | "de"))
    {
        return Err("Idiomas de transcripción inválidos".into());
    }
    let mut transcription = json!({"model":"gpt-live-transcribe"});
    if !languages.is_empty() {
        transcription["languages"] = json!(languages)
    }
    Ok(
        json!({"type":"session.update","session":{"type":"transcription","audio":{"input":{"format":{"type":"audio/pcm","rate":24000},"transcription":transcription,"turn_detection":null}}}}),
    )
}

async fn transcribe_turn<S>(socket: &mut WebSocketStream<S>, pcm: &[u8]) -> Result<String, String>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    if pcm.len() < MIN_PCM_BYTES || pcm.len() % 2 != 0 || pcm.len() > MAX_PCM_BYTES {
        return Err("Audio PCM fuera de límites".into());
    }
    for part in pcm.chunks(WIRE_CHUNK) {
        socket.send(Message::Text(json!({"type":"input_audio_buffer.append","audio":base64::engine::general_purpose::STANDARD.encode(part)}).to_string().into())).await.map_err(|_|"No se pudo enviar audio")?;
    }
    socket
        .send(Message::Text(
            json!({"type":"input_audio_buffer.commit"})
                .to_string()
                .into(),
        ))
        .await
        .map_err(|_| "No se pudo cerrar el turno de audio")?;
    let mut item_id = None::<String>;
    let mut completed = HashMap::<String, String>::new();
    while let Some(message) = socket.next().await {
        let message = message.map_err(|_| "Se interrumpió la transcripción")?;
        let Message::Text(text) = message else {
            continue;
        };
        let event: Value =
            serde_json::from_str(&text).map_err(|_| "Evento de transcripción inválido")?;
        match event["type"].as_str().unwrap_or("") {
            "input_audio_buffer.committed" => {
                if item_id.is_some() {
                    return Err("Confirmación de turno duplicada".into());
                }
                item_id = Some(
                    event["item_id"]
                        .as_str()
                        .filter(|id| !id.is_empty())
                        .ok_or("Falta identificador del turno")?
                        .to_owned(),
                );
            }
            "conversation.item.input_audio_transcription.completed" => {
                let id = event["item_id"]
                    .as_str()
                    .ok_or("Falta identificador de transcripción")?;
                let text = event["transcript"]
                    .as_str()
                    .ok_or("Transcripción incompleta")?;
                if completed.len() >= 8 || text.len() > 128_000 {
                    return Err("Demasiados resultados de transcripción".into());
                }
                completed.insert(id.into(), text.into());
            }
            "conversation.item.input_audio_transcription.failed" | "error" => {
                return Err("Realtime no pudo transcribir el turno".into());
            }
            _ => {}
        }
        if let Some(id) = &item_id {
            if let Some(text) = completed.remove(id) {
                return Ok(text);
            }
        }
    }
    Err("La conexión terminó sin transcripción final".into())
}

/// Convert paired 48 kHz mono f32 samples to bounded 24 kHz PCM16.
pub fn downsample_48k_f32_to_24k_pcm16(input: &[u8]) -> Result<Vec<u8>, String> {
    if input.is_empty() || input.len() % 8 != 0 || input.len() > MAX_PCM_BYTES * 4 {
        return Err("Audio de entrada fuera de límites".into());
    }
    let mut out = Vec::with_capacity(input.len() / 4);
    for pair in input.chunks_exact(8) {
        let a = f32::from_le_bytes(pair[..4].try_into().unwrap());
        let b = f32::from_le_bytes(pair[4..].try_into().unwrap());
        if !a.is_finite() || !b.is_finite() {
            return Err("Muestra de audio inválida".into());
        }
        let sample = (((a as f64 + b as f64) / 2.0).clamp(-1.0, 1.0) * 32767.0).round() as i16;
        out.extend(sample.to_le_bytes());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn conversion_bounds_and_config() {
        let input = [
            0.5f32.to_le_bytes(),
            0.5f32.to_le_bytes(),
            (-1.0f32).to_le_bytes(),
            (-1.0f32).to_le_bytes(),
        ]
        .concat();
        let pcm = downsample_48k_f32_to_24k_pcm16(&input).unwrap();
        assert_eq!(pcm.len(), 4);
        assert_eq!(i16::from_le_bytes([pcm[0], pcm[1]]), 16384);
        assert!(downsample_48k_f32_to_24k_pcm16(&[0; 7]).is_err());
        assert!(session_update(&["invalid"]).is_err());
        assert_eq!(
            session_update(&["es", "en"]).unwrap()["session"]["audio"]["input"]["transcription"]["languages"],
            json!(["es", "en"])
        );
    }
    async fn mock_provider_connection(
        tcp: tokio::net::TcpStream,
        transcript: &str,
        fail_turn: bool,
    ) {
        let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
        let update: Value =
            serde_json::from_str(&ws.next().await.unwrap().unwrap().into_text().unwrap()).unwrap();
        assert_eq!(update["type"], "session.update");
        assert_eq!(update["session"]["audio"]["input"]["format"]["rate"], 24000);
        assert_eq!(
            update["session"]["audio"]["input"]["transcription"]["languages"],
            json!(["es"])
        );
        let ack = json!({"type":"session.updated","session":update["session"]});
        ws.send(Message::Text(ack.to_string().into()))
            .await
            .unwrap();
        for kind in ["input_audio_buffer.append", "input_audio_buffer.commit"] {
            let value: Value =
                serde_json::from_str(&ws.next().await.unwrap().unwrap().into_text().unwrap())
                    .unwrap();
            assert_eq!(value["type"], kind);
            if kind == "input_audio_buffer.append" {
                let audio = base64::engine::general_purpose::STANDARD
                    .decode(value["audio"].as_str().unwrap())
                    .unwrap();
                assert_eq!(audio, vec![0; MIN_PCM_BYTES]);
            }
        }
        let events = if fail_turn {
            vec![json!({"type":"error","error":{"message":"TEXT THAT MUST STAY AT THE PROVIDER"}})]
        } else {
            vec![
                json!({"type":"conversation.item.input_audio_transcription.completed","item_id":"old","transcript":"old"}),
                json!({"type":"conversation.item.input_audio_transcription.completed","item_id":"current","transcript":transcript}),
                json!({"type":"input_audio_buffer.committed","item_id":"current"}),
            ]
        };
        for event in events {
            ws.send(Message::Text(event.to_string().into()))
                .await
                .unwrap();
        }
    }

    #[tokio::test]
    async fn independent_sockets_pair_final_items_and_isolate_provider_errors() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mic, _) = listener.accept().await.unwrap();
            let mic = tokio::spawn(mock_provider_connection(mic, "micrófono sintético", false));
            let (participants, _) = listener.accept().await.unwrap();
            mock_provider_connection(participants, "", true).await;
            mic.await.unwrap();
        });
        let url = format!("ws://{addr}");
        let settings = session_update(&["es"]).unwrap()["session"].clone();
        let mut mic = Session::connect_at(&url, "fake-key", settings.clone())
            .await
            .unwrap();
        let mut participants = Session::connect_at(&url, "fake-key", settings)
            .await
            .unwrap();
        let audio = [0; MIN_PCM_BYTES];
        let (mic, participants) =
            tokio::join!(mic.transcribe(&audio), participants.transcribe(&audio));
        assert_eq!(mic.unwrap(), "micrófono sintético");
        assert_eq!(
            participants.unwrap_err(),
            "Realtime no pudo transcribir el turno"
        );
        server.await.unwrap();
    }
}
