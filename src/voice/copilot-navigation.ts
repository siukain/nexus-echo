/** Navigation shared by the meeting workspace and settings. */
const entries = [
  [
    "meetings",
    "Reuniones",
    "/",
    "<rect x=\"4\" y=\"5\" width=\"16\" height=\"15\" rx=\"3\"/><path d=\"M8 3v4M16 3v4M4 10h16\"/>"
  ],
  [
    "pautas",
    "Pautas",
    "/?view=pautas",
    "<rect x=\"5\" y=\"3\" width=\"14\" height=\"18\" rx=\"2\"/><path d=\"M8 8h8M8 12h8M8 16h5\"/>"
  ],
  [
    "history",
    "Historial",
    "/?view=history",
    "<path d=\"M4 8V3M4 8h5M4 8a9 9 0 1 1-1 7M12 7v6l4 2\"/>"
  ],
  [
    "settings",
    "Ajustes",
    "/settings",
    "<circle cx=\"12\" cy=\"12\" r=\"4\"/><path d=\"M12 2v3M12 19v3M2 12h3M19 12h3M5 5l2 2M17 17l2 2M5 19l2-2M17 7l2-2\"/>"
  ]
];
export function navigation(active: string): string {
  return '<nav id="cw-nav" class="app-nav" aria-label="Principal"><strong><span class="app-mark" aria-hidden="true">M</span><span>Nexus Echo</span></strong>'
    + entries.map(([id,label,href,icon]) =>
      '<a id="cw-nav-'+id+'" href="'+href+'" aria-label="'+label+'"'+(id===active?' aria-current="page"':'')+'>'
      + '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" aria-hidden="true">'+icon+'</svg>'
      + '<span>'+label+'</span></a>').join('')+'</nav>';
}

export const navigationStyle = `<style>
.app-nav#cw-nav{box-sizing:border-box;position:sticky;top:0;align-self:start;min-width:0;height:100dvh;padding:24px 16px;display:flex;flex-direction:column;gap:8px;background:#fff;color:#29334a;border-right:1px solid #e3e9f2;text-align:left}
.app-nav#cw-nav strong{font:700 18px/1.25 system-ui,sans-serif;color:#16243b;margin:0 4px 24px;display:flex;gap:8px;align-items:center}
.app-nav#cw-nav a{display:flex;align-items:center;gap:10px;min-height:44px;margin:0;padding:9px 12px;border-radius:8px;text-decoration:none;color:#455570!important;background:transparent!important;font:500 15px/1.4 system-ui,sans-serif!important}
.app-nav#cw-nav a:hover,.app-nav#cw-nav a[aria-current=page]{color:#3431a4!important;background:#ececff!important}
.app-mark{display:grid;place-items:center;width:28px;height:28px;flex:0 0 28px;border-radius:9px;background:#4845c5;color:#fff;font-size:15px}
.app-nav#cw-nav svg{width:19px;height:19px;flex:none}
@media(max-width:900px){.app-nav#cw-nav{padding:18px 8px}.app-nav#cw-nav strong{flex-direction:column}.app-nav#cw-nav strong{font-size:12px;margin:0 0 12px;text-align:center}.app-nav#cw-nav a{justify-content:center;padding:8px;font-size:0!important}.app-nav#cw-nav svg{width:21px;height:21px}}
@media(max-width:520px){.app-nav#cw-nav{position:static;height:auto;flex-direction:row;align-items:center;padding:8px;gap:4px}.app-nav#cw-nav strong{margin:0 auto 0 0;text-align:left;flex-direction:row}.app-nav#cw-nav{border-right:0;border-bottom:1px solid #e3e9f2}.app-nav#cw-nav a{width:38px;min-height:38px}}
</style>`;

export function workspaceHeader(section: 'Reuniones' | 'Configuración' | 'Live Lab', returnLink = false): string {
  const action = returnLink ? '<a href="/">Volver a reuniones</a>' : '<a href="/settings">Ajustes</a>';
  return '<header class="settings-top"><span id="workspace-section">'+section+'</span><div class="workspace-actions"><button type="button" data-theme-toggle hidden>Tema: Sistema</button>'+action+'</div></header>';
}

