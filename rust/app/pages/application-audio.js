{
  const readiness = document.getElementById('cw-readiness');
  if (readiness && window.isSecureContext) {
    const group = document.createElement('div');
    const label = document.createElement('label');
    label.htmlFor = 'cw-application-source';
    label.textContent = 'Audio de la otra persona';
    const source = document.createElement('select');
    source.id = label.htmlFor;
    source.style.width = '100%';
    const refresh = document.createElement('button');
    refresh.type = 'button';
    refresh.textContent = 'Buscar Zoom y Discord';
    const feedback = document.createElement('p');
    feedback.setAttribute('role', 'status');
    feedback.className = 'cw-note';
    group.append(label, source, refresh, feedback);
    group.hidden = true;
    readiness.insertBefore(group, document.getElementById('cw-check'));
    const tabAudio = () => new Option('Audio de la pestaña o pantalla compartida', '');
    source.append(tabAudio());
    async function listApplications(){
      const chosen = source.value;
      refresh.disabled = true;
      try {
        const response = await fetch('/application-audio', {cache:'no-store'});
        if (!response.ok) return;
        const data = await response.json();
        if (!data.available) return;
        group.hidden = false;
        source.replaceChildren(tabAudio());
        const counts = new Map();
        for (const item of data.sources) counts.set(item.name, (counts.get(item.name)||0)+1);
        for (const item of data.sources) {
          const name = counts.get(item.name)>1 ? item.name+' · '+item.pid : item.name;
          source.add(new Option(name, JSON.stringify({pid:item.pid,started:item.started})));
        }
        if ([...source.options].some(option=>option.value===chosen)) source.value=chosen;
        else if (chosen) {
          const unavailable = new Option('Aplicación anterior desconectada', chosen);
          unavailable.disabled = true;
          source.add(unavailable);
          source.value = chosen;
        }
        feedback.textContent = data.sources.length
          ? 'Elige una aplicación para capturar solo su audio. La ventana compartida define el video.'
          : 'Abre Zoom o Discord y vuelve a buscar para capturar su audio por separado.';
      } catch {
        feedback.textContent='No se pudieron consultar las aplicaciones de audio.';
      } finally { refresh.disabled = false; }
    }
    refresh.onclick = listApplications;
    void listApplications();

    const displayFromBrowser = selectMeetingDisplay;
    const captureFromBrowser = startCallCapture;
    const stopChannel = stopCapture;
    const priorRecordingSources = window.copilotCapture.recordingSources;
    window.copilotCapture.recordingSources = () => {
      const sources = priorRecordingSources();
      if (callCapture.applicationAudio) sources.callAudioIsTab = true;
      return sources;
    };
    async function displayForApplication() {
      if (callCapture.displayStream?.getVideoTracks().some(track => track.readyState==='live'))
        return callCapture.displayStream;
      const display=await navigator.mediaDevices.getDisplayMedia({
        video:true, audio:false, selfBrowserSurface:'exclude'
      });
      callCapture.displayStream=display;
      callCapture.displaySurface=display.getVideoTracks()[0]?.getSettings().displaySurface;
      return display;
    }
    selectMeetingDisplay = () => source.value ? displayForApplication() : displayFromBrowser();
    window.copilotCapture.selectDisplay = selectMeetingDisplay;

    stopCapture = async cap => {
      const application = cap.applicationAudio;
      try { await stopChannel(cap); }
      finally {
        if (application && cap.applicationAudio===application){
          cap.applicationAudio=null;
          await application.close();
          source.disabled=false;
        }
      }
    };

    startCallCapture = async () => {
      if (!source.value) return captureFromBrowser();
      if (callCapture.ctx) return;
      const selected = source.selectedOptions[0];
      if (selected?.disabled) throw Error('Actualiza la lista y selecciona una aplicación disponible.');
      const selectedName = selected.textContent;
      const selection = source.value;
      const display = await displayForApplication();
      const bridge = new AudioContext();
      const destination = bridge.createMediaStreamDestination();
      const abort = new AbortController();
      let reader, closed=false;
      const application = {
        async close(){
          if (closed) return;
          closed=true;
          abort.abort();
          void reader?.cancel().catch(()=>{});
          destination.stream.getTracks().forEach(track=>track.stop());
          await bridge.close().catch(()=>{});
        }
      };
      const lost = () => {
        if (closed || callCapture.stopping || callCapture.applicationAudio!==application) return;
        errorEl.textContent='Se interrumpió el audio de '+selectedName+'. Pausa y reanuda para reconectar.';
        void recordGap({callId:activeCallId,chunkStartMs:Date.now(),speaker:'cliente'},
          'Se interrumpió la captura por aplicación; cobertura posterior no confirmada');
        destination.stream.getAudioTracks().forEach(track=>track.dispatchEvent(new Event('ended')));
        void stopCapture(callCapture).then(updateStatus).catch(error=>{errorEl.textContent=error.message;});
      };
      try {
        await bridge.resume();
        const response=await fetch('/application-audio',{
          method:'POST',headers:{'Content-Type':'application/json'},body:selection,signal:abort.signal
        });
        if (!response.ok || !response.body) {
          const body=await response.json().catch(()=>null);
          throw Error(body?.error || 'No se pudo abrir el audio de la aplicación.');
        }
        reader=response.body.getReader();
        callCapture.applicationAudio=application;
        await wireCapture(callCapture,destination.stream);
        source.disabled=true;
        display.getVideoTracks()[0]?.addEventListener('ended',lost,{once:true});
        if (!display.getVideoTracks().some(track=>track.readyState==='live')) lost();
        void (async()=>{
          let scheduled=0, carry=new Uint8Array(0);
          try {
            while (!closed) {
              const {value,done}=await reader.read();
              if (done) break;
              let input=value;
              if (carry.length) {
                input=new Uint8Array(carry.length+value.length);
                input.set(carry); input.set(value,carry.length);
              }
              const frames=Math.floor(input.length/4);
              carry=input.slice(frames*4);
              if (!frames) continue;
              const samples=bridge.createBuffer(1,frames,48000);
              const view=new DataView(input.buffer,input.byteOffset,frames*4);
              const channel=samples.getChannelData(0);
              for (let index=0;index<frames;index++) channel[index]=view.getFloat32(index*4,true);
              if (scheduled<bridge.currentTime) scheduled=bridge.currentTime+0.08;
              if (scheduled-bridge.currentTime>2) throw Error('El audio acumuló un retraso excesivo.');
              const packet=bridge.createBufferSource();
              packet.buffer=samples;
              packet.connect(destination);
              packet.onended=()=>packet.disconnect();
              packet.start(scheduled);
              scheduled+=samples.duration;
            }
          } catch { /* The active capture reports the gap below. */ }
          lost();
        })();
      }catch(error){
        callCapture.applicationAudio=null;
        await application.close();
        display.getTracks().forEach(track=>track.stop());
        callCapture.displayStream=null;
        source.disabled=false;
        throw error;
      }
    };
  }
}
