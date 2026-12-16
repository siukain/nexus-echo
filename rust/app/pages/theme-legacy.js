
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
