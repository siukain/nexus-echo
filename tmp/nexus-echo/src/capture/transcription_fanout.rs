//! Bounded, nonblocking fanout for an optional native transcription worker.
//! This module does not open devices, write audio to disk, or contact providers.
use std::sync::{Arc,atomic::{AtomicU64,Ordering},mpsc::{self,Receiver,SyncSender,TrySendError}};

const MAX_PACKETS:usize=6;
const MAX_PACKET_BYTES:usize=384_000; // two seconds of mono f32 at 48 kHz

#[derive(Debug)]
pub struct Packet { pub pcm_f32:Vec<u8>, pub capture_qpc_100ns:u64, pub discontinuity:bool }

#[derive(Clone)]
pub struct Sender { tx:SyncSender<Packet>, dropped:Arc<AtomicU64> }
pub struct Consumer { pub rx:Receiver<Packet>, dropped:Arc<AtomicU64> }

pub fn channel()->(Sender,Consumer) {
    let (tx,rx)=mpsc::sync_channel(MAX_PACKETS);let dropped=Arc::new(AtomicU64::new(0));
    (Sender{tx,dropped:dropped.clone()},Consumer{rx,dropped})
}

impl Sender {
    /// Never stalls recording. A full/closed queue is explicitly counted.
    pub fn offer(&self,pcm_f32:&[u8],capture_qpc_100ns:u64,discontinuity:bool)->Result<bool,&'static str> {
        if pcm_f32.is_empty()||pcm_f32.len()%4!=0||pcm_f32.len()>MAX_PACKET_BYTES {return Err("Paquete de audio inválido")}
        self.offer_owned(pcm_f32.to_vec(),capture_qpc_100ns,discontinuity)
    }
    fn offer_owned(&self,pcm_f32:Vec<u8>,capture_qpc_100ns:u64,discontinuity:bool)->Result<bool,&'static str> {
        let packet=Packet{pcm_f32,capture_qpc_100ns,discontinuity};
        match self.tx.try_send(packet) {
            Ok(())=>Ok(true),
            Err(TrySendError::Full(_))|Err(TrySendError::Disconnected(_))=>{self.dropped.fetch_add(1,Ordering::Relaxed);Ok(false)}
        }
    }
}
impl Consumer {
    pub fn take_dropped(&self)->u64 {self.dropped.swap(0,Ordering::Relaxed)}
}

/// Groups short WASAPI packets without holding up the recording thread. A gap
/// ends the current batch so timestamps never imply continuous audio across it.
pub struct Batcher { sender:Sender, data:Vec<u8>, first:u64, discontinuity:bool }
impl Batcher {
    pub fn new(sender:Sender)->Self {Self{sender,data:Vec::with_capacity(MAX_PACKET_BYTES),first:0,discontinuity:false}}
    pub fn push(&mut self,mut bytes:&[u8],timestamp:u64,discontinuity:bool)->Result<(),&'static str> {
        if bytes.len()%4!=0 {return Err("Paquete de audio inválido")}
        if discontinuity {self.flush()?;}
        let mut frames=0u64;
        while !bytes.is_empty() {
            if self.data.is_empty() {self.first=timestamp.saturating_add(frames.saturating_mul(10_000_000)/48_000);self.discontinuity=discontinuity&&frames==0;}
            let take=bytes.len().min(MAX_PACKET_BYTES-self.data.len());
            self.data.extend_from_slice(&bytes[..take]);bytes=&bytes[take..];frames+=(take/4) as u64;
            if self.data.len()==MAX_PACKET_BYTES {self.flush()?;}
        }
        Ok(())
    }
    pub fn flush(&mut self)->Result<(),&'static str> {
        if !self.data.is_empty() {let data=std::mem::take(&mut self.data);self.sender.offer_owned(data,self.first,self.discontinuity)?;}
        Ok(())
    }
}

#[cfg(test)] mod tests {
    use super::*;
    #[test] fn queue_is_bounded_and_overflow_reported_without_blocking() {
        let (tx,rx)=channel();for i in 0..MAX_PACKETS {assert!(tx.offer(&[0;8],i as u64,false).unwrap())}
        assert!(!tx.offer(&[0;8],24,true).unwrap());assert_eq!(rx.take_dropped(),1);assert_eq!(rx.take_dropped(),0);
        let first=rx.rx.try_recv().unwrap();assert_eq!(first.capture_qpc_100ns,0);assert_eq!(first.pcm_f32.len(),8);assert!(!first.discontinuity);
        assert!(tx.offer(&[0;3],0,false).is_err());assert!(tx.offer(&vec![0;MAX_PACKET_BYTES+4],0,false).is_err());
    }
    #[test] fn batches_and_splits_at_discontinuities() {
        let (tx,rx)=channel();let mut b=Batcher::new(tx);
        b.push(&vec![0;MAX_PACKET_BYTES-8],100,false).unwrap();
        b.push(&[0;16],20_000_000,false).unwrap();
        let first=rx.rx.try_recv().unwrap();assert_eq!(first.pcm_f32.len(),MAX_PACKET_BYTES);assert_eq!(first.capture_qpc_100ns,100);
        b.push(&[0;8],30_000_000,true).unwrap();
        let second=rx.rx.try_recv().unwrap();assert_eq!(second.pcm_f32.len(),8);assert!(!second.discontinuity);
        b.flush().unwrap();let third=rx.rx.try_recv().unwrap();assert_eq!(third.capture_qpc_100ns,30_000_000);assert!(third.discontinuity);
    }
}
