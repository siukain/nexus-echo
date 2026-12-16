use std::{io::{BufRead, BufReader, Read, Write}, net::{Ipv4Addr, SocketAddrV4, TcpStream}, sync::{Arc, Weak, Mutex, atomic::{AtomicU16, Ordering}}, thread, time::Duration};

#[derive(Debug)]
pub enum Update { Online(bool), Snapshot(serde_json::Value) }

// SSE transports replaceable state, not capture lifecycle events.
#[derive(Default)]
struct Pending { online: Option<bool>, snapshot: Option<serde_json::Value> }
pub struct Receiver(Arc<Mutex<Pending>>);
pub struct Sender(Weak<Mutex<Pending>>);
pub fn channel() -> (Sender, Receiver) {
    let state = Arc::new(Mutex::new(Pending::default()));
    (Sender(Arc::downgrade(&state)), Receiver(state))
}
impl Sender {
    fn send(&self, update: Update) -> Result<(), &'static str> {
        let state = self.0.upgrade().ok_or("receptor cerrado")?;
        let mut state = state.lock().map_err(|_| "cola bloqueada")?;
        match update { Update::Online(v) => state.online = Some(v), Update::Snapshot(v) => state.snapshot = Some(v) }
        Ok(())
    }
}
impl Receiver {
    pub fn try_recv(&self) -> Result<Update, ()> {
        let mut state = self.0.lock().map_err(|_| ())?;
        if let Some(v) = state.online.take() { return Ok(Update::Online(v)); }
        state.snapshot.take().map(Update::Snapshot).ok_or(())
    }
}

/// Long-lived loopback SSE connection. Reconnects and refreshes /state before reporting online.
pub fn watch(port: Arc<AtomicU16>, updates: Sender) {
    thread::spawn(move || loop {
        if updates.send(Update::Online(false)).is_err() { break; }
        let p = port.load(Ordering::Relaxed);
        if p != 0 {
            let _ = follow(p, &updates);
        }
        thread::sleep(Duration::from_secs(2));
    });
}
fn follow(port: u16, updates: &Sender) -> Result<(), String> {
    // A fresh snapshot closes the gap between reconnects; the first SSE event is also a snapshot.
    let state = super::super::request(port, "GET", "/state", None)?;
    updates.send(Update::Snapshot(state)).map_err(|e| e.to_string())?;
    let address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
    let mut socket = TcpStream::connect_timeout(&address.into(), Duration::from_secs(2)).map_err(|e| e.to_string())?;
    socket.set_read_timeout(Some(Duration::from_secs(25))).map_err(|e| e.to_string())?;
    write!(socket, "GET /events HTTP/1.1\r\nHost: localhost:{port}\r\nOrigin: http://localhost:{port}\r\nAccept: text/event-stream\r\nConnection: close\r\n\r\n").map_err(|e| e.to_string())?;
    let mut reader = BufReader::new(socket);
    let mut line = String::new();
    reader.read_line(&mut line).map_err(|e| e.to_string())?;
    if !line.starts_with("HTTP/1.1 200") { return Err("SSE rechazado".into()); }
    let mut chunked = false;
    loop {
        line.clear(); reader.read_line(&mut line).map_err(|e| e.to_string())?;
        if line == "\r\n" || line == "\n" { break; }
        if line.is_empty() { return Err("SSE sin cabeceras completas".into()); }
        if line.to_ascii_lowercase().starts_with("transfer-encoding:") && line.to_ascii_lowercase().contains("chunked") { chunked = true; }
    }
    if !chunked { return Err("SSE sin transferencia fragmentada".into()); }
    updates.send(Update::Online(true)).map_err(|e| e.to_string())?;
    let mut event_buffer = Vec::new();
    loop {
        line.clear(); reader.read_line(&mut line).map_err(|e| e.to_string())?;
        let length = usize::from_str_radix(line.trim().split(';').next().unwrap_or(""), 16).map_err(|e| e.to_string())?;
        if length == 0 { return Err("SSE terminado".into()); }
        if length > 1024 * 1024 { return Err("Evento SSE demasiado grande".into()); }
        let mut bytes = vec![0; length]; reader.read_exact(&mut bytes).map_err(|e| e.to_string())?;
        let mut end = [0; 2]; reader.read_exact(&mut end).map_err(|e| e.to_string())?;
        if end != *b"\r\n" { return Err("Fragmento SSE inválido".into()); }
        event_buffer.extend_from_slice(&bytes);
        if event_buffer.len() > 1024 * 1024 { return Err("Evento SSE demasiado grande".into()); }
        while let Some(end) = event_buffer.windows(2).position(|w| w == b"\n\n") {
            let event: Vec<_> = event_buffer.drain(..end + 2).collect();
            updates.send(Update::Online(true)).map_err(|e| e.to_string())?;
            if event.starts_with(b"data:") { let state = super::super::request(port, "GET", "/state", None)?; updates.send(Update::Snapshot(state)).map_err(|e| e.to_string())?; }
        }
    }
}



#[cfg(test)]
mod tests {
    use super::{follow, Update};
    use std::{io::{Read, Write}, net::TcpListener, thread};
    #[test]
    fn coalesces_ten_thousand_snapshots() {
        let (tx, rx) = super::channel();
        use super::super::{CapturePhase, CaptureUpdate};
        let (critical, events) = std::sync::mpsc::sync_channel(256);
        for n in 0..10_000 {
            if n == 5000 {
                critical.send(CaptureUpdate::Phase(CapturePhase::Idle, "Grabación detenida".into())).unwrap();
            }
            tx.send(Update::Snapshot(serde_json::json!({"level": n}))).unwrap();
        }
        assert!(matches!(events.try_recv(), Ok(CaptureUpdate::Phase(CapturePhase::Idle, _))));
        assert!(events.try_recv().is_err());
        tx.send(Update::Online(false)).unwrap();
        assert!(matches!(rx.try_recv(), Ok(Update::Online(false))));
        assert!(matches!(rx.try_recv(), Ok(Update::Snapshot(v)) if v["level"] == 9999));
        assert!(rx.try_recv().is_err());
        drop(rx);
        assert!(tx.send(Update::Online(true)).is_err());
    }
    #[test]
    fn loopback_chunked_events_refresh_and_reconnect() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            for _ in 0..2 {
                for index in 0..3 {
                    let (mut stream, peer) = listener.accept().unwrap();
                    assert!(peer.ip().is_loopback());
                    let mut buf = Vec::new(); let mut byte = [0; 1];
                    while !buf.ends_with(b"\r\n\r\n") { stream.read_exact(&mut byte).unwrap(); buf.push(byte[0]); }
                    let req = String::from_utf8_lossy(&buf);
                    assert!(req.contains(&format!("Host: localhost:{port}")));
                    if index == 1 {
                        assert!(req.starts_with("GET /events "));
                        stream.write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Type: text/event-stream\r\n\r\n3\r\ndat\r\n6\r\na: x\n\n\r\n0\r\n\r\n").unwrap();
                    } else {
                        assert!(req.starts_with("GET /state "));
                        stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 16\r\nConnection: close\r\n\r\n{\"context\":\"ok\"}").unwrap();
                    }
                }
            }
        });
        let (tx, rx) = super::channel();
        assert!(follow(port, &tx).is_err());
        assert!(follow(port, &tx).is_err());
        server.join().unwrap();
        let updates: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        assert_eq!(updates.iter().filter(|e| matches!(e, Update::Online(true))).count(), 1);
        assert_eq!(updates.iter().filter(|e| matches!(e, Update::Snapshot(v) if v["context"] == "ok")).count(), 1);
    }
}



