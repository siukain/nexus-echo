//! Audio is sent only to the existing loopback HTTP API. NDJSON carries metadata.
use super::transcription_fanout::{Consumer, Packet};
use base64::Engine as _;
use serde_json::{Value, json};
use std::{
    io::{self, Read, Write},
    net::{Ipv4Addr, SocketAddrV4, TcpStream},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub struct Config {
    pub port: u16,
    pub call_id: String,
    pub token: String,
}
const IO_TICK: Duration = Duration::from_millis(100);
const MAX_RESPONSE: usize = 64 * 1024;

fn convert(input: &[u8]) -> Result<Vec<u8>, &'static str> {
    if input.len() < 8 || input.len() % 8 != 0 || input.len() > 384_000 {
        return Err("Muestras de audio inválidas");
    }
    let mut output = Vec::with_capacity(input.len() / 4);
    for pair in input.chunks_exact(8) {
        let a = f32::from_le_bytes(pair[..4].try_into().unwrap());
        let b = f32::from_le_bytes(pair[4..].try_into().unwrap());
        if !a.is_finite() || !b.is_finite() {
            return Err("Muestras de audio inválidas");
        }
        let sample =
            (((f64::from(a) + f64::from(b)) / 2.0).clamp(-1.0, 1.0) * 32767.0).round() as i16;
        output.extend(sample.to_le_bytes());
    }
    Ok(output)
}

fn request(
    port: u16,
    path: &str,
    body: &Value,
    stop: &AtomicBool,
    timeout: Duration,
) -> Result<(u16, Vec<u8>), &'static str> {
    const CANCELLED: &str = "Transcripción detenida";
    if stop.load(Ordering::Acquire) {
        return Err(CANCELLED);
    }
    let deadline = Instant::now() + timeout;
    let address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
    let mut socket =
        TcpStream::connect_timeout(&address.into(), timeout.min(Duration::from_millis(400)))
            .map_err(|_| "Servidor local no disponible")?;
    socket
        .set_write_timeout(Some(IO_TICK))
        .map_err(|_| "No se pudo configurar la conexión")?;
    socket
        .set_read_timeout(Some(IO_TICK))
        .map_err(|_| "No se pudo configurar la conexión")?;
    let payload = body.to_string();
    let wire = format!(
        "POST {path} HTTP/1.1\r\nHost: localhost:{port}\r\nOrigin: http://localhost:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    );
    let mut remaining = wire.as_bytes();
    let recoverable = |e: &io::Error| {
        matches!(
            e.kind(),
            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted
        )
    };
    let check = || {
        if stop.load(Ordering::Acquire) {
            Err(CANCELLED)
        } else if Instant::now() >= deadline {
            Err("El servidor local no respondió a tiempo")
        } else {
            Ok(())
        }
    };
    while !remaining.is_empty() {
        check()?;
        match socket.write(remaining) {
            Ok(n) if n > 0 => remaining = &remaining[n..],
            Err(ref e) if recoverable(e) => {}
            _ => return Err("No se pudo enviar la solicitud al servidor local"),
        }
    }
    let mut response = Vec::new();
    let mut buffer = [0u8; 4096];
    loop {
        check()?;
        match socket.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) if response.len() + n <= MAX_RESPONSE => response.extend_from_slice(&buffer[..n]),
            Ok(_) => return Err("Respuesta local demasiado grande"),
            Err(ref e) if recoverable(e) => {}
            Err(_) => return Err("El servidor local no respondió"),
        }
    }
    let boundary = response
        .windows(4)
        .position(|bytes| bytes == b"\r\n\r\n")
        .ok_or("Respuesta local inválida")?;
    let headers =
        std::str::from_utf8(&response[..boundary]).map_err(|_| "Respuesta local inválida")?;
    let status = headers
        .lines()
        .next()
        .and_then(|line| line.split_ascii_whitespace().nth(1))
        .and_then(|code| code.parse().ok())
        .ok_or("Respuesta local inválida")?;
    Ok((status, response.split_off(boundary + 4)))
}