/** Shared control feedback and panel styling for both entry points. */
export const dashboardStyle = `<style id="mc-dashboard-style">
#cw-workspace,.settings-workspace{
  --ink:#17243a;--muted:#53627b;--green:#4140ae;--line:#e0e6f0;
  --dash-accent:#4542be;--dash-hover:#f1f1ff;--dash-shadow:0 3px 12px #17243a08;
  color:var(--ink);font-family:system-ui,sans-serif;
}
body.mc-listener{font-family:system-ui,sans-serif!important;color:#17243a!important}
body.mc-listener .layout{background:#fff;border:1px solid #e0e6f0;border-radius:12px;padding:16px}
body.mc-listener button{font:inherit!important;color:#17243a!important;background:#fff!important;border:1px solid #bec9dc!important}
body.mc-listener,body:has(#cw-shell),body:has(.settings-workspace){background:#f3f5fa!important}
.workspace-frame{box-sizing:border-box;width:100%;max-width:1160px;min-width:0;margin:0 auto;padding:22px clamp(16px,3vw,44px) 48px}
.workspace-frame .workspace-title{font:700 clamp(25px,3vw,37px)/1.15 system-ui,sans-serif!important;letter-spacing:-.028em!important;margin:0 0 22px!important;color:var(--ink)!important}
.workspace-frame :is(.card,.cw-card){box-sizing:border-box;background:#fff;border:1px solid var(--line);border-radius:12px;padding:16px 22px;margin:0 0 16px;box-shadow:var(--dash-shadow)}
.workspace-frame :is(.card,.cw-card) h2{font:650 22px/1.3 system-ui,sans-serif!important;margin:0 0 8px}
@media(max-width:430px){.workspace-frame :is(.card,.cw-card){padding:14px}}

#cw-top,.settings-top{background:#fff;border:1px solid var(--line);border-radius:12px;padding:10px 14px;margin-bottom:20px;box-shadow:var(--dash-shadow)}
.settings-top{display:flex;align-items:center;justify-content:space-between;gap:10px;font-size:13px;color:var(--muted)}
.settings-top a{font-weight:650;text-decoration:none;color:var(--dash-accent)}
#cw-title,.settings-workspace h1{letter-spacing:-.028em!important;color:var(--ink)!important;margin-top:0}
#cw-workspace .cw-card,.settings-workspace .card,#cw-workspace #mr-report{
  border:1px solid var(--line);border-radius:12px;box-shadow:var(--dash-shadow);
}
#cw-workspace :is(button,select,input,textarea),.settings-workspace :is(button,select,input,textarea),.app-nav a{
  transition:background-color 150ms ease,border-color 150ms ease,box-shadow 150ms ease,transform 150ms ease,color 150ms ease;
}
@media(hover:hover){
  #cw-workspace button:not(:disabled):hover,.settings-workspace button:not(:disabled):hover{
    transform:translateY(-1px);box-shadow:0 4px 10px #2727601c;
  }
  #cw-workspace select:not(:disabled):hover,.settings-workspace select:not(:disabled):hover,
  .settings-workspace input[list]:hover{border-color:var(--dash-accent)!important;background-color:var(--dash-hover)!important}
}
#cw-workspace button:not(:disabled):active,.settings-workspace button:not(:disabled):active{transform:translateY(0) scale(.98);box-shadow:none}
#cw-workspace :is(button,select,input,textarea):focus-visible,.settings-workspace :is(button,select,input,textarea):focus-visible,.app-nav a:focus-visible{
  outline:2px solid #5753ca;outline-offset:2px;
}
#cw-workspace select:focus,.settings-workspace :is(select,input[list]):focus{box-shadow:0 0 0 3px #5956cc26}
#cw-workspace .cw-primary,.settings-workspace .primary{background:var(--dash-accent)!important;color:#fff!important;border-color:var(--dash-accent)!important}
#cw-readiness .cw-check-line{background:#f7f8fc;border:1px solid var(--line);border-radius:8px;margin:6px 0;padding:8px 10px}
#cw-workspace #cw-objectives-preview .cw-objective{background:#f9faff}
.settings-workspace :is(.provider-head,.row){min-height:50px}
.settings-workspace .provider-head button{min-width:104px}
.settings-workspace details[open] summary{color:var(--dash-accent)}
@media(max-width:520px){
  #cw-top{display:flex;flex-wrap:wrap}#cw-stepper{flex:1;justify-content:space-between}
  #cw-workspace,.settings-workspace{padding-top:12px}
}
@media(prefers-reduced-motion:reduce){
  #cw-workspace *, .settings-workspace *, .app-nav *{transition:none!important;animation:none!important;scroll-behavior:auto!important;transform:none!important}
}

.workspace-actions{display:flex;align-items:center;gap:12px;flex-wrap:wrap}
.workspace-actions button{font:inherit;padding:5px 9px;border:1px solid #b9c9dc;border-radius:7px;cursor:pointer}
html[data-theme=dark]{color-scheme:dark}
html[data-theme=light]{color-scheme:light}
html[data-theme=dark] body:is(:has(#cw-shell),:has(.settings-workspace),.mc-listener){background:#101827!important;color:#e5ebf5!important}
html[data-theme=dark] :is(#cw-workspace,.settings-workspace){--ink:#e5ebf5;--muted:#a9b7ce;--line:#37465d;--green:#b6b4ff;--dash-hover:#303a64}
html[data-theme=dark] .app-nav#cw-nav{background:#172235!important;border-color:#37465d}
html[data-theme=dark] .app-nav#cw-nav :is(strong,a){color:#e5ebf5!important}
html[data-theme=dark] .app-nav#cw-nav a:is(:hover,[aria-current]){background:#303a64!important}
html[data-theme=dark] :is(#cw-workspace,.settings-workspace) :is(.card,.cw-card,.settings-top,#mr-report,#cw-transcript details,#screen-recording-panel,#sidebar,#cw-toolbar){
 background:#19263a!important;color:#e5ebf5!important;border-color:#37465d!important;box-shadow:none
}
html[data-theme=dark] :is(#cw-workspace,.settings-workspace) :is(h1,h2,h3,h4,strong,button,input,select,textarea){color:#e5ebf5!important}
html[data-theme=dark] :is(#cw-workspace,.settings-workspace) :is(button,input,select,textarea,.cw-check-line,.cw-objective,.cw-empty,#cw-history-list button){
 background:#202e45!important;color:#e5ebf5!important;border-color:#37465d!important
}
html[data-theme=dark] :is(#cw-workspace,.settings-workspace) :is(.primary,.cw-primary,#clientLoadBtn){background:#4845b9!important;color:white!important}
html[data-theme=dark] :is(#cw-workspace,.settings-workspace) :is(a,summary){color:#b6b4ff!important}
html[data-theme=dark] :is(#cw-workspace,.settings-workspace) :is(.note,small,.hint,.cw-note,label){color:#a9b7ce!important}
html[data-theme=dark] .badge[data-state=ready]{color:#8de1ad}
html[data-theme=dark] .badge[data-state=down]{color:#ffafa8}
@media(prefers-reduced-motion:no-preference){
 html.theme-changing :is(body,.app-nav,.workspace-frame,.settings-workspace,.settings-top,#cw-workspace,.card,.cw-card,button,input,select,textarea){
 transition:background-color 220ms ease,color 220ms ease,border-color 220ms ease,box-shadow 220ms ease
 }
}
</style>`;

