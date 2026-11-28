/* ==========================================================================
   SIGV // Stage 3 — Contextual Right Inspector (LIVE STAGE <-> CONFIG DIFF)
   + Outer Live Desktop sigv-bar Synchronizer + Page-Scoped Zero-Poll Meters
   ========================================================================== */
(function () {
  'use strict';

  const S = window.SIGV_STATE;
  const CL = window.SIGV_CHROMA_LIVE;
  const esc = S.escapeHtml;

  let micTimer = null;
  let fftRaf = null;
  let fftLevels = new Float32Array(32);
  let fftPeaks = new Float32Array(32);
  let motionPulseTimer = null;

  function stopEphemeralSamplers() {
    if (micTimer) { clearInterval(micTimer); micTimer = null; }
    if (fftRaf) { cancelAnimationFrame(fftRaf); fftRaf = null; }
  }

  /* ---------------------------------------------------------------- Outer Live Desktop sigv-bar */
  function renderDeskBar() {
    const bar = document.getElementById('deskBar');
    if (!bar) return;
    const sf = S.state.surfaces;
    const edge = sf.barEdge;
    bar.dataset.edge = edge;

    const totalWs = sf.wsCount;
    const maxSlots = Math.min(sf.w4Slots, totalWs);
    const activeWs = 2;
    let wsHtml = '';
    for (let i = 1; i <= maxSlots; i++) {
      if (i === activeWs) {
        wsHtml += `<i class="cur">0${i}</i>`;
      } else {
        wsHtml += `<i class="tick ${i === 1 || i === 4 ? 'occ' : ''}"></i>`;
      }
    }
    if (totalWs > maxSlots) {
      wsHtml += `<span class="ws-more">+${totalWs - maxSlots}</span>`;
    }

    const now = new Date();
    const hh = String(now.getHours()).padStart(2, '0');
    const mm = String(now.getMinutes()).padStart(2, '0');
    const days = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];
    const dateStr = `${days[now.getDay()]} ${now.getDate()}`;

    const volMuted = S.state.audio.outMuted;
    const volVal = S.state.audio.outVol;
    const isOver = !volMuted && volVal > sf.osdOverdrive;
    const wifiOn = S.state.network.wifiEnabled;
    const dndOn = S.state.surfaces.inboxQuiet;

    const trayPins = [];
    if (sf.trayClash) trayPins.push(S.icon('proxy', 12));
    if (sf.trayTailscale) trayPins.push(S.icon('vpn', 12));
    if (sf.traySyncthing) trayPins.push(S.icon('sync', 12));
    const collapsedCnt = 8 - trayPins.length - (sf.trayFcitx ? 1 : 0);

    // Media capsule gets album chroma from W02 (Crimson Signal) if albumChroma enabled
    const albumWall = CL.WALLS[1] || CL.WALLS[0];
    const albumT = sf.mediaAlbumChroma ? CL.getTokens(albumWall, 0, S.state.appearance.pol) : null;
    const mediaStyle = albumT ? `style="--v:${albumT['sig-vivid']};--tx:${albumT['text-primary']};--tx3:${albumT['text-muted']};--hair:${albumT['border-hairline']}"` : '';

    bar.innerHTML = `
      <div class="bz bz-s">
        <div class="b-start on" title="Start Trigger (${sf.barDistro})">${S.distroMark(sf.barDistro)}</div>
        <div class="b-ws" title="W4 Sliding Vernier (${maxSlots}/${totalWs} WS)">${wsHtml}</div>
        <div class="b-focus ell">
          <span class="f-app">SIGV Settings</span>
          <span class="f-sep">·</span>
          <span class="f-ttl ell">${esc(S.PAGE_META[S.ui.page].title)}</span>
        </div>
      </div>
      <div class="bz bz-c">
        ${sf.mediaCapsule ? `
          <div class="b-media" ${mediaStyle} title="Per-Track Album Chroma Media Capsule">
            <span class="meq"><b style="height:4px"></b><b style="height:9px"></b><b style="height:6px"></b></span>
            <span class="mtr ell">Crimson Signal <span class="mar">— Halcyon Array</span></span>
            <span class="mpg"><b style="width:42%"></b></span>
          </div>` : ''}
      </div>
      <div class="bz bz-e">
        <div class="b-tray">
          ${sf.trayFcitx && S.state.input.fcitx5 ? `<span class="b-ime mono">${esc(S.state.input.imeDefault)}</span>` : ''}
          ${trayPins.map(ic => `<span style="color:var(--tx2)">${ic}</span>`).join('')}
          <span class="mono" style="font-size:10px;color:var(--tx3)">^ ${Math.max(1, collapsedCnt)}</span>
        </div>
        <div class="b-hw">
          <span style="${wifiOn ? '' : 'opacity:0.35'}">${S.icon('wifi', 13)}</span>
          <span class="${volMuted || isOver ? 'warn' : ''}">${S.icon(volMuted ? 'mute' : 'vol', 13)}<span class="lbl-t num">${volMuted ? 'MUTE' : volVal + '%'}</span></span>
          <span>${S.icon('bat', 13)}<span class="lbl-t num">82%</span></span>
        </div>
        <div class="b-clk">
          <span class="ct num">${hh}:${mm}</span>
          <span class="cd mono">${dateStr}</span>
          <span class="reg sm ${dndOn ? 'ter' : ''}" title="${dndOn ? 'Quiet Hours Active' : 'Unread Signals'}"></span>
        </div>
      </div>`;
  }

  /* ---------------------------------------------------------------- Syntax Colorizer for CONFIG DIFF */
  function highlightLine(text, lang) {
    const safe = esc(text);
    if (/^\s*(#|\/\/)/.test(text)) {
      return `<span class="tok-cmt">${safe}</span>`;
    }
    if (lang === 'toml') {
      if (/^\s*\[/.test(text)) return `<span class="tok-sec">${safe}</span>`;
      const eq = text.indexOf('=');
      if (eq > 0) {
        const k = esc(text.slice(0, eq));
        const v = esc(text.slice(eq + 1));
        return `<span class="tok-key">${k}</span>=<span class="tok-val">${v}</span>`;
      }
      return safe;
    }
    // KDL
    if (/^\s*(output|input|binds|layer-rule|keyboard|touchpad|background-effect)\b/.test(text)) {
      return `<span class="tok-sec">${safe}</span>`;
    }
    return safe.replace(/(&quot;[^&]*&quot;)/g, '<span class="tok-val">$1</span>');
  }

  function renderConfigDiff(pageId) {
    const diff = S.computeConfigDiff(pageId);
    const linesHtml = diff.lines.map(l => `
      <div class="diff-line ${l.changed ? 'changed' : ''}">
        <span class="diff-ln">${l.num}</span>
        <span class="diff-mark">${l.changed ? '+' : ''}</span>
        <span class="diff-txt">${highlightLine(l.text, diff.lang)}</span>
      </div>`).join('');

    return `
      <div class="diff-head-bar">
        <div style="min-width:0">
          <div class="diff-path ell">${esc(diff.path)}</div>
          <div class="diff-status">${diff.diffCount ? `HOT-RELOAD APPLIED · ${diff.diffCount} CHANGED LINES` : 'SYNCED WITH DEFAULTS · 0 DIFFS'}</div>
        </div>
        <button class="btn0 sm" type="button" data-act="copy-diff">${S.icon('copy', 12)} Copy</button>
      </div>
      <div class="diff-code">${linesHtml}</div>
      <div class="mono diff-foot-note">
        ■ Bidirectional contract: every switch &amp; 42px fader maps directly to a concrete ${diff.lang.toUpperCase()} key above. Modified lines illuminate with a 2px sig-vivid blade.
      </div>`;
  }

  /* ---------------------------------------------------------------- Contextual LIVE STAGE Renderers */
  function activeWallUrl() {
    const w = CL.WALLS[S.state.appearance.wallIdx] || CL.WALLS[0];
    return w.path;
  }

  function renderStageAppearance() {
    const w = CL.WALLS[S.state.appearance.wallIdx] || CL.WALLS[0];
    const T = window.SIGV_APP.getCurrentTokens();
    const c = T.contrast || {};
    const vol = S.state.audio.outVol;
    const isOver = vol > S.state.surfaces.osdOverdrive;

    return `
      <div class="insp-sec-hd"><span>1:1 LIVE SURFACE STAGE</span><span>${esc(w.id)} · ${S.state.appearance.mat.toUpperCase()}</span></div>
      <div class="stage-canvas" style="background-image:url('${w.path}')">
        <div class="stage-sf st-ntf">
          <div class="st-ntf-top"><span><span class="reg sm" style="margin-right:5px"></span>SIGV CHROMA</span><span>NOW</span></div>
          <div class="st-ntf-title">${esc(S.wallLabel(w))} · ${CL.SCHEME_NAMES[S.state.appearance.schemeIdx]}</div>
          <div class="st-ntf-body">Worst-case blurred backdrop contrast locked at ${c.text || '13.5'}:1 AAA.</div>
          <div class="st-ntf-bar"><b style="width:68%"></b></div>
        </div>
        <div class="stage-sf st-osd ${isOver ? 'over' : ''}">
          <div class="st-osd-l">${S.icon('vol', 14)}<span>Speakers</span></div>
          <div class="st-osd-trk"><div class="st-osd-fill" style="width:${vol}%"></div></div>
          <div class="st-osd-v num">${vol}%</div>
        </div>
      </div>

      <div class="insp-sec-hd"><span>WCAG WORST-CASE BLUR AUDIT</span><span>${S.state.appearance.pol.toUpperCase()} · α ${S.state.appearance.mat === 'blur' ? T['alpha-blur'] : T['alpha-matte']}</span></div>
      <div class="wcag-grid">
        <div class="wcag-cell"><span class="wcag-k">Text Primary</span><span class="wcag-v pass">${c.text}:1</span></div>
        <div class="wcag-cell"><span class="wcag-k">Secondary</span><span class="wcag-v">${c.secondary}:1</span></div>
        <div class="wcag-cell"><span class="wcag-k">Muted</span><span class="wcag-v">${c.muted}:1</span></div>
        <div class="wcag-cell"><span class="wcag-k">sig-vivid</span><span class="wcag-v pass">${c.vivid}:1</span></div>
        <div class="wcag-cell"><span class="wcag-k">sig-tertiary</span><span class="wcag-v">${c.tertiary}:1</span></div>
        <div class="wcag-cell"><span class="wcag-k">on-vivid</span><span class="wcag-v">${c.onVivid}:1</span></div>
      </div>

      <div class="kv-table">
        <div class="kv-row"><span class="kv-k">WALLPAPER LUM (Y)</span><span class="kv-v">${Number(w.meanY).toFixed(3)}</span></div>
        <div class="kv-row"><span class="kv-k">BLUR RADIUS</span><span class="kv-v">${S.state.appearance.mat === 'blur' ? S.state.appearance.blurRadius + ' px' : '0 px (Matte)'}</span></div>
        <div class="kv-row"><span class="kv-k">OUTLINE STROKE</span><span class="kv-v">${S.state.appearance.stroke === 'on' ? '1px --outline' : '0px Frameless'}</span></div>
        <div class="kv-row"><span class="kv-k">BORDER RADIUS</span><span class="kv-v" style="color:var(--v)">0px LOCKED</span></div>
      </div>`;
  }

  function renderStageSurfaces() {
    const sub = S.ui.subTab.surfaces || 'bar';
    const sf = S.state.surfaces;
    const wp = activeWallUrl();

    if (sub === 'bar') {
      return `
        <div class="insp-sec-hd"><span>LIVE PREVIEW · SIGV-BAR &amp; TRAY</span><span>${sf.barEdge.toUpperCase()}</span></div>
        <div class="stage-canvas" style="background-image:url('${wp}');min-height:210px;justify-content:flex-end">
          <div class="stage-sf" style="align-self:flex-end;height:36px;padding:0 10px;display:flex;align-items:center;gap:10px;margin-bottom:4px">
            <span class="mono" style="font-size:9px;color:var(--tx3)">T2 TRAY</span>
            ${sf.trayClash ? S.icon('proxy', 13) : ''}
            ${sf.trayTailscale ? S.icon('vpn', 13) : ''}
            ${sf.traySyncthing ? S.icon('sync', 13) : ''}
            ${S.icon('audio', 13)}
          </div>
          <div class="stage-sf" style="height:34px;display:flex;align-items:center;justify-content:space-between;padding:0 10px;font-size:11px">
            <div style="display:flex;align-items:center;gap:8px">
              <span style="padding:4px 7px;background:${sf.barStartStyle === 'solid' ? 'var(--v)' : 'var(--tint)'};color:${sf.barStartStyle === 'solid' ? 'var(--onv)' : 'var(--v)'}">${S.distroMark(sf.barDistro)}</span>
              <span class="mono" style="border-left:2px solid var(--v);padding-left:5px;font-weight:600">02</span>
              <span class="mono" style="font-size:9.5px;color:var(--tx3)">${sf.w4Slots}/${sf.wsCount} WS</span>
            </div>
            ${sf.mediaCapsule ? '<span class="mono" style="font-size:10px;color:var(--v)">▌ Crimson</span>' : ''}
            <div style="display:flex;align-items:center;gap:7px" class="mono">
              ${sf.trayFcitx ? `<span style="background:var(--elev-sub);padding:1px 4px;font-size:9.5px">${esc(S.state.input.imeDefault)}</span>` : ''}
              <span>${S.state.audio.outVol}%</span>
              <span>82%</span>
            </div>
          </div>
        </div>
        <div class="mono" style="font-size:10px;color:var(--tx3);line-height:1.45">Outer simulated desktop bar below also updates live when you switch edge (Bottom / Top / Left 48px) or distro mark.</div>`;
    }

    if (sub === 'control') {
      const enabledMods = sf.ctrlModules.filter(m => m.enabled);
      const renderMiniMod = id => {
        if (id === 'conn') {
          return `<div class="st-ctrl-row" style="grid-template-columns:1.5fr 1fr">
            <div class="st-ctrl-tile on"><span>${esc(S.state.network.activeSsid || 'Wi-Fi')}</span><span class="mono" style="font-size:9px">5G</span></div>
            <div class="st-ctrl-tile on"><span>Bluetooth</span></div>
          </div>`;
        }
        if (id === 'quick') {
          return `<div class="st-ctrl-row" style="grid-template-columns:repeat(4,1fr)">
            <div class="st-ctrl-tile on" style="justify-content:center">Bal</div>
            <div class="st-ctrl-tile ${S.state.displays.nightLight ? 'on' : ''}" style="justify-content:center">Night</div>
            <div class="st-ctrl-tile ${sf.inboxQuiet ? 'on' : ''}" style="justify-content:center">Quiet</div>
            <div class="st-ctrl-tile" style="justify-content:center">Mic</div>
          </div>`;
        }
        if (id === 'faders') {
          const isOver = S.state.audio.outVol > sf.osdOverdrive;
          return `<div class="st-osd ${isOver ? 'over' : ''}" style="height:30px;border:1px solid var(--hair-soft)">
            <span class="st-osd-l" style="font-size:10px;padding:0 8px">Speakers</span>
            <div class="st-osd-trk"><div class="st-osd-fill" style="width:${S.state.audio.outVol}%"></div></div>
            <span class="st-osd-v num" style="font-size:13px;padding:0 7px">${S.state.audio.outVol}%</span>
          </div>`;
        }
        if (id === 'perf') {
          const cpuSamples = [14,18,22,19,28,46,62,48,34,26,20,16,24,38,54,78,64,42,30,22,18,24,20,18];
          const cpuBars = cpuSamples.map(v => {
            const cls = v >= 70 ? 'hi' : v >= 35 ? 'mid' : '';
            return `<i class="${cls}" style="height:${Math.max(3, Math.round((v / 100) * 19))}px"></i>`;
          }).join('');
          const ramCells = Array.from({ length: 24 }, (_, i) => {
            const cls = i < 7 ? 'used' : i < 13 ? 'cache' : '';
            return `<i class="${cls}"></i>`;
          }).join('');
          return `<div class="st-perf-grid">
            <div class="st-perf-box">
              <div class="st-perf-top"><span>CPU · 41°C</span><b>18%</b></div>
              <div class="st-cpu-bars">${cpuBars}</div>
            </div>
            <div class="st-perf-box">
              <div class="st-perf-top"><span>MEM · 32G</span><b>6.4G</b></div>
              <div class="st-ram-cells">${ramCells}</div>
            </div>
          </div>`;
        }
        if (id === 'chroma') {
          const T = window.SIGV_APP.getCurrentTokens();
          const sw = [T['sig-vivid'], T['sig-soft'], T['sig-secondary'], T['sig-tertiary'], T['surface-base'], T['surface-elevated']];
          return `<div style="display:flex;align-items:center;justify-content:space-between;padding-top:3px">
            <div style="display:flex;border:1px solid var(--hair)">${sw.map(c => `<span style="width:12px;height:10px;background:${c}"></span>`).join('')}</div>
            <span class="mono" style="font-size:9px;color:var(--tx3)">${S.state.appearance.pol.toUpperCase()} · ${S.state.appearance.mat.toUpperCase()}</span>
          </div>`;
        }
        return '';
      };
      return `
        <div class="insp-sec-hd"><span>1:1 LIVE PREVIEW · CONTROL C2</span><span>${enabledMods.length} / 5 MODULES</span></div>
        <div class="stage-canvas" style="background-image:url('${wp}')">
          <div class="stage-sf st-ctrl">
            <div class="st-ctrl-hd"><h4>Controls</h4><span class="mono" style="font-size:9.5px;color:var(--tx3)">82% · ${sf.ctrlZeroPoll ? 'ZERO-POLL' : sf.ctrlPollMs + 'MS'}</span></div>
            ${enabledMods.map(m => renderMiniMod(m.id)).join('')}
          </div>
        </div>`;
    }

    if (sub === 'inbox') {
      const tempVal = sf.inboxTempUnit === 'F' ? '55°' : '13°';
      const isMonth = sf.inboxCalView === 'month';
      const slotMap = {
        agenda: '■ 14:00 Niri sync · 19:30 Rust study',
        pomodoro: '■ FOCUS 24:10 · 2/4 SESSIONS',
        lunar: '■ 农历十月十九 · 小雪后六日',
        todo: '■ [ ] Ship sigv-settings v1.0',
      };
      return `
        <div class="insp-sec-hd"><span>1:1 LIVE PREVIEW · SIGV-INBOX</span><span>${sf.inboxCalView.toUpperCase()}</span></div>
        <div class="stage-canvas" style="background-image:url('${wp}')">
          <div class="stage-sf st-inbox">
            <div class="st-inb-top">
              <div><div class="st-inb-clk num">13:52</div><div class="mono" style="font-size:9.5px;color:var(--tx3)">Saturday Nov 28</div></div>
              ${sf.inboxWeather !== 'disabled' ? `<div style="text-align:right"><div style="font-size:22px;font-weight:200">${tempVal}</div><div class="mono" style="font-size:9px;color:var(--tx3)">${esc(sf.inboxWeather)}</div></div>` : '<span class="tag0">WEATHER OFF</span>'}
            </div>
            <div class="st-inb-cal">
              <div style="display:flex;justify-content:space-between" class="mono"><span style="font-size:9.5px">November 2026</span><span style="font-size:9px;color:var(--v)">${isMonth ? 'FULL MONTH' : 'WEEK STRIP'}</span></div>
              <div class="st-cal-grid">
                ${(isMonth ? [23,24,25,26,27,28,29, 30,1,2,3,4,5,6, 7,8,9,10,11,12,13] : [23,24,25,26,27,28,29])
                  .map(d => `<span class="${d === 28 ? 'today' : ''}">${d}</span>`).join('')}
              </div>
              <div class="mono" style="font-size:9.5px;color:var(--tx2);margin-top:6px;padding-top:5px;border-top:1px solid var(--hair-soft)">${slotMap[sf.inboxSlot] || slotMap.agenda}</div>
            </div>
            <div style="padding:8px 12px;font-size:10.5px;color:var(--tx2);display:flex;justify-content:space-between">
              <span>Notifications</span>
              <span class="mono" style="font-size:9.5px;color:${sf.inboxQuiet ? 'var(--ter)' : 'var(--tx3)'}">${sf.inboxQuiet ? 'QUIET HOURS ON' : '3 UNREAD'}</span>
            </div>
          </div>
        </div>`;
    }

    if (sub === 'media') {
      const albumWall = CL.WALLS[1] || CL.WALLS[0];
      const albumT = sf.mediaAlbumChroma ? CL.getTokens(albumWall, 0, S.state.appearance.pol) : window.SIGV_APP.getCurrentTokens();
      const styleVars = `--v:${albumT['sig-vivid']};--vfill:${CL.rgba(albumT['sig-vivid'], 0.28)};--tx:${albumT['text-primary']};--tx2:${albumT['text-secondary']};--tx3:${albumT['text-muted']};--base-a:${CL.rgba(albumT['surface-base'], S.state.appearance.mat === 'blur' ? albumT['alpha-blur'] : albumT['alpha-matte'])};`;
      const overDemo = S.state.audio.outVol > sf.osdOverdrive;
      return `
        <div class="insp-sec-hd">
          <span>1:1 LIVE PREVIEW · MEDIA M1 + OSD</span>
          <button class="btn0 sm ${S.ui.mediaPreviewPlaying ? 'pri' : ''}" type="button" data-act="toggle-media-fft" ${!sf.mediaFft ? 'disabled' : ''}>
            ${S.ui.mediaPreviewPlaying ? 'Pause FFT' : 'Play FFT'}
          </button>
        </div>
        <div class="stage-canvas" style="background-image:url('${wp}')">
          <div class="stage-sf st-media" style="${styleVars}">
            <div class="st-med-art" style="background-image:url('${albumWall.thumb || albumWall.path}')">
              <span class="tag0" style="background:rgba(0,0,0,0.72);color:#fff">■ SPOTIFY</span>
              <span class="tag0" style="background:rgba(0,0,0,0.72);color:#fff">${sf.mediaAlbumChroma ? 'ALBUM CHROMA' : 'GLOBAL CHROMA'}</span>
            </div>
            <div class="st-med-body">
              <div>
                <div style="font-size:18px;font-weight:200;color:var(--tx)">Crimson Signal</div>
                <div class="mono" style="font-size:9.5px;color:var(--tx3)">Halcyon Array · Redline 2026</div>
              </div>
              ${sf.mediaFft ? `
                <div class="st-fft" id="stageFftBars">
                  ${Array.from({ length: 32 }, () => '<div class="st-fft-col"><div class="st-fft-bar" style="height:2px"></div><div class="st-fft-cap" style="bottom:0px"></div></div>').join('')}
                </div>` : '<div class="mono" style="font-size:9.5px;color:var(--tx3);padding:6px 0">32-BAND FFT DISABLED · 0.0% GPU</div>'}
              <div class="st-seek"><b style="width:42%"></b></div>
              <div style="display:flex;justify-content:space-between" class="mono"><span style="font-size:9px;color:var(--tx3)">01:42</span><span style="font-size:9px;color:var(--tx3)">04:18</span></div>
            </div>
          </div>
          <div class="stage-sf st-osd ${overDemo ? 'over' : ''}" style="height:34px">
            <span class="st-osd-l" style="font-size:10px;padding:0 8px">OSD &gt;${sf.osdOverdrive}%</span>
            <div class="st-osd-trk"><div class="st-osd-fill" style="width:${S.state.audio.outVol}%"></div></div>
            <span class="st-osd-v num" style="font-size:14px">${S.state.audio.outVol}%</span>
          </div>
        </div>`;
    }

    // Launcher & Notify
    const pinNames = [
      ['pinGhostty', 'Ghostty'], ['pinHelix', 'Helix'], ['pinZen', 'Zen'],
      ['pinFiles', 'Files'], ['pinObsidian', 'Obsidian'], ['pinSpotify', 'Spotify'],
    ].filter(([k]) => sf[k]).map(([, n]) => n).slice(0, 4);

    return `
      <div class="insp-sec-hd"><span>1:1 LIVE PREVIEW · LAUNCHER &amp; NOTIFY</span><span>${sf.launcherWidth}PX</span></div>
      <div class="stage-canvas" style="background-image:url('${wp}')">
        <div class="stage-sf" style="padding:10px">
          <div style="display:flex;gap:12px;font-size:10px;border-bottom:1px solid var(--hair-soft);padding-bottom:6px;margin-bottom:7px" class="mono">
            <span style="color:var(--tx);border-bottom:2px solid var(--v);padding-bottom:4px">Apps</span>
            <span style="color:var(--tx3)">Commands</span>
            <span style="color:var(--tx3)">Calc</span>
          </div>
          <div style="font-size:14px;font-weight:200;color:var(--tx3);margin-bottom:8px">Search apps, &gt;niri, =calc…</div>
          <div style="display:grid;grid-template-columns:repeat(2,1fr);gap:4px">
            ${pinNames.map(n => `<div style="padding:6px 8px;background:var(--elev-sub);font-size:10.5px;border-left:2px solid var(--v)">${n}</div>`).join('')}
          </div>
        </div>
        <div class="stage-sf st-ntf">
          <div class="st-ntf-top"><span><span class="reg sm" style="margin-right:5px"></span>STACK MAX ${sf.notifyMax}</span><span>${(sf.notifyTimeout / 1000).toFixed(1)}S</span></div>
          <div class="st-ntf-title">Cargo release finished</div>
          <div class="st-ntf-body">Hover pause: ${sf.notifyHoverPause ? 'Enabled' : 'Disabled'}.</div>
          <div class="st-ntf-bar"><b style="width:55%"></b></div>
        </div>
      </div>`;
  }

  function renderStageWidgets() {
    const wp = activeWallUrl();
    const active = S.state.widgets.standalone.filter(w => w.enabled);
    return `
      <div class="insp-sec-hd"><span>DESKTOP WIDGET LAYER PREVIEW</span><span>${active.length} MOUNTED</span></div>
      <div class="stage-canvas" style="background-image:url('${wp}');min-height:260px">
        ${active.length ? active.map(w => `
          <div class="stage-sf" style="padding:9px 11px;${w.frameless ? 'background:rgba(0,0,0,0.28);border:0 !important;' : ''}">
            <div style="display:flex;justify-content:space-between;align-items:center" class="mono">
              <span style="font-size:9.5px;color:var(--v)">■ ${esc(w.ns)}</span>
              <span style="font-size:9px;color:var(--tx3)">${esc(w.layer)} · ${w.zeroIdle ? '0% OCCLUDED' : 'ALWAYS'}</span>
            </div>
            <div style="margin-top:4px;font-size:${w.id === 'clock' ? '22px' : '12px'};font-weight:${w.id === 'clock' ? '200' : '500'}">
              ${w.id === 'clock' ? '13:52 · 13° Clear' :
                w.id === 'telemetry' ? 'CPU 18% · RAM 6.4/32G · 41°C' :
                w.id === 'pomodoro' ? '24:10 · Deep Work Block' :
                w.id === 'lyrics' ? '♪ Signal cutting across midnight glass…' :
                'main · 0 warnings · 3 tests pass'}
            </div>
          </div>`).join('') : '<div class="stage-sf" style="padding:16px;text-align:center" class="mono">No standalone widgets enabled · 0.0% GPU</div>'}
      </div>
      <div class="kv-table">
        <div class="kv-row"><span class="kv-k">PANEL SLOTS ACTIVE</span><span class="kv-v">${[S.state.widgets.slotTailscale, S.state.widgets.slotRecorder, S.state.widgets.slotGpuCap].filter(Boolean).length} Control · 1 Inbox</span></div>
        <div class="kv-row"><span class="kv-k">PYTHON HELPER BRIDGE</span><span class="kv-v">Event-Driven Unix Socket</span></div>
        <div class="kv-row"><span class="kv-k">OCCLUSION WATCHDOG</span><span class="kv-v" style="color:var(--v)">ACTIVE · 0 WAKEUPS/S</span></div>
      </div>`;
  }

  function renderStageMotion() {
    const wp = activeWallUrl();
    const m = S.state.motion;
    const isOut = S.ui.motionPreviewOut;
    return `
      <div class="insp-sec-hd">
        <span>LIVE MOTION STAGE</span>
        <span id="motionStageStatus" style="color:var(--v)">IDLE · 0.0% GPU · 0 WAKEUPS/S</span>
      </div>
      <div class="stage-canvas" style="background-image:url('${wp}');min-height:244px;justify-content:flex-end">
        <div class="stage-sf motion-demo-card ${isOut ? 'is-out' : ''}" id="motionDemoCard">
          <div style="display:flex;justify-content:space-between;align-items:baseline;margin-bottom:8px">
            <span style="font-size:18px;font-weight:200">sigv-control</span>
            <span class="mono" style="font-size:9.5px;color:var(--v)">${esc(m.reveal.toUpperCase())} · ${m.slowScale === 1 ? '1.0×' : m.slowScale === 2 ? '0.5×' : '0.25×'}</span>
          </div>
          <div class="st-osd" style="height:34px;border:1px solid var(--hair-soft);margin-bottom:6px">
            <span class="st-osd-l" style="font-size:10.5px;padding:0 9px">Velocity</span>
            <div class="st-osd-trk"><div class="st-osd-fill" style="width:${isOut ? 14 : Math.min(100, Math.round((m.enterMs / 400) * 100))}%"></div></div>
            <span class="st-osd-v num" style="font-size:13.5px;padding:0 8px">${m.enterMs}ms</span>
          </div>
          <div class="mono" style="font-size:9.5px;color:var(--tx3)">SHIFT ${m.shiftPx}PX · STAGGER ${m.staggerMs}MS · 0% BOUNCE</div>
        </div>
      </div>
      <div style="display:flex;gap:6px">
        <button class="btn0 pri" style="flex:1" type="button" data-act="mot-replay-cycle">${S.icon('play', 12)} Replay Cycle</button>
        <button class="btn0" style="flex:1" type="button" data-act="mot-toggle-out">${isOut ? 'Enter Surface' : 'Exit Surface'}</button>
      </div>
      <div class="kv-table">
        <div class="kv-row"><span class="kv-k">ENTER CURVE</span><span class="kv-v">${m.enterBezier.map(v => v.toFixed(2)).join(', ')}</span></div>
        <div class="kv-row"><span class="kv-k">EXIT CURVE</span><span class="kv-v">${m.exitBezier.map(v => v.toFixed(2)).join(', ')}</span></div>
        <div class="kv-row"><span class="kv-k">OVERSHOOT GUARD</span><span class="kv-v" style="color:var(--v)">LOCKED [0.00, 1.00]</span></div>
      </div>`;
  }

  function renderStageDisplays() {
    const o = S.state.displays.outputs.find(x => x.id === S.ui.selectedDisplayId) || S.state.displays.outputs[0];
    const [rw, rh] = o.res.split('x').map(Number);
    const rot = o.transform === '90' || o.transform === '270';
    const lw = Math.round((rot ? rh : rw) / o.scale);
    const lh = Math.round((rot ? rw : rh) / o.scale);
    const kdl = [
      `output "${o.id}" {`,
      !o.enabled ? '    off' : [
        `    mode "${o.res}@${o.hz}.000"`,
        `    scale ${o.scale}`,
        `    transform "${o.transform}"`,
        `    position x=${o.x} y=${o.y}`,
        o.vrr === 'on' ? '    variable-refresh-rate' : o.vrr === 'on-demand' ? '    variable-refresh-rate on-demand=true' : '    // vrr off',
      ].join('\n'),
      '}',
    ].join('\n');

    return `
      <div class="insp-sec-hd"><span>OUTPUT SIGNAL DIAGNOSTICS</span><span>${esc(o.id)}</span></div>
      <div class="kv-table">
        <div class="kv-row"><span class="kv-k">PANEL EDID</span><span class="kv-v">${esc(o.model)}</span></div>
        <div class="kv-row"><span class="kv-k">PHYSICAL MODE</span><span class="kv-v">${esc(o.res)} @ ${o.hz}Hz</span></div>
        <div class="kv-row"><span class="kv-k">LOGICAL GEOMETRY</span><span class="kv-v">${lw}×${lh} (${o.scale}×)</span></div>
        <div class="kv-row"><span class="kv-k">COORDINATES</span><span class="kv-v">x=${o.x}, y=${o.y}</span></div>
        <div class="kv-row"><span class="kv-k">ADAPTIVE VRR</span><span class="kv-v" style="color:var(--v)">${esc(o.vrr.toUpperCase())}</span></div>
        <div class="kv-row"><span class="kv-k">COLOR DEPTH</span><span class="kv-v">10-bit RGB · sRGB</span></div>
        <div class="kv-row"><span class="kv-k">BAR MOUNT POLICY</span><span class="kv-v">${esc(S.state.displays.barPolicy.toUpperCase())}</span></div>
      </div>
      <div class="insp-sec-hd"><span>GENERATED NIRI OUTPUT NODE</span><span>KDL</span></div>
      <pre class="code-snippet">${esc(kdl)}</pre>`;
  }

  function renderStageNetwork() {
    const net = S.state.network;
    const activeW = S.ui.wifiNetworks.find(w => w.ssid === net.activeSsid);
    return `
      <div class="insp-sec-hd"><span>LIVE LINK TELEMETRY</span><span>${net.wifiEnabled ? 'ONLINE' : 'OFFLINE'}</span></div>
      <div class="kv-table">
        <div class="kv-row"><span class="kv-k">ACTIVE SSID</span><span class="kv-v">${net.wifiEnabled ? esc(net.activeSsid || 'None') : 'Radio Off'}</span></div>
        <div class="kv-row"><span class="kv-k">BAND / CHANNEL</span><span class="kv-v">${activeW ? esc(activeW.band) + ' · Ch 149' : '—'}</span></div>
        <div class="kv-row"><span class="kv-k">LINK RATE</span><span class="kv-v">${activeW && net.wifiEnabled ? esc(activeW.rate) : '0 Mbps'}</span></div>
        <div class="kv-row"><span class="kv-k">IPV4 / CIDR</span><span class="kv-v">${esc(net.ethIp)}</span></div>
        <div class="kv-row"><span class="kv-k">IPV6</span><span class="kv-v">fe80::9a2e:4f11</span></div>
        <div class="kv-row"><span class="kv-k">DNS RESOLVERS</span><span class="kv-v">${esc(net.ethDns)}</span></div>
        <div class="kv-row"><span class="kv-k">TAILSCALE EXIT</span><span class="kv-v" style="color:var(--v)">${net.tailscale ? esc(net.tsExitNode) : 'Disabled'}</span></div>
        <div class="kv-row"><span class="kv-k">PROXY ROUTE</span><span class="kv-v">${esc(net.proxyMode.toUpperCase())} · ${esc(net.proxyHttp)}</span></div>
      </div>`;
  }

  function renderStageBluetooth() {
    const d = S.state.bluetooth.devices.find(x => x.id === S.ui.selectedBtId) || S.state.bluetooth.devices[0];
    if (!d) return '<div class="mono" style="font-size:11px;color:var(--tx3)">No paired device selected.</div>';
    return `
      <div class="insp-sec-hd"><span>DEVICE LINK DIAGNOSTICS</span><span>${d.connected ? 'CONNECTED' : 'PAIRED'}</span></div>
      <div class="bcard hi">
        <div style="font-size:15px;font-weight:500">${esc(d.name)}</div>
        <div class="mono" style="font-size:10px;color:var(--tx3)">${esc(d.mac)} · ${esc(d.kind)}</div>
        <div class="bat-bar"><div class="bf" style="width:${d.battery}%"></div></div>
        <div class="mono" style="font-size:10px;color:var(--tx2);display:flex;justify-content:space-between"><span>BATTERY</span><span>${d.battery}%</span></div>
      </div>
      <div class="kv-table">
        <div class="kv-row"><span class="kv-k">ACTIVE CODEC</span><span class="kv-v" style="color:var(--v)">${esc(d.codec)}</span></div>
        <div class="kv-row"><span class="kv-k">PROFILE</span><span class="kv-v">${esc(d.profile)}</span></div>
        <div class="kv-row"><span class="kv-k">SIGNAL RSSI</span><span class="kv-v">${d.rssi} dBm</span></div>
        <div class="kv-row"><span class="kv-k">ADAPTER</span><span class="kv-v">hci0 · BlueZ 5.79</span></div>
      </div>`;
  }

  function renderStageAudio() {
    const a = S.state.audio;
    const lat = ((a.quantum / a.sampleRate) * 1000).toFixed(2);
    return `
      <div class="insp-sec-hd"><span>PIPEWIRE GRAPH DIAGNOSTICS</span><span>${a.sampleRate / 1000}KHZ · Q${a.quantum}</span></div>
      <div class="kv-table">
        <div class="kv-row"><span class="kv-k">DEFAULT SINK</span><span class="kv-v">${esc(a.outputId)}</span></div>
        <div class="kv-row"><span class="kv-k">MASTER GAIN</span><span class="kv-v" style="color:${a.outMuted || a.outVol > S.state.surfaces.osdOverdrive ? 'var(--ter)' : 'var(--v)'}">${a.outMuted ? 'MUTE' : a.outVol + '%'}</span></div>
        <div class="kv-row"><span class="kv-k">CLOCK LATENCY</span><span class="kv-v">${lat} ms</span></div>
        <div class="kv-row"><span class="kv-k">CARD PROFILE</span><span class="kv-v">${esc(a.profile)}</span></div>
        <div class="kv-row"><span class="kv-k">RNNOISE CHAIN</span><span class="kv-v">${a.rnnoise ? 'ACTIVE' : 'BYPASSED'}</span></div>
        <div class="kv-row"><span class="kv-k">ACTIVE STREAMS</span><span class="kv-v">${a.streams.length} Clients</span></div>
      </div>
      <div class="insp-sec-hd"><span>PAGE-SCOPED CAPTURE METER</span><span style="color:var(--v)">${a.inMuted ? 'MUTED · 0HZ' : 'LIVE · 10HZ'}</span></div>
      <div class="mic-meter-box">
        <div class="mic-segs" id="inspMicSegs">${Array.from({ length: 28 }, () => '<i></i>').join('')}</div>
      </div>
      <div class="mono" style="font-size:9.5px;color:var(--tx3);line-height:1.45">■ Zero-Poll guarantee: capture level polling terminates immediately when leaving the Audio domain.</div>`;
  }

  /* ---------------------------------------------------------------- Inspector Dispatcher */
  function renderInspector() {
    stopEphemeralSamplers();
    const inspPane = document.getElementById('paneInspector');
    const inspBody = document.getElementById('inspBody');
    if (!inspPane || !inspBody) return;

    const mode = S.ui.inspMode;
    inspPane.classList.toggle('collapsed', mode === 'hide');

    // Sync header segmented buttons
    document.querySelectorAll('#inspModeSeg button').forEach(b => {
      b.classList.toggle('on', b.dataset.insp === mode);
    });
    document.querySelectorAll('#inspTabs button').forEach(b => {
      b.classList.toggle('on', b.dataset.mode === (mode === 'diff' ? 'diff' : 'stage'));
    });

    if (mode === 'hide') return;

    const pageId = S.ui.page;
    if (mode === 'diff') {
      inspBody.innerHTML = renderConfigDiff(pageId);
      return;
    }

    switch (pageId) {
      case 'appearance': inspBody.innerHTML = renderStageAppearance(); break;
      case 'surfaces':   inspBody.innerHTML = renderStageSurfaces(); break;
      case 'widgets':    inspBody.innerHTML = renderStageWidgets(); break;
      case 'motion':     inspBody.innerHTML = renderStageMotion(); break;
      case 'displays':   inspBody.innerHTML = renderStageDisplays(); break;
      case 'network':    inspBody.innerHTML = renderStageNetwork(); break;
      case 'bluetooth':  inspBody.innerHTML = renderStageBluetooth(); break;
      case 'audio':      inspBody.innerHTML = renderStageAudio(); break;
      default:           inspBody.innerHTML = renderConfigDiff(pageId); break;
    }

    // Start page-scoped Audio capture meter ONLY on Audio page when unmuted
    if (pageId === 'audio' && !S.state.audio.inMuted) {
      startAudioMicMeter();
    }
    // Start Media FFT ONLY on Surfaces->Media when playing and FFT enabled
    if (pageId === 'surfaces' && S.ui.subTab.surfaces === 'media' && S.state.surfaces.mediaFft && S.ui.mediaPreviewPlaying) {
      startStageFft();
    }
  }

  function startAudioMicMeter() {
    let phase = 0;
    const update = () => {
      if (S.ui.page !== 'audio' || S.state.audio.inMuted) {
        stopEphemeralSamplers();
        return;
      }
      phase += 0.35;
      const gainScale = S.state.audio.inGain / 100;
      const wave = 0.28 + 0.36 * Math.abs(Math.sin(phase) * Math.cos(phase * 0.43)) + Math.random() * 0.16;
      const level = Math.min(1, wave * gainScale * (S.state.audio.rnnoise ? 0.88 : 1.08));
      const lit = Math.round(level * 28);
      const db = Math.round(-54 + level * 52);

      const paint = id => {
        const el = document.getElementById(id);
        if (!el) return;
        const nodes = el.children;
        for (let i = 0; i < nodes.length; i++) {
          nodes[i].className = i < lit ? (i >= 24 ? 'on peak' : i >= 18 ? 'on hi' : 'on') : '';
        }
      };
      paint('audioMicSegs');
      paint('inspMicSegs');
      const dbEl = document.getElementById('audioMicDb');
      if (dbEl) dbEl.textContent = `${db} dB`;
    };
    update();
    micTimer = setInterval(update, 100);
  }

  function startStageFft() {
    let t = 0;
    const gravityMap = { slow: 0.008, standard: 0.016, brisk: 0.030 };
    const step = () => {
      const wrap = document.getElementById('stageFftBars');
      if (!wrap || !S.ui.mediaPreviewPlaying || !S.state.surfaces.mediaFft) {
        fftRaf = null;
        return;
      }
      t += 0.06;
      const sens = S.state.surfaces.mediaFftSens / 75;
      const grav = gravityMap[S.state.surfaces.mediaFftGravity] || 0.016;
      const cols = wrap.children;
      for (let i = 0; i < 32; i++) {
        const freqBias = 1.05 - (i / 32) * 0.55;
        const raw = (0.25 + 0.55 * Math.abs(Math.sin(t * (1.2 + i * 0.14) + i * 0.45))) * freqBias * sens;
        const target = Math.max(0.05, Math.min(1, raw));
        fftLevels[i] += (target - fftLevels[i]) * 0.34;
        if (fftLevels[i] > fftPeaks[i]) fftPeaks[i] = fftLevels[i];
        else fftPeaks[i] = Math.max(fftLevels[i], fftPeaks[i] - grav);

        const col = cols[i];
        if (col) {
          const hPx = Math.max(2, Math.round(fftLevels[i] * 28));
          const pPx = Math.max(0, Math.min(28, Math.round(fftPeaks[i] * 28)));
          col.children[0].style.height = hPx + 'px';
          col.children[1].style.bottom = pPx + 'px';
        }
      }
      fftRaf = requestAnimationFrame(step);
    };
    fftRaf = requestAnimationFrame(step);
  }

  function triggerMotionReplay(cycle) {
    const card = document.getElementById('motionDemoCard');
    const st = document.getElementById('motionStageStatus');
    const m = S.state.motion;
    const durIn = m.enterMs * m.slowScale;
    const durOut = m.exitMs * m.slowScale;

    if (!card) return;
    if (motionPulseTimer) clearTimeout(motionPulseTimer);

    const setLive = active => {
      if (st) st.textContent = active ? 'ACTIVE · 60HZ VELOCITY' : 'IDLE · 0.0% GPU · 0 WAKEUPS/S';
    };

    if (cycle) {
      S.ui.motionPreviewOut = true;
      card.classList.add('is-out');
      setLive(true);
      motionPulseTimer = setTimeout(() => {
        S.ui.motionPreviewOut = false;
        card.classList.remove('is-out');
        motionPulseTimer = setTimeout(() => setLive(false), durIn + 40);
      }, durOut + 90);
    } else {
      S.ui.motionPreviewOut = !S.ui.motionPreviewOut;
      card.classList.toggle('is-out', S.ui.motionPreviewOut);
      setLive(true);
      const wait = S.ui.motionPreviewOut ? durOut : durIn;
      motionPulseTimer = setTimeout(() => setLive(false), wait + 40);
    }
  }

  window.SIGV_STAGE = {
    renderDeskBar,
    renderInspector,
    stopEphemeralSamplers,
    triggerMotionReplay,
  };
})();
