use std::cell::RefCell;

use crate::audio::PcmAccumulator;

#[derive(Default)]
struct Worklet {
    pcm: PcmAccumulator,
    input: Vec<f32>,
    output: Vec<f32>,
}

thread_local! {
    static WORKLET: RefCell<Worklet> = RefCell::default();
}

#[unsafe(no_mangle)]
pub extern "C" fn pcm_input(len: usize) -> *mut f32 {
    WORKLET.with_borrow_mut(|state| {
        state.input.resize(len, 0.0);
        state.input.as_mut_ptr()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn pcm_process() -> usize {
    WORKLET.with_borrow_mut(|state| {
        state.output = state.pcm.process(&state.input);
        state.output.len()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn pcm_flush() -> usize {
    WORKLET.with_borrow_mut(|state| {
        state.output = state.pcm.flush();
        state.output.len()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn pcm_output() -> *const f32 {
    WORKLET.with_borrow(|state| state.output.as_ptr())
}
