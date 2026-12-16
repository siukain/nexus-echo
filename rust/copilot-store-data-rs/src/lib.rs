//! JS bindings for `src/voice/copilot-store-data.ts`: generated from the signatures in `port.rs`.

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

/// `mergeMemoryLists`.
#[napi(js_name = "mergeMemoryLists")]
pub fn merge_memory_lists(previous: String, current: String) -> napi::Result<String> {
    crate::run(move || {
        let previous = crate::js::from_json(&previous)?;
        let current = crate::js::from_json(&current)?;
        let out = port::merge_memory_lists(previous, current)?;
        crate::js::to_json(&out)
    })
}

/// `preferredMemorySummary`.
#[napi(js_name = "preferredMemorySummary")]
pub fn preferred_memory_summary(
    current: Vec<u16>,
    previous: Vec<u16>,
) -> napi::Result<napi::bindgen_prelude::Uint16Array> {
    crate::run(move || {
        let out = port::preferred_memory_summary(current, previous)?;
        Ok(napi::bindgen_prelude::Uint16Array::new(out))
    })
}

/// `archiveText`.
#[napi(js_name = "archiveText")]
pub fn archive_text(text: Vec<u16>) -> napi::Result<napi::bindgen_prelude::Uint16Array> {
    crate::run(move || {
        let out = port::archive_text(text)?;
        Ok(napi::bindgen_prelude::Uint16Array::new(out))
    })
}

/// `storedStringTail`.
#[napi(js_name = "storedStringTail")]
pub fn stored_string_tail(value: String) -> napi::Result<String> {
    crate::run(move || {
        let value = crate::js::from_json(&value)?;
        let out = port::stored_string_tail(value)?;
        crate::js::to_json(&out)
    })
}

/// `preservedProgressKeys`.
#[napi(js_name = "preservedProgressKeys")]
pub fn preserved_progress_keys(
    keys: String,
    ids: String,
    texts: String,
    prior_ids: String,
    prior_texts: String,
) -> napi::Result<String> {
    crate::run(move || {
        let keys = crate::js::from_json(&keys)?;
        let ids = crate::js::from_json(&ids)?;
        let texts = crate::js::from_json(&texts)?;
        let prior_ids = crate::js::from_json(&prior_ids)?;
        let prior_texts = crate::js::from_json(&prior_texts)?;
        let out = port::preserved_progress_keys(keys, ids, texts, prior_ids, prior_texts)?;
        crate::js::to_json(&out)
    })
}

/// `captureGapCoverage`.
#[napi(js_name = "captureGapCoverage")]
pub fn capture_gap_coverage(
    channels: String,
    starts: Vec<f64>,
    ends: Vec<f64>,
    reasons: String,
) -> napi::Result<napi::bindgen_prelude::Uint16Array> {
    crate::run(move || {
        let channels = crate::js::from_json(&channels)?;
        let reasons = crate::js::from_json(&reasons)?;
        let out = port::capture_gap_coverage(channels, starts, ends, reasons)?;
        Ok(napi::bindgen_prelude::Uint16Array::new(out))
    })
}

/// `validTranscriptEntry`.
#[napi(js_name = "validTranscriptEntry")]
pub fn valid_transcript_entry(
    speaker: String,
    text: String,
    timestamp: String,
) -> napi::Result<bool> {
    crate::run(move || {
        let speaker = crate::js::from_json(&speaker)?;
        let text = crate::js::from_json(&text)?;
        let timestamp = crate::js::from_json(&timestamp)?;
        let out = port::valid_transcript_entry(speaker, text, timestamp)?;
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

/// `mergeMemoryLists` over the binary wire.
#[napi(js_name = "mergeMemoryListsWire")]
pub fn merge_memory_lists_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let previous: Vec<Vec<u16>> = r.list(|r| r.units())?;
        let current: Vec<Vec<u16>> = r.list(|r| r.units())?;
        let out = &port::merge_memory_lists(previous, current)?;
        w.tag(1);
        w.count(out.len());
        for x0 in out.iter() {
            w.units(x0);
        }
        Ok(())
    })
}

/// `preferredMemorySummary` over the binary wire.
#[napi(js_name = "preferredMemorySummaryWire")]
pub fn preferred_memory_summary_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let current: Vec<u16> = r.units()?;
        let previous: Vec<u16> = r.units()?;
        let out = &port::preferred_memory_summary(current, previous)?;
        w.units(out);
        Ok(())
    })
}

/// `archiveText` over the binary wire.
#[napi(js_name = "archiveTextWire")]
pub fn archive_text_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let text: Vec<u16> = r.units()?;
        let out = &port::archive_text(text)?;
        w.units(out);
        Ok(())
    })
}

static S_STORED_STRING_TAIL_0: wire::Schema = wire::Schema::Dyn;
static S_STORED_STRING_TAIL_OUT: wire::Schema = wire::Schema::List(&wire::Schema::Str16);

/// `storedStringTail` over the binary wire.
#[napi(js_name = "storedStringTailWire")]
pub fn stored_string_tail_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let value: serde_json::Value = wire::read_value(r, &S_STORED_STRING_TAIL_0)?;
        let out = &port::stored_string_tail(value)?;
        wire::write_value(w, out, &S_STORED_STRING_TAIL_OUT)?;
        Ok(())
    })
}

/// `preservedProgressKeys` over the binary wire.
#[napi(js_name = "preservedProgressKeysWire")]
pub fn preserved_progress_keys_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let keys: Vec<Vec<u16>> = r.list(|r| r.units())?;
        let ids: Vec<Vec<u16>> = r.list(|r| r.units())?;
        let texts: Vec<Vec<u16>> = r.list(|r| r.units())?;
        let prior_ids: Vec<Vec<u16>> = r.list(|r| r.units())?;
        let prior_texts: Vec<Vec<u16>> = r.list(|r| r.units())?;
        let out = &port::preserved_progress_keys(keys, ids, texts, prior_ids, prior_texts)?;
        w.tag(1);
        w.count(out.len());
        for x0 in out.iter() {
            w.units(x0);
        }
        Ok(())
    })
}

/// `captureGapCoverage` over the binary wire.
#[napi(js_name = "captureGapCoverageWire")]
pub fn capture_gap_coverage_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let channels: Vec<Vec<u16>> = r.list(|r| r.units())?;
        let starts: Vec<f64> = r.list(|r| r.f64())?;
        let ends: Vec<f64> = r.list(|r| r.f64())?;
        let reasons: Vec<Vec<u16>> = r.list(|r| r.units())?;
        let out = &port::capture_gap_coverage(channels, starts, ends, reasons)?;
        w.units(out);
        Ok(())
    })
}

static S_VALID_TRANSCRIPT_ENTRY_0: wire::Schema = wire::Schema::Dyn;
static S_VALID_TRANSCRIPT_ENTRY_1: wire::Schema = wire::Schema::Dyn;
static S_VALID_TRANSCRIPT_ENTRY_2: wire::Schema = wire::Schema::Dyn;

/// `validTranscriptEntry` over the binary wire.
#[napi(js_name = "validTranscriptEntryWire")]
pub fn valid_transcript_entry_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let speaker: serde_json::Value = wire::read_value(r, &S_VALID_TRANSCRIPT_ENTRY_0)?;
        let text: serde_json::Value = wire::read_value(r, &S_VALID_TRANSCRIPT_ENTRY_1)?;
        let timestamp: serde_json::Value = wire::read_value(r, &S_VALID_TRANSCRIPT_ENTRY_2)?;
        let out = &port::valid_transcript_entry(speaker, text, timestamp)?;
        w.bool(*out);
        Ok(())
    })
}