fn body(
    config: &Config,
    packet: &Packet,
    sequence: u64,
    anchor: (u64, u64),
) -> Result<Value, &'static str> {
    let pcm = convert(&packet.pcm_f32)?;
    let duration = pcm.len() as u64 * 1000 / 48_000;
    if duration < 100 {
        return Err("Tramo demasiado corto para transcribir");
    }
    let delta = packet
        .capture_qpc_100ns
        .checked_sub(anchor.0)
        .ok_or("Reloj de captura retrocedió")?
        / 10_000;
    let start = anchor
        .1
        .checked_add(delta)
        .ok_or("Reloj de captura inválido")?;
    let end = start
        .checked_add(duration)
        .ok_or("Reloj de captura inválido")?;
    Ok(
        json!({"callId":config.call_id,"token":config.token,"sequence":sequence,"captureStart":start,"captureEnd":end,"audio":base64::engine::general_purpose::STANDARD.encode(pcm)}),
    )
}

pub fn close(config: &Config) -> Result<(), &'static str> {
    let (status, _) = request(
        config.port,
        "/native-transcription/stop",
        &json!({"callId":config.call_id,"token":config.token}),
        &AtomicBool::new(false),
        Duration::from_millis(900),
    )?;
    match status {
        200 | 409 => Ok(()),
        _ => Err("El servidor local no confirmó el cierre del canal"),
    }
}

#[cfg(windows)]
fn start_request_id() -> Result<String, &'static str> {
    #[link(name="advapi32")] unsafe extern "system" { #[link_name="SystemFunction036"] fn random(buffer:*mut u8, len:u32)->u8; }
    let mut bytes=[0u8;16];
    if unsafe { random(bytes.as_mut_ptr(),bytes.len() as u32) }==0 { return Err("No se pudo crear identificador seguro"); }
    Ok(bytes.iter().map(|b|format!("{b:02x}")).collect())
}
#[cfg(unix)]
fn start_request_id() -> Result<String, &'static str> {
    let mut bytes = [0u8; 16];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut source| source.read_exact(&mut bytes))
        .map_err(|_| "No se pudo crear identificador seguro")?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}
