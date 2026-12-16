//! JS bindings for `src/voice/meeting-review-policy.ts`: generated from the signatures in `port.rs`.

use napi_derive::napi;

pub mod js;
pub mod port;
pub mod wire;

#[allow(unused_imports)]
use serde_json::Value;

/// rusty_alloc: faster than the system allocator per call, and batches on all cores do
/// not serialize on it.
#[cfg(feature = "global-allocator")]
#[global_allocator]
static GLOBAL: rusty_alloc_api::RustyAlloc = rusty_alloc_api::RustyAlloc;

pub mod utf16;

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|s| (*s).to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unknown panic".into())
}

#[allow(dead_code)]
fn run<T>(f: impl FnOnce() -> Result<T, String>) -> napi::Result<T> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(result) => result.map_err(napi::Error::from_reason),
        Err(payload) => Err(napi::Error::from_reason(format!(
            "Rust panic: {}",
            panic_message(&*payload)
        ))),
    }
}

/// `reviewIsStale`.
#[napi(js_name = "reviewIsStale")]
pub fn review_is_stale(
    agenda: f64,
    transcript: f64,
    prior_agenda: f64,
    prior_transcript: f64,
) -> napi::Result<bool> {
    crate::run(move || {
        let out = port::review_is_stale(agenda, transcript, prior_agenda, prior_transcript)?;
        Ok(out)
    })
}

/// `cachedReviewIndex`.
#[napi(js_name = "cachedReviewIndex")]
pub fn cached_review_index(
    fingerprints: String,
    statuses: String,
    fingerprint: Vec<u16>,
) -> napi::Result<f64> {
    crate::run(move || {
        let fingerprints = crate::js::from_plain_json(&fingerprints)?;
        let statuses = crate::js::from_plain_json(&statuses)?;
        let out = port::cached_review_index(fingerprints, statuses, fingerprint)?;
        Ok(out)
    })
}

/// `spokenReviewIndex`.
#[napi(js_name = "spokenReviewIndex")]
pub fn spoken_review_index(statuses: String, stale: String) -> napi::Result<f64> {
    crate::run(move || {
        let statuses = crate::js::from_plain_json(&statuses)?;
        let stale = crate::js::from_plain_json(&stale)?;
        let out = port::spoken_review_index(statuses, stale)?;
        Ok(out)
    })
}

// ---- the binary wire ------------------------------------------------------------------------

type WireBuffers = (
    napi::bindgen_prelude::Uint8Array,
    napi::bindgen_prelude::Uint8Array,
    napi::bindgen_prelude::Uint32Array,
);

