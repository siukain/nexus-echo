//! JS bindings for `src/voice/meeting-review-evidence.ts`: generated from the signatures in `port.rs`.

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

/// `identityEvidenceFailure`.
#[napi(js_name = "identityEvidenceFailure")]
pub fn identity_evidence_failure(
    agenda_ids: String,
    segment_ids: String,
    objective_ids: String,
) -> napi::Result<Option<String>> {
    crate::run(move || {
        let agenda_ids = crate::js::from_json(&agenda_ids)?;
        let segment_ids = crate::js::from_json(&segment_ids)?;
        let objective_ids = crate::js::from_json(&objective_ids)?;
        let out = port::identity_evidence_failure(agenda_ids, segment_ids, objective_ids)?;
        Ok(out)
    })
}

/// `requiredEvidenceMissing`.
#[napi(js_name = "requiredEvidenceMissing")]
pub fn required_evidence_missing(counts: Vec<f64>, required: String) -> napi::Result<bool> {
    crate::run(move || {
        let required = crate::js::from_json(&required)?;
        let out = port::required_evidence_missing(counts, required)?;
        Ok(out)
    })
}

/// `citationMatches`.
#[napi(js_name = "citationMatches")]
pub fn citation_matches(
    text: String,
    speaker: Vec<u16>,
    time: String,
    quote: Vec<u16>,
    expected_speaker: Vec<u16>,
    expected_time: String,
) -> napi::Result<bool> {
    crate::run(move || {
        let text = crate::js::from_json(&text)?;
        let time = crate::js::from_json(&time)?;
        let expected_time = crate::js::from_json(&expected_time)?;
        let out =
            port::citation_matches(text, speaker, time, quote, expected_speaker, expected_time)?;
        Ok(out)
    })
}

/// `resultEvidenceMissing`.
#[napi(js_name = "resultEvidenceMissing")]
pub fn result_evidence_missing(statuses: String, counts: Vec<f64>) -> napi::Result<bool> {
    crate::run(move || {
        let statuses = crate::js::from_json(&statuses)?;
        let out = port::result_evidence_missing(statuses, counts)?;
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

/// `identityEvidenceFailure` over the binary wire.
#[napi(js_name = "identityEvidenceFailureWire")]
pub fn identity_evidence_failure_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let agenda_ids: Vec<Vec<u16>> = r.list(|r| r.units())?;
        let segment_ids: Vec<Vec<u16>> = r.list(|r| r.units())?;
        let objective_ids: Vec<Vec<u16>> = r.list(|r| r.units())?;
        let out = &port::identity_evidence_failure(agenda_ids, segment_ids, objective_ids)?;
        match out {
            Some(x0) => {
                w.tag(1);
                w.string16(x0);
            }
            None => w.tag(2),
        }
        Ok(())
    })
}

/// `requiredEvidenceMissing` over the binary wire.
#[napi(js_name = "requiredEvidenceMissingWire")]
pub fn required_evidence_missing_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let counts: Vec<f64> = r.list(|r| r.f64())?;
        let required: Vec<bool> = r.list(|r| r.bool())?;
        let out = &port::required_evidence_missing(counts, required)?;
        w.bool(*out);
        Ok(())
    })
}

static S_CITATION_MATCHES_0: wire::Schema = wire::Schema::Dyn;
static S_CITATION_MATCHES_2: wire::Schema = wire::Schema::Dyn;
static S_CITATION_MATCHES_5: wire::Schema = wire::Schema::Dyn;

/// `citationMatches` over the binary wire.
#[napi(js_name = "citationMatchesWire")]
pub fn citation_matches_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let text: serde_json::Value = wire::read_value(r, &S_CITATION_MATCHES_0)?;
        let speaker: Vec<u16> = r.units()?;
        let time: serde_json::Value = wire::read_value(r, &S_CITATION_MATCHES_2)?;
        let quote: Vec<u16> = r.units()?;
        let expected_speaker: Vec<u16> = r.units()?;
        let expected_time: serde_json::Value = wire::read_value(r, &S_CITATION_MATCHES_5)?;
        let out =
            &port::citation_matches(text, speaker, time, quote, expected_speaker, expected_time)?;
        w.bool(*out);
        Ok(())
    })
}

/// `resultEvidenceMissing` over the binary wire.
#[napi(js_name = "resultEvidenceMissingWire")]
pub fn result_evidence_missing_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let statuses: Vec<Vec<u16>> = r.list(|r| r.units())?;
        let counts: Vec<f64> = r.list(|r| r.f64())?;
        let out = &port::result_evidence_missing(statuses, counts)?;
        w.bool(*out);
        Ok(())
    })
}
