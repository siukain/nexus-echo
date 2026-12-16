
let copilotWasm;
window.copilotWasm = () => copilotWasm ??= (async () => {
  const [api, module] = await Promise.all([
    import('/copilot_web.js'),
    WebAssembly.compileStreaming(fetch('/copilot_web_bg.wasm'))
  ]);
  await api.default({module_or_path: module});
  if (document.readyState === 'loading') {
    await new Promise(resolve => document.addEventListener('DOMContentLoaded', resolve, {once:true}));
  }
  api.install_workspace();
  return {api};
})();
window.copilotWasm().catch(error => {
  console.error('No se pudo iniciar la interfaz Rust', error);
});
