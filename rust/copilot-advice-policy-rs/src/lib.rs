//! JS bindings for `src/voice/copilot-advice-policy.ts`: generated from the signatures in `port.rs`.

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

/// `contextEntryIndexes`.
#[napi(js_name = "contextEntryIndexes")]
pub fn context_entry_indexes(
    timestamps: Vec<f64>,
    cutoff: f64,
    unsummarized_after: f64,
) -> napi::Result<Vec<f64>> {
    crate::run(move || {
        let out = port::context_entry_indexes(timestamps, cutoff, unsummarized_after)?;
        Ok(out)
    })
}

/// `adviceContextPrefix`.
#[napi(js_name = "adviceContextPrefix")]
pub fn advice_context_prefix(
    context: Vec<u16>,
    coverage: Vec<u16>,
    previous_json: Vec<u16>,
    previous_tail: String,
    memory_json: Vec<u16>,
    support_json: Vec<u16>,
) -> napi::Result<napi::bindgen_prelude::Uint16Array> {
    crate::run(move || {
        let previous_tail = crate::js::from_plain_json(&previous_tail)?;
        let out = port::advice_context_prefix(
            context,
            coverage,
            previous_json,
            previous_tail,
            memory_json,
            support_json,
        )?;
        Ok(napi::bindgen_prelude::Uint16Array::new(out))
    })
}

/// `advicePrompt`.
#[napi(js_name = "advicePrompt")]
pub fn advice_prompt(
    prefix: Vec<u16>,
    context_text: Vec<u16>,
    question: Vec<u16>,
    manual: bool,
) -> napi::Result<napi::bindgen_prelude::Uint16Array> {
    crate::run(move || {
        let out = port::advice_prompt(prefix, context_text, question, manual)?;
        Ok(napi::bindgen_prelude::Uint16Array::new(out))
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

/// `contextEntryIndexes` over the binary wire.
#[napi(js_name = "contextEntryIndexesWire")]
pub fn context_entry_indexes_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let timestamps: Vec<f64> = r.list(|r| r.f64())?;
        let cutoff: f64 = r.f64()?;
        let unsummarized_after: f64 = r.f64()?;
        let out = &port::context_entry_indexes(timestamps, cutoff, unsummarized_after)?;
        w.tag(1);
        w.count(out.len());
        for x0 in out.iter() {
            w.f64(*x0);
        }
        Ok(())
    })
}

/// `adviceContextPrefix` over the binary wire.
#[napi(js_name = "adviceContextPrefixWire")]
pub fn advice_context_prefix_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let context: Vec<u16> = r.units()?;
        let coverage: Vec<u16> = r.units()?;
        let previous_json: Vec<u16> = r.units()?;
        let previous_tail: Vec<Vec<u16>> = r.list(|r| r.units())?;
        let memory_json: Vec<u16> = r.units()?;
        let support_json: Vec<u16> = r.units()?;
        let out = &port::advice_context_prefix(
            context,
            coverage,
            previous_json,
            previous_tail,
            memory_json,
            support_json,
        )?;
        w.units(out);
        Ok(())
    })
}

/// `advicePrompt` over the binary wire.
#[napi(js_name = "advicePromptWire")]
pub fn advice_prompt_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let prefix: Vec<u16> = r.units()?;
        let context_text: Vec<u16> = r.units()?;
        let question: Vec<u16> = r.units()?;
        let manual: bool = r.bool()?;
        let out = &port::advice_prompt(prefix, context_text, question, manual)?;
        w.units(out);
        Ok(())
    })
}
