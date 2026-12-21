//! Explicit, opt-in Realtime voice. The local mode remains the default.
use base64::Engine as _;
use futures_util::{SinkExt,StreamExt};
use serde_json::{json,Value};
use std::{path::Path,time::Duration};
use tokio_tungstenite::tungstenite::{client::IntoClientRequest,Message};

pub struct VoiceConfig { pub realtime:bool, pub model:String, pub voice:String, pub language:String, pub speed:f64, pub personality:String }
pub fn config(root:&Path)->Result<VoiceConfig,String> {
    let data=match std::fs::read(root.join("data/codex-notices/voice.json")) {Ok(v)=>v,Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(VoiceConfig{realtime:false,model:"gpt-realtime-2.1".into(),voice:"marin".into(),language:"es".into(),speed:1.0,personality:String::new()}),Err(e)=>return Err(e.to_string())};
    if data.len()>4096{return Err("Configuración de voz demasiado grande".into())}
    let v:Value=serde_json::from_slice(&data).map_err(|_|"Configuración de voz inválida")?;
    let mode=v["mode"].as_str().filter(|m|matches!(*m,"local"|"realtime")).ok_or("Modo de voz inválido")?;
    let model=v["model"].as_str().filter(|m|!m.is_empty()&&m.len()<=100&&m.bytes().all(|c|c.is_ascii_alphanumeric()||b"-_.".contains(&c))).ok_or("Modelo Realtime inválido")?;
    let voice=v["voice"].as_str().filter(|s|matches!(*s,"alloy"|"ash"|"ballad"|"coral"|"echo"|"sage"|"shimmer"|"verse"|"marin"|"cedar")).ok_or("Voz Realtime inválida")?;
    let language=v["language"].as_str().unwrap_or("es");
    if !matches!(language,"es"|"en"|"pt"|"fr"|"de") {return Err("Idioma de voz inválido".into())}
    let speed=v.get("speed").map(|s|s.as_f64().filter(|v|(0.25..=1.5).contains(v)).ok_or("Velocidad de voz inválida")).transpose()?.unwrap_or(1.0);
    let personality=v.get("personality").map(|v|v.as_str().filter(|s|s.chars().count()<=300&&!s.chars().any(|c|c.is_control())).ok_or("Personalidad de voz inválida")).transpose()?.unwrap_or("");
    Ok(VoiceConfig{realtime:mode=="realtime",model:model.into(),voice:voice.into(),language:language.into(),speed,personality:personality.into()})
}
pub fn language_name(language:&str)->&'static str {match language {"en"=>"English","pt"=>"Português","fr"=>"Français","de"=>"Deutsch",_=>"Español"}}
pub fn api_key(root:&Path)->Option<String> {
    if crate::vault::profile().is_some(){return crate::vault::key("openai")}
    std::fs::read(root.join(".env.credentials")).ok().and_then(|v|serde_json::from_slice::<Value>(&v).ok()).and_then(|v|v["openai"].as_str().map(str::to_owned)).filter(|s|!s.is_empty())
        .or_else(||std::env::var("OPENAI_API_KEY").ok().filter(|s|!s.is_empty()))
        .or_else(||dotenvy::from_path_iter(root.join(".env")).ok()?.filter_map(Result::ok).filter(|(k,_)|k=="OPENAI_API_KEY").map(|(_,v)|v).last())
}
pub struct VoiceResult {pub transcript:String,pub wav:Vec<u8>}
pub async fn generate(key:&str,model:&str,voice:&str,text:&str,instructions:&str)->Result<VoiceResult,String> {
    generate_styled(key,model,voice,text,instructions,1.0,"").await
}
pub async fn generate_styled(key:&str,model:&str,voice:&str,text:&str,instructions:&str,speed:f64,personality:&str)->Result<VoiceResult,String> {
    if key.is_empty(){return Err("Falta OPENAI_API_KEY para Realtime".into())}
    if !(0.25..=1.5).contains(&speed) || personality.chars().count()>300 || personality.chars().any(|c|c.is_control()) {return Err("Estilo de voz inválido".into())}
    if text.is_empty()||text.len()>128_000{return Err("Texto de voz inválido".into())}
    let url=format!("wss://api.openai.com/v1/realtime?model={model}");
    let mut req=url.into_client_request().map_err(|_|"Modelo Realtime inválido")?;
    req.headers_mut().insert("Authorization",format!("Bearer {key}").parse().map_err(|_|"Credencial inválida")?);
    tokio::time::timeout(Duration::from_secs(60),async move {
        let (socket,_)=tokio_tungstenite::connect_async(req).await.map_err(|_|"No se pudo conectar a Realtime")?;
        let instructions=if personality.trim().is_empty(){instructions.to_owned()}else{format!("{instructions}\nVoice delivery style: {}",personality.trim())};
        exchange(socket,voice,text,&instructions,speed).await
    }).await.map_err(|_|"Tiempo de espera de Realtime agotado".to_owned())?
}
async fn exchange<S>(mut socket:tokio_tungstenite::WebSocketStream<S>,voice:&str,text:&str,instructions:&str,speed:f64)->Result<VoiceResult,String>
where S:tokio::io::AsyncRead+tokio::io::AsyncWrite+Unpin {
        socket.send(Message::Text(json!({"type":"session.update","session":{"type":"realtime","output_modalities":["audio"],"instructions":instructions,"audio":{"output":{"format":{"type":"audio/pcm","rate":24000},"voice":voice,"speed":speed}}}}).to_string().into())).await.map_err(|_|"No se pudo configurar Realtime")?;
        socket.send(Message::Text(json!({"type":"conversation.item.create","item":{"type":"message","role":"user","content":[{"type":"input_text","text":text}]}}).to_string().into())).await.map_err(|_|"No se pudo enviar el texto")?;
        socket.send(Message::Text(json!({"type":"response.create","response":{"output_modalities":["audio"]}}).to_string().into())).await.map_err(|_|"No se pudo iniciar respuesta")?;
        let mut pcm=Vec::new();let mut transcript=String::new();
        while let Some(message)=socket.next().await {
            let message=message.map_err(|_|"Conexión Realtime interrumpida")?;
            let Message::Text(text)=message else {continue};let v:Value=serde_json::from_str(&text).map_err(|_|"Evento Realtime inválido")?;
            match v["type"].as_str().unwrap_or("") {
                "error"=>return Err("Realtime rechazó la solicitud; revisa modelo, voz y acceso".into()),
                "response.output_audio.delta"=>{let chunk=base64::engine::general_purpose::STANDARD.decode(v["delta"].as_str().unwrap_or("")).map_err(|_|"Audio Realtime inválido")?; if pcm.len()+chunk.len()>12_000_000{return Err("Audio Realtime excede el límite".into())} pcm.extend(chunk);},
                "response.output_audio_transcript.done"=>transcript=v["transcript"].as_str().unwrap_or("").to_owned(),
                "response.done"=>{if v["response"]["status"]!="completed" {return Err("Respuesta Realtime incompleta".into())} if pcm.is_empty()||transcript.trim().is_empty(){return Err("Realtime no devolvió audio y transcripción completos".into())} return Ok(VoiceResult{transcript,wav:pcm_wav(&pcm)?});},_=>{}
            }
        }
        Err("Realtime terminó sin completar la respuesta".into())
}
fn pcm_wav(pcm:&[u8])->Result<Vec<u8>,String> {
    if pcm.len()%2!=0||pcm.len()>u32::MAX as usize-36 {return Err("Audio PCM inválido".into())}
    let n=pcm.len() as u32;let mut wav=Vec::with_capacity(pcm.len()+44);
    wav.extend(b"RIFF");wav.extend((n+36).to_le_bytes());wav.extend(b"WAVEfmt ");wav.extend(16u32.to_le_bytes());wav.extend(1u16.to_le_bytes());wav.extend(1u16.to_le_bytes());wav.extend(24000u32.to_le_bytes());wav.extend(48000u32.to_le_bytes());wav.extend(2u16.to_le_bytes());wav.extend(16u16.to_le_bytes());wav.extend(b"data");wav.extend(n.to_le_bytes());wav.extend(pcm);Ok(wav)
}
#[cfg(test)] mod tests {
    use super::*;
    #[test] fn local_default_and_pcm_header(){let dir=tempfile::tempdir().unwrap();assert!(!config(dir.path()).unwrap().realtime);let wav=pcm_wav(&[0,0,1,0]).unwrap();assert_eq!(&wav[..4],b"RIFF");assert_eq!(&wav[8..12],b"WAVE");assert!(pcm_wav(&[0]).is_err());}
    #[test] fn realtime_requires_explicit_valid_configuration(){let dir=tempfile::tempdir().unwrap();let root=dir.path().join("data/codex-notices");std::fs::create_dir_all(&root).unwrap();std::fs::write(root.join("voice.json"),r#"{"mode":"realtime","model":"gpt-realtime-2.1","voice":"marin"}"#).unwrap();assert!(config(dir.path()).unwrap().realtime);std::fs::write(root.join("voice.json"),r#"{"mode":"realtime","model":"gpt-realtime-2.1","voice":"invalid"}"#).unwrap();assert!(config(dir.path()).is_err());}
    #[test] fn style_defaults_and_invalid_values() {let dir=tempfile::tempdir().unwrap();let default=config(dir.path()).unwrap();assert_eq!(default.speed,1.0);assert!(default.personality.is_empty());let root=dir.path().join("data/codex-notices");std::fs::create_dir_all(&root).unwrap();std::fs::write(root.join("voice.json"),r#"{"mode":"realtime","model":"gpt-realtime-2.1","voice":"cedar","speed":1.2,"personality":"Warm and clear"}"#).unwrap();let v=config(dir.path()).unwrap();assert_eq!(v.speed,1.2);assert_eq!(v.personality,"Warm and clear");std::fs::write(root.join("voice.json"),r#"{"mode":"realtime","model":"gpt-realtime-2.1","voice":"cedar","speed":1.6}"#).unwrap();assert!(config(dir.path()).is_err());}
    #[tokio::test] async fn websocket_receives_audio_transcript_and_completed_status(){
        let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();let addr=listener.local_addr().unwrap();
        let server=tokio::spawn(async move {let (tcp,_)=listener.accept().await.unwrap();let mut ws=tokio_tungstenite::accept_async(tcp).await.unwrap();for kind in ["session.update","conversation.item.create","response.create"] {let msg=ws.next().await.unwrap().unwrap().into_text().unwrap();let v:Value=serde_json::from_str(&msg).unwrap();assert_eq!(v["type"],kind);if kind=="session.update" {assert_eq!(v["session"]["audio"]["output"]["speed"],1.2);assert_eq!(v["session"]["instructions"],"Warm and clear");}} for event in [json!({"type":"response.output_audio.delta","delta":"AAABAA=="}),json!({"type":"response.output_audio_transcript.done","transcript":"Aviso de prueba"}),json!({"type":"response.done","response":{"status":"completed"}})]{ws.send(Message::Text(event.to_string().into())).await.unwrap();}});
        let (ws,_)=tokio_tungstenite::connect_async(format!("ws://{addr}")).await.unwrap();let result=exchange(ws,"marin","dato ficticio","Warm and clear",1.2).await.unwrap();assert_eq!(result.transcript,"Aviso de prueba");assert_eq!(&result.wav[44..],&[0,0,1,0]);server.await.unwrap();
    }
}