/** Theme preferences shared across pages on the same origin. */
export const wasmWorkspace = process.env.COPILOT_WASM_UI === '1';
export const wasmWorkspaceScript = `
let copilotWasm;
window.copilotWasm = () => copilotWasm ??= (async () => {
  const [api, module] = await Promise.all([
    import('/copilot_web.js'),
    WebAssembly.compileStreaming(fetch('/copilot_web_bg.wasm'))
  ]);
  await api.default({module_or_path: module});
  api.install_workspace();
  return {api};
})();
window.copilotWasm().catch(error => {
  console.error('No se pudo iniciar la interfaz Rust', error);
});
`;
export const themeControlsScript = wasmWorkspace ? wasmWorkspaceScript : `
(()=>{
  const modes=['system','light','dark'];
  const labels={system:'Sistema',light:'Claro',dark:'Oscuro'};
  const key='nexus-echo-theme';
  const system=window.matchMedia?.('(prefers-color-scheme: dark)');
  if(!system)return;
  const button=document.querySelector('[data-theme-toggle]');
  let preference='system', timer;
  try{const saved=localStorage.getItem(key);if(modes.includes(saved))preference=saved;}catch{}
  function apply(animate){
    const root=document.documentElement;
    if(animate){
      root.classList.add('theme-changing');
      clearTimeout(timer);
      timer=setTimeout(()=>root.classList.remove('theme-changing'),240);
    }
    root.dataset.theme=preference==='system'?(system.matches?'dark':'light'):preference;
    if(button){
      button.textContent='Tema: '+labels[preference];
      const next=modes[(modes.indexOf(preference)+1)%modes.length];
      button.setAttribute('aria-label','Tema: '+labels[preference]+'. Cambiar a '+labels[next]);
    }
  }
  if(button){
    button.hidden=false;
    button.onclick=()=>{
      preference=modes[(modes.indexOf(preference)+1)%modes.length];
      try{localStorage.setItem(key,preference);}catch{}
      apply(true);
    };
  }
  system.addEventListener('change',()=>{if(preference==='system')apply(true);});
  apply(false);
})();
`;
