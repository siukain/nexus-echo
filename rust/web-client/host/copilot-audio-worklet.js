class CopilotPCM extends AudioWorkletProcessor {
  constructor(options) {
    super();
    this.wasm = new WebAssembly.Instance(options.processorOptions.module).exports;
    this.port.onmessage = ({ data }) => {
      if (!data.flush) return;
      this.transfer(this.wasm.pcm_flush());
      this.port.postMessage({ flushed: data.flush });
    };
  }

  process(inputs) {
    const channel = inputs[0]?.[0];
    if (channel?.length) {
      const offset = this.wasm.pcm_input(channel.length);
      new Float32Array(this.wasm.memory.buffer, offset, channel.length).set(channel);
      this.transfer(this.wasm.pcm_process());
    }
    return true;
  }

  transfer(length) {
    if (!length) return;
    const samples = new Float32Array(this.wasm.memory.buffer, this.wasm.pcm_output(), length).slice();
    this.port.postMessage({ samples }, [samples.buffer]);
  }
}

registerProcessor('copilot-pcm', CopilotPCM);