thread_local! {
    static WIRE: std::cell::RefCell<Option<WireBuffers>> = const { std::cell::RefCell::new(None) };
    static PENDING: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
    static SCRATCH: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Registers the argument, result and argument-length buffers `index.cjs` uses.
#[napi(js_name = "rustAnythingWireInit")]
pub fn rust_anything_wire_init(
    input: napi::bindgen_prelude::Uint8Array,
    output: napi::bindgen_prelude::Uint8Array,
    mut len: napi::bindgen_prelude::Uint32Array,
) {
    WIRE.with(|w| {
        let mut w = w.borrow_mut();
        if let Some((_, _, old)) = w.as_mut() {
            // SAFETY: the call is synchronous; JS does not touch `wLen` until it returns.
            let old = unsafe { old.as_mut() };
            if let Some(owner) = old.get_mut(1) {
                *owner = 0;
            }
        }
        // SAFETY: the call is synchronous; JS does not touch `wLen` until it returns.
        if let Some(owner) = unsafe { len.as_mut() }.get_mut(1) {
            *owner = 1;
        }
        *w = Some((input, output, len));
    });
}

/// Copies a result that did not fit into the (now larger) result buffer.
#[napi(js_name = "rustAnythingWireFlush")]
pub fn rust_anything_wire_flush() -> f64 {
    let bytes = PENDING.with(|p| std::mem::take(&mut *p.borrow_mut()));
    WIRE.with(|w| {
        let mut w = w.borrow_mut();
        let Some((_, output, _)) = w.as_mut() else {
            return -1.0;
        };
        // SAFETY: the call is synchronous; JS does not touch `output` until it returns.
        let out = unsafe { output.as_mut() };
        let n = bytes.len().min(out.len());
        out[..n].copy_from_slice(&bytes[..n]);
        n as f64
    })
}

/// Reads the argument bytes (`wLen[0]` of them), runs `f`, and writes its result; a negative
/// return is the size of a result that did not fit, kept for `rustAnythingWireFlush`.
fn wire_io(
    f: impl FnOnce(&mut wire::Reader, &mut wire::Writer) -> Result<(), String>,
) -> napi::Result<f64> {
    WIRE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let Some((input, output, len)) = guard.as_mut() else {
            return Err(napi::Error::from_reason(
                "Node-API: the wire buffers are not registered",
            ));
        };
        let len = (len.first().copied().unwrap_or(0) as usize).min(input.len());
        let mut w = wire::Writer(SCRATCH.with(|s| std::mem::take(&mut *s.borrow_mut())));
        w.0.clear();
        let result = run(|| f(&mut wire::Reader::new(&input[..len]), &mut w));
        let keep = |w: wire::Writer| SCRATCH.with(|s| *s.borrow_mut() = w.0);
        match result {
            // A result of another shape than the TS type: JS runs the call through JSON.
            Err(e) if e.reason.starts_with(wire::MISMATCH) => {
                keep(w);
                return Ok(f64::NAN);
            }
            Err(e) => {
                keep(w);
                let mut m = wire::Writer::default();
                m.string16(&e.reason);
                // SAFETY: the call is synchronous; JS does not touch `output` until it returns.
                let out = unsafe { output.as_mut() };
                if m.0.len() > out.len() {
                    return Err(e);
                }
                out[..m.0.len()].copy_from_slice(&m.0);
                return Ok(f64::INFINITY);
            }
            Ok(()) => {}
        }
        // SAFETY: the call is synchronous; JS does not touch `output` until it returns.
        let out = unsafe { output.as_mut() };
        let n = w.0.len();
        if n > out.len() {
            PENDING.with(|p| *p.borrow_mut() = w.0);
            return Ok(-(n as f64));
        }
        out[..n].copy_from_slice(&w.0);
        keep(w);
        Ok(n as f64)
    })
}

/// `reviewIsStale` over the binary wire.
#[napi(js_name = "reviewIsStaleWire")]
pub fn review_is_stale_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let agenda: f64 = r.f64()?;
        let transcript: f64 = r.f64()?;
        let prior_agenda: f64 = r.f64()?;
        let prior_transcript: f64 = r.f64()?;
        let out = &port::review_is_stale(agenda, transcript, prior_agenda, prior_transcript)?;
        w.bool(*out);
        Ok(())
    })
}

/// `cachedReviewIndex` over the binary wire.
#[napi(js_name = "cachedReviewIndexWire")]
pub fn cached_review_index_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let fingerprints: Vec<Vec<u16>> = r.list(|r| r.units())?;
        let statuses: Vec<Vec<u16>> = r.list(|r| r.units())?;
        let fingerprint: Vec<u16> = r.units()?;
        let out = &port::cached_review_index(fingerprints, statuses, fingerprint)?;
        w.f64(*out);
        Ok(())
    })
}

/// `spokenReviewIndex` over the binary wire.
#[napi(js_name = "spokenReviewIndexWire")]
pub fn spoken_review_index_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let statuses: Vec<Vec<u16>> = r.list(|r| r.units())?;
        let stale: Vec<bool> = r.list(|r| r.bool())?;
        let out = &port::spoken_review_index(statuses, stale)?;
        w.f64(*out);
        Ok(())
    })
}