#[cfg(not(any(windows, unix)))]
fn start_request_id() -> Result<String, &'static str> { Err("Identificador seguro no disponible") }
fn cancel_start(config:&Config,channel:&str,id:&str) -> Result<(), &'static str> {
    match request(config.port,"/native-transcription/cancel-start",&json!({"callId":config.call_id,"channel":channel,"requestId":id}),&AtomicBool::new(false),Duration::from_millis(900)) {
        Ok((200,_))=>Ok(()), _=>Err("No se pudo confirmar la cancelación del inicio remoto")
    }
}
pub fn run(
    consumer: Consumer,
    config: &mut Config,
    channel: &str,
    stop: &AtomicBool,
    mut emit: impl FnMut(Value),
) -> Result<(), &'static str> {
    let mut anchor = None;
    let mut sequence = 0;
    let mut previous_end: u64 = 0;
    while !stop.load(Ordering::Acquire) {
        let packet = match consumer.rx.recv_timeout(IO_TICK) {
            Ok(packet) => packet,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        if stop.load(Ordering::Acquire) {
            break;
        }
        let dropped = consumer.take_dropped();

        let duration = packet.pcm_f32.len() as u64 * 1000 / 192_000;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        let reference =
            *anchor.get_or_insert((packet.capture_qpc_100ns, now.saturating_sub(duration)));
        let relative_start = packet.capture_qpc_100ns.checked_sub(reference.0).map(|ticks| ticks / 10_000);
        let relative_previous_end = previous_end.checked_sub(reference.1);
        if dropped > 0 || packet.discontinuity {
            emit(json!({"event":"transcription_gap","dropped":dropped,"discontinuity":packet.discontinuity,
                "start_ms":relative_previous_end,"end_ms":relative_start,
                "reason":if dropped > 0 { "queue_saturation" } else { "source_discontinuity" },"uncertain":true}));
        }
        let Ok(payload) = body(config, &packet, sequence, reference) else {
            emit(json!({"event":"transcription_gap","dropped":1,"start_ms":relative_start,"end_ms":relative_start.map(|start| start.saturating_add(duration)),"reason":"invalid_audio","uncertain":true}));
            continue;
        };
        let start = payload["captureStart"].as_u64().unwrap();
        if previous_end != 0 && start + 25 < previous_end {
            emit(json!({"event":"transcription_gap","dropped":1,"discontinuity":true,"start_ms":relative_start,"end_ms":relative_start.map(|start| start.saturating_add(duration)),"reason":"clock_overlap","uncertain":true}));
            continue;
        }
        let result = request(
            config.port,
            "/native-transcription/chunk",
            &payload,
            stop,
            Duration::from_secs(50),
        );
        if stop.load(Ordering::Acquire) {
            break;
        }
        if !matches!(&result, Ok((200, _))) {
            emit(json!({"event":"transcription_gap","dropped":1,"start_ms":relative_start,"end_ms":relative_start.map(|start| start.saturating_add(duration)),"reason":"provider_failure","uncertain":true}));
        }
        let reply = match result {
            Ok((200, reply)) => reply,
            _ => {
                // Una solicitud ambigua jamás se reenvía. Abrir un canal nuevo
                // descarta cualquier secuencia incierta y procesa solo audio futuro.
                let mut recovered = false;
                for seconds in [1,2,4,8] {
                    emit(json!({"event":"transcription_retry","after_seconds":seconds}));
                    let deadline=Instant::now()+Duration::from_secs(seconds);
                    while Instant::now()<deadline && !stop.load(Ordering::Acquire) { std::thread::sleep(IO_TICK); }
                    if stop.load(Ordering::Acquire) { return Ok(()); }
                    let _=request(config.port,"/native-transcription/stop",&json!({"callId":config.call_id,"token":config.token}),stop,Duration::from_millis(900));
                    let attempt=start_request_id()?;
                    let opened=request(config.port,"/native-transcription/start",&json!({"callId":config.call_id,"channel":channel,"consent":true,"provider":"openai","requestId":attempt}),stop,Duration::from_secs(3));
                    if let Ok((200, bytes))=opened {
                        if let Ok(value)=serde_json::from_slice::<Value>(&bytes) {
                            if let Some(token)=value["token"].as_str().filter(|token|!token.is_empty()) {
                                config.token=token.to_owned();
                                if stop.load(Ordering::Acquire) { let cancelled=cancel_start(config,channel,&attempt); let closed=close(config); cancelled?; closed?; return Ok(()); }
                                sequence=0; recovered=true; break;
                            }
                        }
                    }
                    cancel_start(config,channel,&attempt)?;
                    if stop.load(Ordering::Acquire) { return Ok(()); }
                }
                if !recovered {
                    let mut discarded=consumer.take_dropped();
                    while consumer.rx.try_recv().is_ok() { discarded+=1; }
                    emit(json!({"event":"transcription_gap","dropped":discarded,"start_ms":relative_start,"end_ms":null,"reason":"provider_unavailable","uncertain":true}));
                    return Err("No se pudo reconectar; reintenta manualmente");
                }
                let mut last_end=relative_start.map(|start|start.saturating_add(duration));
                while let Ok(stale)=consumer.rx.try_recv() {
                    let length=stale.pcm_f32.len() as u64*1000/192_000;
                    last_end=stale.capture_qpc_100ns.checked_sub(reference.0).map(|ticks|ticks/10_000+length);
                }
                let dropped=consumer.take_dropped();
                emit(json!({"event":"transcription_gap","dropped":dropped,"start_ms":relative_start,"end_ms":last_end,"reason":"provider_reconnect","uncertain":true}));
                previous_end=0;
                continue;
            }
        };
        let reply: Value =
            serde_json::from_slice(&reply).map_err(|_| "Respuesta local inválida")?;
        let has_text = reply["hasText"]
            .as_bool()
            .ok_or("Respuesta local sin estado de transcripción")?;
        previous_end = payload["captureEnd"].as_u64().unwrap();
        sequence += 1;
        emit(json!({"event":"transcription_chunk","hasText":has_text}));
    }
    let dropped = consumer.take_dropped();
    if dropped > 0 {
        emit(json!({"event":"transcription_gap","dropped":dropped,"start_ms":anchor.and_then(|reference| previous_end.checked_sub(reference.1)),"end_ms":null,"reason":"queue_saturation","uncertain":true}));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::transcription_fanout;
    use super::*;
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
        thread,
    };

    fn fixture() -> Packet {
        Packet {
            pcm_f32: vec![0; 192_000],
            capture_qpc_100ns: 30_000_000,
            discontinuity: false,
        }
    }

    #[test]
    fn converts_and_checks_timestamp_and_length() {
        let packet = fixture();
        let config = Config {
            port: 3003,
            call_id: "call".into(),
            token: "secret".into(),
        };
        let result = body(&config, &packet, 3, (20_000_000, 1000)).unwrap();
        assert_eq!(result["captureStart"], 2000);
        assert_eq!(result["captureEnd"], 3000);
        assert_eq!(result["sequence"], 3);
        let pcm = base64::engine::general_purpose::STANDARD
            .decode(result["audio"].as_str().unwrap())
            .unwrap();
        assert_eq!(pcm, vec![0; 48_000]);
        assert!(body(&config, &packet, 0, (40_000_000, 0)).is_err());
        assert!(convert(&f32::NAN.to_le_bytes().repeat(2)).is_err());
    }

    fn receive(listener: &TcpListener, path: &str) -> (TcpStream, Value) {
        listener.set_nonblocking(true).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        let (mut socket, address) = loop {
            match listener.accept() {
                Ok(connection) => break connection,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(10));
                }
                Err(e) => panic!("No se recibió {path}: {e}"),
            }
        };
        assert!(address.ip().is_loopback());
        socket.set_nonblocking(false).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut input = BufReader::new(&mut socket);
        let mut line = String::new();
        input.read_line(&mut line).unwrap();
        assert_eq!(line.trim_end(), format!("POST {path} HTTP/1.1"));
        let mut length = None;
        loop {
            line.clear();
            assert!(input.read_line(&mut line).unwrap() > 0);
            if line == "\r\n" {
                break;
            }
            if let Some(value) = line.strip_prefix("Content-Length: ") {
                length = Some(value.trim().parse().unwrap());
            }
        }
        let mut body = vec![0; length.unwrap()];
        input.read_exact(&mut body).unwrap();
        (socket, serde_json::from_slice(&body).unwrap())
    }

    fn respond(mut socket: TcpStream, status: &str, body: &str) {
        write!(
            socket,
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
    }

    #[test]
    fn sends_synthetic_pcm_and_exposes_only_the_server_text_flag() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let mut config = Config {
            port: listener.local_addr().unwrap().port(),
            call_id: "meeting".into(),
            token: "fixture".into(),
        };
        let server = thread::spawn(move || {
            for (sequence, text) in [(0, false), (1, true)] {
                let (socket, body) = receive(&listener, "/native-transcription/chunk");
                assert_eq!(body["sequence"], sequence);
                assert_eq!(body["callId"], "meeting");
                assert_eq!(body["token"], "fixture");
                let decoded = base64::engine::general_purpose::STANDARD
                    .decode(body["audio"].as_str().unwrap())
                    .unwrap();
                assert_eq!(decoded, vec![0; 48_000]);
                respond(
                    socket,
                    "200 OK",
                    &json!({"accepted":true,"hasText":text}).to_string(),
                );
            }
            let (socket, body) = receive(&listener, "/native-transcription/stop");
            assert_eq!(body, json!({"callId":"meeting","token":"fixture"}));
            respond(socket, "200 OK", "{}");
        });
        let (producer, consumer) = transcription_fanout::channel();
        let packet = fixture();
        producer
            .offer(&packet.pcm_f32, packet.capture_qpc_100ns, false)
            .unwrap();
        producer
            .offer(&packet.pcm_f32, packet.capture_qpc_100ns + 10_000_000, true)
            .unwrap();
        drop(producer);
        let mut events = Vec::new();
        run(consumer, &mut config, "yo", &AtomicBool::new(false), |event| {
            events.push(event)
        })
        .unwrap();
        close(&config).unwrap();
        server.join().unwrap();
        assert_eq!(
            events,
            [
                json!({"event":"transcription_chunk","hasText":false}),
                json!({"event":"transcription_gap","dropped":0,"discontinuity":true,"start_ms":1000,"end_ms":1000,"reason":"source_discontinuity","uncertain":true}),
                json!({"event":"transcription_chunk","hasText":true}),
            ]
        );
    }

    #[test]
    fn cancels_an_inflight_chunk_and_discards_queued_audio() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let mut config = Config {
            port: listener.local_addr().unwrap().port(),
            call_id: "meeting".into(),
            token: "fixture".into(),
        };
        let stop = AtomicBool::new(false);
        let (producer, consumer) = transcription_fanout::channel();
        let packet = fixture();
        producer
            .offer(&packet.pcm_f32, packet.capture_qpc_100ns, false)
            .unwrap();
        producer
            .offer(
                &packet.pcm_f32,
                packet.capture_qpc_100ns + 10_000_000,
                false,
            )
            .unwrap();
        thread::scope(|scope| {
            let worker = scope.spawn(|| {
                run(consumer, &mut config, "yo", &stop, |_| {
                    panic!("cancelled audio must not emit a chunk")
                })
                .unwrap();
                close(&config).unwrap();
            });
            let (mut socket, _) = receive(&listener, "/native-transcription/chunk");
            stop.store(true, Ordering::Release);
            assert_eq!(socket.read(&mut [0]).unwrap(), 0);
            let (socket, _) = receive(&listener, "/native-transcription/stop");
            respond(socket, "409 Conflict", "{}");
            worker.join().unwrap();
        });
    }

    #[test]
    fn cancellation_during_reconnect_closes_pending_start_and_sends_no_audio() {
        let listener=TcpListener::bind((Ipv4Addr::LOCALHOST,0)).unwrap();
        let mut config=Config { port:listener.local_addr().unwrap().port(),call_id:"meeting".into(),token:"old".into() };
        let stop=AtomicBool::new(false);
        let (producer,consumer)=transcription_fanout::channel(); let packet=fixture();
        producer.offer(&packet.pcm_f32,packet.capture_qpc_100ns,false).unwrap();
        thread::scope(|scope| {
            let worker=scope.spawn(||run(consumer,&mut config,"yo",&stop,|_|{}));
            let (socket,_)=receive(&listener,"/native-transcription/chunk"); respond(socket,"502 Bad Gateway","{}");
            let (socket,_)=receive(&listener,"/native-transcription/stop"); respond(socket,"200 OK","{}");
            let (mut opening,body)=receive(&listener,"/native-transcription/start");
            stop.store(true,Ordering::Release);
            assert_eq!(opening.read(&mut [0]).unwrap(),0);
            let (socket,cancel)=receive(&listener,"/native-transcription/cancel-start");
            assert_eq!(cancel["requestId"],body["requestId"]); assert_eq!(cancel["channel"],"yo");
            respond(socket,"200 OK","{}");
            assert!(worker.join().unwrap().is_ok());
        });
    }

    #[test]
    fn reconnects_new_session_without_replaying_failed_audio() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let mut config = Config { port:listener.local_addr().unwrap().port(), call_id:"meeting".into(), token:"old".into() };
        let (producer,consumer)=transcription_fanout::channel();
        let packet=fixture(); producer.offer(&packet.pcm_f32,packet.capture_qpc_100ns,false).unwrap();
        let (ready_tx,ready_rx)=mpsc::channel();
        let server=thread::spawn(move || {
            let (socket,old)=receive(&listener,"/native-transcription/chunk"); assert_eq!(old["token"],"old");
            respond(socket,"502 Bad Gateway","{}");
            let (socket,stop)=receive(&listener,"/native-transcription/stop"); assert_eq!(stop["token"],"old"); respond(socket,"409 Conflict","{}");
            let (socket,start)=receive(&listener,"/native-transcription/start"); assert_eq!(start["channel"],"yo"); assert_eq!(start["consent"],true); respond(socket,"200 OK",r#"{"token":"new"}"#);
            ready_rx.recv_timeout(Duration::from_secs(3)).unwrap();
            let (socket,fresh)=receive(&listener,"/native-transcription/chunk");
            assert_eq!(fresh["token"],"new"); assert_eq!(fresh["sequence"],0); assert!(fresh["captureStart"].as_u64().unwrap()>old["captureStart"].as_u64().unwrap());
            respond(socket,"200 OK",r#"{"hasText":true}"#);
            let (socket,closed)=receive(&listener,"/native-transcription/stop"); assert_eq!(closed["token"],"new"); respond(socket,"200 OK","{}");
        });
        let mut events=Vec::new();
        let stop=AtomicBool::new(false);
        run(consumer,&mut config,"yo",&stop,|event| {
            if event["reason"]=="provider_reconnect" { producer.offer(&packet.pcm_f32,packet.capture_qpc_100ns+30_000_000,false).unwrap(); ready_tx.send(()).unwrap(); }
            if event["event"]=="transcription_chunk" { stop.store(true,Ordering::Release); }
            events.push(event);
        }).unwrap_or_else(|_|panic!("unexpected failure"));
        close(&config).unwrap();
        drop(producer); server.join().unwrap();
        assert!(events.iter().any(|e|e["reason"]=="provider_failure"));
        assert!(events.iter().any(|e|e["reason"]=="provider_reconnect"));
    }
}
