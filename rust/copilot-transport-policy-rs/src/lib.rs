//! JS bindings for `src/voice/copilot-transport-policy.ts`: generated from the signatures in `port.rs`.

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

/// `loopbackAddress`.
#[napi(js_name = "loopbackAddress")]
pub fn loopback_address(address: Vec<u16>) -> napi::Result<bool> {
    crate::run(move || {
        let out = port::loopback_address(address)?;
        Ok(out)
    })
}

/// `originFactsAllowed`.
#[napi(js_name = "originFactsAllowed")]
pub fn origin_facts_allowed(
    host_matches: bool,
    is_get: bool,
    origin_present: bool,
    origin_matches: bool,
) -> napi::Result<bool> {
    crate::run(move || {
        let out = port::origin_facts_allowed(host_matches, is_get, origin_present, origin_matches)?;
        Ok(out)
    })
}

/// `finalTranscriptValid`.
#[napi(js_name = "finalTranscriptValid")]
pub fn final_transcript_valid(
    path: String,
    item_id: String,
    text: String,
    capture_start: String,
    capture_end: String,
    transcript_available: String,
) -> napi::Result<bool> {
    crate::run(move || {
        let path = crate::js::from_json(&path)?;
        let item_id = crate::js::from_json(&item_id)?;
        let text = crate::js::from_json(&text)?;
        let capture_start = crate::js::from_json(&capture_start)?;
        let capture_end = crate::js::from_json(&capture_end)?;
        let transcript_available = crate::js::from_json(&transcript_available)?;
        let out = port::final_transcript_valid(
            path,
            item_id,
            text,
            capture_start,
            capture_end,
            transcript_available,
        )?;
        Ok(out)
    })
}

/// `makeTranscriptionSession`.
#[napi(js_name = "makeTranscriptionSession")]
pub fn make_transcription_session() -> napi::Result<String> {
    crate::run(move || {
        let out = port::make_transcription_session()?;
        crate::js::to_json(&out)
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

/// `loopbackAddress` over the binary wire.
#[napi(js_name = "loopbackAddressWire")]
pub fn loopback_address_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let address: Vec<u16> = r.units()?;
        let out = &port::loopback_address(address)?;
        w.bool(*out);
        Ok(())
    })
}

/// `originFactsAllowed` over the binary wire.
#[napi(js_name = "originFactsAllowedWire")]
pub fn origin_facts_allowed_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let host_matches: bool = r.bool()?;
        let is_get: bool = r.bool()?;
        let origin_present: bool = r.bool()?;
        let origin_matches: bool = r.bool()?;
        let out =
            &port::origin_facts_allowed(host_matches, is_get, origin_present, origin_matches)?;
        w.bool(*out);
        Ok(())
    })
}

static S_FINAL_TRANSCRIPT_VALID_0: wire::Schema = wire::Schema::Dyn;
static S_FINAL_TRANSCRIPT_VALID_1: wire::Schema = wire::Schema::Dyn;
static S_FINAL_TRANSCRIPT_VALID_2: wire::Schema = wire::Schema::Dyn;
static S_FINAL_TRANSCRIPT_VALID_3: wire::Schema = wire::Schema::Dyn;
static S_FINAL_TRANSCRIPT_VALID_4: wire::Schema = wire::Schema::Dyn;
static S_FINAL_TRANSCRIPT_VALID_5: wire::Schema = wire::Schema::Dyn;

/// `finalTranscriptValid` over the binary wire.
#[napi(js_name = "finalTranscriptValidWire")]
pub fn final_transcript_valid_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let path: serde_json::Value = wire::read_value(r, &S_FINAL_TRANSCRIPT_VALID_0)?;
        let item_id: serde_json::Value = wire::read_value(r, &S_FINAL_TRANSCRIPT_VALID_1)?;
        let text: serde_json::Value = wire::read_value(r, &S_FINAL_TRANSCRIPT_VALID_2)?;
        let capture_start: serde_json::Value = wire::read_value(r, &S_FINAL_TRANSCRIPT_VALID_3)?;
        let capture_end: serde_json::Value = wire::read_value(r, &S_FINAL_TRANSCRIPT_VALID_4)?;
        let transcript_available: serde_json::Value =
            wire::read_value(r, &S_FINAL_TRANSCRIPT_VALID_5)?;
        let out = &port::final_transcript_valid(
            path,
            item_id,
            text,
            capture_start,
            capture_end,
            transcript_available,
        )?;
        w.bool(*out);
        Ok(())
    })
}

static S_MAKE_TRANSCRIPTION_SESSION_OUT: wire::Schema = wire::Schema::Dyn;

/// `makeTranscriptionSession` over the binary wire.
#[napi(js_name = "makeTranscriptionSessionWire")]
pub fn make_transcription_session_wire() -> napi::Result<f64> {
    wire_io(|_r, w| {
        let out = &port::make_transcription_session()?;
        wire::write_value(w, out, &S_MAKE_TRANSCRIPTION_SESSION_OUT)?;
        Ok(())
    })
}
