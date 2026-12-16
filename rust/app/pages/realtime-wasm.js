
class RealtimeCapture {
  constructor(...args) {
    this.args = args;
    this.cancelled = false;
  }
  get failed() { return this.capture?.failed; }
  async start(stream) {
    const {api} = await window.copilotWasm();
    if (this.cancelled) throw Error('Inicio de transcripción realtime cancelado.');
    this.capture ??= new api.RealtimeCapture(...this.args);
    await this.capture.start(stream);
    return this;
  }
  observe(samples, rate) { this.capture?.observe(samples, rate); }
  async stop() {
    this.cancelled = true;
    await this.capture?.stop();
  }
  async dispose() {
    this.cancelled = true;
    await this.capture?.dispose();
  }
}
