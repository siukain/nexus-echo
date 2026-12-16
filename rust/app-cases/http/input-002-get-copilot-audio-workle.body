/* Runs on the audio rendering thread, independent from UI updates. */
class CopilotPCM extends AudioWorkletProcessor {
  constructor() {
    super();
    this.parts = []; this.length = 0;
    this.port.onmessage = ({ data }) => {
      if (data.flush) { this.flush(); this.port.postMessage({ flushed: data.flush }); }
    };
  }
  flush() {
    if (!this.length) return;
    const samples = new Float32Array(this.length);
    let offset = 0;
    for (const part of this.parts) { samples.set(part, offset); offset += part.length; }
    this.parts = []; this.length = 0;
    this.port.postMessage({ samples }, [samples.buffer]);
  }
  process(inputs) {
    const channel = inputs[0]?.[0];
    if (channel?.length) {
      this.parts.push(channel.slice()); this.length += channel.length;
      if (this.length >= 2048) this.flush();
    }
    return true;
  }
}
registerProcessor('copilot-pcm', CopilotPCM);
