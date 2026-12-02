/* ==========================================================================
   SIGV // v2 Design Lab — Round 2 Interactive Surface Engines
   Modules:
     1) Floating sigv-bar (Form A Unified Rail & Form B Tri-Island, Bottom/Top/Left)
        with live W4 Leica Vernier sliding 5-slot workspace rail & Per-Track Album Chroma
     2) Three Redesigned Desktop Widgets (W1 Poster Clock, W2 Pixel-Aperture Album,
        W3 Minimal Agenda & Telemetry) + Draggable Mock Window with live Occlusion Auto-Sleep
     3) Two-Stage Lock Screen (sigv-lock: Stage 1 Ambient -> Stage 2 Hairline Auth
        -> ■ Typing -> Wrong Mechanical Shear -> 0px Stepped Pixel-Shutter Unlock)
   Zero ambient RAF loops; strictly event-driven; Concept 3 click snap locked.
   ========================================================================== */
(function () {
  'use strict';

  const V2 = window.SIGV_V2;
  const CL = window.SIGV_CHROMA_LIVE;
  const ME = window.SIGV_MOTION;

  if (!V2 || !CL || !ME) return;

  const initP = V2.state.initParams || {};

  /* ========================================================================
     SHARED ROUND 2 STATE & REAL ALBUM / WORKSPACE FIXTURES
     ======================================================================== */
  const WORKSPACES = [
    { id: 1, occ: true, app: 'Zed', title: 'crates/sigv-render/src/quad.wgsl' },
    { id: 2, occ: true, app: 'Foot', title: 'cargo test --workspace · RC6 0.0%' },
    { id: 3, occ: true, app: 'Chromium', title: 'SIGV v2 Design Lab — Round 2' },
    { id: 4, occ: false, app: 'Niri', title: 'Empty Workspace · 04' },
    { id: 5, occ: true, app: 'Alacritty', title: 'niri msg outputs · Wayland IPC' },
    { id: 6, occ: true, app: 'Spotify', title: 'AerAir — Boundless (FLAC)' },
    { id: 7, occ: false, app: 'Niri', title: 'Empty Workspace · 07' },
  ];

  // 3 local tracks pulling independent Per-Track Album Chroma from distinct Wallpapers
  const TRACKS = [
    { title: 'AerAir — Boundless', artist: 'Motion Study · 2026', cur: '02:14', dur: '03:48', pct: 62, wallId: 'W03' },
    { title: 'Ember Horizon', artist: 'M83 · Midnight Tape', cur: '01:52', dur: '04:07', pct: 45, wallId: 'W01' },
    { title: 'Data.Matrix [04]', artist: 'Ryoji Ikeda · Supercodex', cur: '03:08', dur: '04:20', pct: 72, wallId: 'W05' },
  ];

  const r2 = {
    barForm: initP.barForm === 'B' ? 'B' : 'A',
    barEdge: ['bottom', 'top', 'left'].includes(initP.barEdge) ? initP.barEdge : 'bottom',
    barBridge: false,
    mediaVisible: true,
    mediaPaused: false,
    trackIdx: 0,
    activeWs: 0,
    activeTrigger: null,
    ime: '拼',
    widgetStyle: 'wireframe', // wireframe | frosted | matte
    showWidgets: { w1: true, w2: true, w3: true },
    showOcclusionWin: false,
    // Lock screen state
    lockState: 'stage1', // stage1 | stage2 | unlocked
    lockFontId: 'editorial-serif',
    lockWidgets: false,
    lockTyped: '',
    lockWrong: false,
    lockTimeoutId: null,
    lockBarAnim: null,
  };

  /* ---------------------------------------------------------------- Helpers */
  function getActiveCurveCss(type) {
    const preset = ME.PRESETS[V2.state.motionPreset] || ME.PRESETS.expo;
    return ME.bezierStr(type === 'exit' ? preset.exitBezier : preset.enterBezier);
  }

  function scaledMs(baseMs) {
    const preset = ME.PRESETS[V2.state.motionPreset] || ME.PRESETS.expo;
    if (preset.enterMs === 0) return 0;
    const ratio = preset.enterMs / 200;
    return Math.max(16, Math.round(baseMs * ratio * V2.state.slowScale));
  }

  function getTrack() {
    return TRACKS[r2.trackIdx] || TRACKS[0];
  }

  function getTrackWall(track) {
    return V2.WALLS.find(w => w.id === track.wallId) || V2.WALLS[0];
  }

  function getAlbumChroma(track) {
    const tw = getTrackWall(track);
    const tok = CL.getTokens(tw, 0, V2.state.pol);
    const dark = V2.state.pol === 'dark';
    return {
      vivid: tok['sig-vivid'],
      soft: tok['sig-soft'],
      onv: tok['on-vivid'],
      tint: dark ? CL.rgba(tok['sig-soft'], 0.14) : CL.rgba(tok['sig-soft'], 0.72),
      wall: tw,
    };
  }

  function getStageInk() {
    const wall = V2.currentWall();
    return wall.meanY > 0.30 ? 'dark' : 'light';
  }

  const SVGS = {
    wifi: '<svg class="ic" width="13" height="13" viewBox="0 0 16 16"><path d="M2 6.5L8 2.5L14 6.5"/><path d="M4.5 9.5L8 7L11.5 9.5"/><rect class="f" x="7" y="11.5" width="2" height="2"/></svg>',
    vol: '<svg class="ic" width="13" height="13" viewBox="0 0 16 16"><path d="M2.5 6H5.5L9.5 3V13L5.5 10H2.5V6Z"/><path d="M12 5.5V10.5"/><path d="M14 4V12"/></svg>',
    bat: '<svg class="ic" width="14" height="13" viewBox="0 0 16 14"><rect x="1.5" y="3" width="11" height="8"/><rect class="f" x="13" y="5.5" width="1.5" height="3"/><rect class="f" x="3.5" y="5" width="6.5" height="4"/></svg>',
    prev: '<svg class="ic" width="11" height="11" viewBox="0 0 12 12"><path d="M2.5 2.5V9.5"/><path d="M9.5 2.5L4.5 6L9.5 9.5V2.5Z"/></svg>',
    play: '<svg class="ic" width="11" height="11" viewBox="0 0 12 12"><path d="M3.5 2.2L9.8 6L3.5 9.8V2.2Z"/></svg>',
    pause: '<svg class="ic" width="11" height="11" viewBox="0 0 12 12"><path d="M4 2.5V9.5"/><path d="M8 2.5V9.5"/></svg>',
    next: '<svg class="ic" width="11" height="11" viewBox="0 0 12 12"><path d="M9.5 2.5V9.5"/><path d="M2.5 2.5L7.5 6L2.5 9.5V2.5Z"/></svg>',
  };

  /* ========================================================================
     MODULE 1: FLOATING SIGV-BAR RENDERER (FORM A RAIL & FORM B TRI-ISLAND)
     ======================================================================== */
  function computeVernierWindow() {
    const total = WORKSPACES.length;
    const size = 5;
    let start = Math.max(0, Math.min(total - size, r2.activeWs - 2));
    return WORKSPACES.slice(start, start + size);
  }

  function buildBarMarkup(opts) {
    const form = opts.form;
    const bridge = !!opts.bridge;
    const mediaOn = opts.mediaVisible;
    const wsSlice = computeVernierWindow();
    const curWs = WORKSPACES[r2.activeWs] || WORKSPACES[0];
    const track = getTrack();
    const alb = getAlbumChroma(track);

    const startHtml = `
      <button type="button" class="fb-btn fb-start ${r2.activeTrigger === 'start' ? 'active' : ''}" data-fb-trigger="start" title="SIGV Launcher (Mod+D)">
        <span aria-hidden="true">󰣇</span>
      </button>
    `;

    const vernierHtml = `
      <div class="fb-vernier" data-fb-vernier="1" title="W4 Leica Vernier — Click or Scroll to switch workspace">
        ${wsSlice.map(ws => {
          const isCur = ws.id === curWs.id;
          const idx = ws.id - 1;
          return `
            <button type="button" class="fb-ws ${ws.occ ? 'occ' : ''} ${isCur ? 'active' : ''}" data-fb-ws="${idx}">
              <span class="fb-ws-tick"></span>
              <span class="fb-ws-num">${String(ws.id).padStart(2, '0')}</span>
            </button>
          `;
        }).join('')}
      </div>
    `;

    const winHtml = `
      <div class="fb-win">
        <span class="fb-win-app">${curWs.app}</span>
        <span class="fb-win-title">${curWs.title}</span>
      </div>
    `;

    const mediaHtml = mediaOn ? `
      <button type="button" class="fb-media ${r2.mediaPaused ? 'paused' : ''} ${r2.activeTrigger === 'media' ? 'active' : ''}"
        data-fb-media="1"
        style="--alb-v:${alb.vivid};--alb-tint:${alb.tint};"
        title="Per-Track Album Chroma Media Capsule — Click to Play/Pause">
        <span class="fb-media-eq" aria-hidden="true">
          <i style="height:7px"></i><i style="height:12px"></i><i style="height:9px"></i>
        </span>
        <span class="fb-media-txt">
          <span class="fb-media-song">${track.title}</span>
          <span class="fb-media-artist">${track.artist}</span>
        </span>
        <span class="fb-media-prog"><span style="width:${track.pct}%"></span></span>
      </button>
    ` : '';

    const rightHtml = `
      <button type="button" class="fb-btn fb-ime" data-fb-ime="1" title="Toggle Fcitx5 IME (EN / 拼)">${r2.ime}</button>
      <span class="fb-sep"></span>
      <button type="button" class="fb-btn fb-tray ${r2.activeTrigger === 'tray' ? 'active' : ''}" data-fb-trigger="tray" title="Toggle sigv-tray">^ 5</button>
      <span class="fb-sep"></span>
      <button type="button" class="fb-btn fb-ctrl ${r2.activeTrigger === 'control' ? 'active' : ''}" data-fb-trigger="control" title="Toggle sigv-control">
        <span class="fb-ctrl-item">${SVGS.wifi}</span>
        <span class="fb-ctrl-item">${SVGS.vol}<span class="num">68%</span></span>
        <span class="fb-ctrl-item">${SVGS.bat}<span class="num">88%</span></span>
      </button>
      <span class="fb-sep"></span>
      <button type="button" class="fb-btn fb-clock ${r2.activeTrigger === 'inbox' ? 'active' : ''}" data-fb-trigger="inbox" title="Toggle sigv-inbox">
        <span class="num">22:14</span>
        <span class="fb-clock-date">Tue 01</span>
        <span class="reg-sq sm"></span>
      </button>
    `;

    if (form === 'A') {
      return `
        <div class="fbar-rail">
          <div class="fbar-zone-l">${startHtml}<span class="fb-sep"></span>${vernierHtml}<span class="fb-sep"></span>${winHtml}</div>
          <div class="fbar-zone-c">${mediaHtml}</div>
          <div class="fbar-zone-r">${rightHtml}</div>
        </div>
      `;
    }

    // Form B: Tri-Island Floating Bar (3 independent 0px islands, wallpaper exposed between)
    return `
      <div class="fbar-tri ${bridge ? 'bridge' : ''}">
        <div class="fbar-zone-l">
          <div class="fbar-island">${startHtml}<span class="fb-sep"></span>${vernierHtml}<span class="fb-sep"></span>${winHtml}</div>
        </div>
        <div class="fbar-zone-c">
          ${mediaOn ? `<div class="fbar-island">${mediaHtml}</div>` : ''}
        </div>
        <div class="fbar-zone-r">
          <div class="fbar-island">${rightHtml}</div>
        </div>
      </div>
    `;
  }

  function bindBarInteractions(host) {
    if (!host || host.dataset.barBound === '1') return;
    host.dataset.barBound = '1';

    host.addEventListener('click', e => {
      const wsBtn = e.target.closest('[data-fb-ws]');
      if (wsBtn) {
        r2.activeWs = Number(wsBtn.dataset.fbWs);
        V2.pulseMotion('ws-blade', scaledMs(160), 'W4 VERNIER');
        renderAllBars();
        return;
      }
      const imeBtn = e.target.closest('[data-fb-ime]');
      if (imeBtn) {
        r2.ime = r2.ime === '拼' ? 'EN' : '拼';
        V2.pulseMotion('ime', scaledMs(120), 'IME');
        renderAllBars();
        return;
      }
      const mediaBtn = e.target.closest('[data-fb-media]');
      if (mediaBtn) {
        r2.mediaPaused = !r2.mediaPaused;
        V2.pulseMotion('media-toggle', scaledMs(160), 'MEDIA');
        renderAllBars();
        renderWidgets();
        return;
      }
      const trig = e.target.closest('[data-fb-trigger]');
      if (trig) {
        const k = trig.dataset.fbTrigger;
        r2.activeTrigger = r2.activeTrigger === k ? null : k;
        V2.pulseMotion('bar-trig', scaledMs(160), k.toUpperCase());
        renderAllBars();
      }
    });

    host.addEventListener('wheel', e => {
      if (!e.target.closest('[data-fb-vernier]')) return;
      e.preventDefault();
      const dir = e.deltaY > 0 ? 1 : -1;
      r2.activeWs = Math.max(0, Math.min(WORKSPACES.length - 1, r2.activeWs + dir));
      V2.pulseMotion('ws-wheel', scaledMs(160), 'W4 VERNIER');
      renderAllBars();
    }, { passive: false });
  }

  function renderAllBars() {
    // 1) Main Desktop Stage Floating Bar
    const mainBar = document.getElementById('r2MainBar');
    const stage = document.getElementById('r2StageFrame');
    if (mainBar && stage) {
      stage.dataset.barEdge = r2.barEdge;
      mainBar.dataset.edge = r2.barEdge;
      mainBar.innerHTML = buildBarMarkup({
        form: r2.barForm,
        bridge: r2.barBridge,
        mediaVisible: r2.mediaVisible,
      });
      bindBarInteractions(mainBar);
    }

    // 2) Lock Screen Underlying Desktop Bar (revealed on unlock)
    const lockUnderBar = document.getElementById('lockUnderBar');
    if (lockUnderBar) {
      lockUnderBar.dataset.edge = 'bottom';
      lockUnderBar.innerHTML = buildBarMarkup({
        form: r2.barForm,
        bridge: r2.barBridge,
        mediaVisible: r2.mediaVisible,
      });
    }

    // 3) Tab 05 Dedicated Bar Form A vs Form B Comparator
    const cmpA = document.getElementById('cmpBarFormA');
    const cmpB = document.getElementById('cmpBarFormB');
    const cmpLA = document.getElementById('cmpBarLeftA');
    const cmpLB = document.getElementById('cmpBarLeftB');
    if (cmpA) {
      cmpA.dataset.edge = 'bottom';
      cmpA.innerHTML = buildBarMarkup({ form: 'A', bridge: false, mediaVisible: r2.mediaVisible });
      bindBarInteractions(cmpA);
    }
    if (cmpB) {
      cmpB.dataset.edge = 'bottom';
      cmpB.innerHTML = buildBarMarkup({ form: 'B', bridge: r2.barBridge, mediaVisible: r2.mediaVisible });
      bindBarInteractions(cmpB);
    }
    if (cmpLA) {
      cmpLA.dataset.edge = 'left';
      cmpLA.innerHTML = buildBarMarkup({ form: 'A', bridge: false, mediaVisible: r2.mediaVisible });
      bindBarInteractions(cmpLA);
    }
    if (cmpLB) {
      cmpLB.dataset.edge = 'left';
      cmpLB.innerHTML = buildBarMarkup({ form: 'B', bridge: r2.barBridge, mediaVisible: r2.mediaVisible });
      bindBarInteractions(cmpLB);
    }
  }

  /* ========================================================================
     MODULE 3: REDESIGNED DESKTOP WIDGETS & PIXEL-APERTURE ALBUM CANVAS
     ======================================================================== */
  const albImgCache = new Map();

  const W2_CLUSTERS = [
    { x: 138, y: 26, s: 12, m: 'img' },
    { x: 148, y: 40, s: 10, m: 'img' },
    { x: 134, y: 50, s: 14, m: 'img' },
    { x: 154, y: 60, s: 7, m: 'vivid', a: 0.84 },
    { x: 144, y: 74, s: 11, m: 'img' },
    { x: 158, y: 80, s: 6, m: 'soft', a: 0.72 },
    { x: 138, y: 94, s: 12, m: 'img' },
    { x: 152, y: 100, s: 6, m: 'vivid', a: 0.65 },
    { x: 164, y: 48, s: 4, m: 'vivid', a: 0.60 },
    { x: 100, y: 12, s: 10, m: 'img' },
    { x: 116, y: 10, s: 7, m: 'vivid', a: 0.78 },
    { x: 16, y: 124, s: 10, m: 'soft', a: 0.56 },
    { x: 28, y: 142, s: 10, m: 'img' },
  ];

  const W2_NOTCHES = [
    { x: 22, y: 22, s: 12 },
    { x: 34, y: 22, s: 8 },
    { x: 124, y: 126, s: 14 },
    { x: 22, y: 132, s: 10 },
  ];

  function paintAlbumCanvas(canvasId, track, alb) {
    const canvas = document.getElementById(canvasId);
    if (!canvas) return;
    const ctx = canvas.getContext('2d');
    const W = 180;
    const H = 180;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    if (canvas.width !== W * dpr || canvas.height !== H * dpr) {
      canvas.width = W * dpr;
      canvas.height = H * dpr;
    }
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, W, H);

    const url = alb.wall.v2Thumb;
    const cached = albImgCache.get(url);

    function renderWithImg(img) {
      function drawRect(dx, dy, dw, dh) {
        if (!img || !img.naturalWidth) {
          ctx.fillStyle = alb.soft;
          ctx.fillRect(dx, dy, dw, dh);
          return;
        }
        const scale = Math.max(W / img.naturalWidth, H / img.naturalHeight);
        const sw = img.naturalWidth * scale;
        const sh = img.naturalHeight * scale;
        ctx.save();
        ctx.beginPath();
        ctx.rect(dx, dy, dw, dh);
        ctx.clip();
        ctx.drawImage(img, (W - sw) * 0.5, (H - sh) * 0.5, sw, sh);
        ctx.restore();
      }

      drawRect(22, 22, 122, 122);
      for (const n of W2_NOTCHES) ctx.clearRect(n.x, n.y, n.s, n.s);
      for (const c of W2_CLUSTERS) {
        if (c.m === 'img') drawRect(c.x, c.y, c.s, c.s);
        else if (c.m === 'vivid') {
          ctx.fillStyle = CL.rgba(alb.vivid, c.a || 0.78);
          ctx.fillRect(c.x, c.y, c.s, c.s);
        } else {
          ctx.fillStyle = CL.rgba(alb.soft, c.a || 0.65);
          ctx.fillRect(c.x, c.y, c.s, c.s);
        }
      }
      // Crisp 4x4 ordered Bayer edge steps on right aperture rim
      const step = 3;
      const bayer = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
      ctx.fillStyle = CL.rgba(alb.vivid, 0.24);
      for (let y = 22; y < 144; y += step) {
        for (let x = 104; x < 144; x += step) {
          const ramp = (x - 104) / 40;
          const th = (bayer[((y / step) | 0) & 3][((x / step) | 0) & 3] + 0.5) / 16;
          if (ramp > th) ctx.fillRect(x, y, step, step);
        }
      }
    }

    if (cached && cached.complete) {
      renderWithImg(cached);
    } else {
      renderWithImg(null);
      const img = new Image();
      img.onload = () => {
        albImgCache.set(url, img);
        renderWithImg(img);
      };
      img.src = url;
    }
  }

  function renderWidgets() {
    const stage = document.getElementById('r2StageFrame');
    if (stage) {
      stage.dataset.wstyle = r2.widgetStyle;
      stage.dataset.ink = getStageInk();
      stage.style.backgroundImage = `url("${V2.currentWall().v2Path}")`;
    }

    // Update comparator wallpaper slices in Tab 05
    const wallUrl = `url("${V2.currentWall().v2Path}")`;
    document.querySelectorAll('.bar-demo-wall, .bar-vert-wall').forEach(el => {
      el.style.backgroundImage = wallUrl;
    });

    // Update W2 Pixel-Aperture Album Widget (both main stage & lock-under desktop)
    const track = getTrack();
    const alb = getAlbumChroma(track);

    const w2Card = document.getElementById('dwWidget2');
    if (w2Card) {
      w2Card.style.setProperty('--alb-v', alb.vivid);
      w2Card.style.setProperty('--alb-onv', alb.onv);
      const tEl = document.getElementById('w2Title');
      const aEl = document.getElementById('w2Artist');
      const pEl = document.getElementById('w2ProgFill');
      const cEl = document.getElementById('w2Cur');
      const dEl = document.getElementById('w2Dur');
      const playBtn = document.getElementById('w2PlayBtn');
      if (tEl) tEl.textContent = track.title;
      if (aEl) aEl.textContent = track.artist;
      if (pEl) pEl.style.width = track.pct + '%';
      if (cEl) cEl.textContent = track.cur;
      if (dEl) dEl.textContent = track.dur;
      if (playBtn) playBtn.innerHTML = r2.mediaPaused ? SVGS.play : SVGS.pause;
      paintAlbumCanvas('w2AlbumCanvas', track, alb);
    }

    // Toggle widget visibility
    const mapVis = { dwWidget1: r2.showWidgets.w1, dwWidget2: r2.showWidgets.w2, dwWidget3: r2.showWidgets.w3 };
    for (const [id, vis] of Object.entries(mapVis)) {
      const el = document.getElementById(id);
      if (el) el.style.display = vis ? '' : 'none';
    }

    // Occlusion mock window
    const win = document.getElementById('mockNiriWin');
    if (win) win.classList.toggle('visible', r2.showOcclusionWin);
    evaluateOcclusion();
  }

  /* -------------------------------- Live Bounding-Box Occlusion Auto-Sleep */
  function evaluateOcclusion() {
    const win = document.getElementById('mockNiriWin');
    const cards = ['dwWidget1', 'dwWidget2', 'dwWidget3'].map(id => document.getElementById(id)).filter(Boolean);
    const statusOut = document.getElementById('mnwOcclusionStat');

    if (!win || !r2.showOcclusionWin) {
      cards.forEach(c => {
        c.classList.remove('is-occluded');
        const b = c.querySelector('.dw-sleep-badge');
        if (b) b.textContent = 'OCCLUDED · SLEEP';
      });
      return;
    }

    const wr = win.getBoundingClientRect();
    let slept = 0;
    cards.forEach(c => {
      const cr = c.getBoundingClientRect();
      const ix = Math.max(0, Math.min(wr.right, cr.right) - Math.max(wr.left, cr.left));
      const iy = Math.max(0, Math.min(wr.bottom, cr.bottom) - Math.max(wr.top, cr.top));
      const overlapArea = ix * iy;
      const cardArea = Math.max(1, cr.width * cr.height);
      const occluded = (overlapArea / cardArea) >= 0.18;
      c.classList.toggle('is-occluded', occluded);
      const badge = c.querySelector('.dw-sleep-badge');
      if (badge) {
        badge.textContent = 'OCCLUDED · SLEEP';
      }
      if (occluded) slept += 1;
    });

    if (statusOut) {
      statusOut.textContent = slept > 0
        ? `AUTO-SLEEP ACTIVE · ${slept} WIDGET${slept > 1 ? 'S' : ''} SUSPENDED`
        : 'DRAG WINDOW OVER ANY WIDGET TO TRIGGER AUTO-SLEEP';
    }
  }

  function initOcclusionDrag() {
    const win = document.getElementById('mockNiriWin');
    const head = document.getElementById('mnwDragHandle');
    const stage = document.getElementById('r2StageFrame');
    if (!win || !head || !stage) return;

    let dragging = false;
    let startX = 0, startY = 0, origL = 0, origT = 0;

    head.addEventListener('pointerdown', e => {
      if (e.target.closest('button')) return;
      dragging = true;
      startX = e.clientX;
      startY = e.clientY;
      origL = win.offsetLeft;
      origT = win.offsetTop;
      head.setPointerCapture(e.pointerId);
    });

    head.addEventListener('pointermove', e => {
      if (!dragging) return;
      const maxL = Math.max(14, stage.clientWidth - win.offsetWidth - 14);
      const maxT = Math.max(14, stage.clientHeight - win.offsetHeight - 62);
      const nl = Math.max(14, Math.min(maxL, origL + (e.clientX - startX)));
      const nt = Math.max(14, Math.min(maxT, origT + (e.clientY - startY)));
      win.style.left = Math.round(nl) + 'px';
      win.style.top = Math.round(nt) + 'px';
      evaluateOcclusion();
    });

    const stop = e => {
      if (!dragging) return;
      dragging = false;
      try { head.releasePointerCapture(e.pointerId); } catch (_) {}
    };
    head.addEventListener('pointerup', stop);
    head.addEventListener('pointercancel', stop);
  }

  /* ========================================================================
     MODULE 2: TWO-STAGE LOCK SCREEN (SIGV-LOCK, EXT-SESSION-LOCK-V1)
     ======================================================================== */
  function getLockFontObj() {
    const list = window.SIGV_V2_FONTS || [];
    return list.find(f => f.id === r2.lockFontId) || list[0] || {
      id: 'editorial-serif',
      cssFamily: "'Noto Serif Display', Georgia, serif",
      defaultWeight: 300,
      tracking: '-0.03em',
    };
  }

  function clearLockInactivityTimer() {
    if (r2.lockTimeoutId) {
      clearTimeout(r2.lockTimeoutId);
      r2.lockTimeoutId = null;
    }
    if (r2.lockBarAnim) {
      r2.lockBarAnim.cancel();
      r2.lockBarAnim = null;
    }
  }

  function armLockInactivityTimer() {
    clearLockInactivityTimer();
    const fill = document.getElementById('lock2TimeoutFill');
    const ms = 12000 * V2.state.slowScale;
    if (fill) {
      r2.lockBarAnim = fill.animate(
        [{ transform: 'scaleX(1)' }, { transform: 'scaleX(0)' }],
        { duration: ms, easing: 'linear', fill: 'forwards' }
      );
    }
    r2.lockTimeoutId = setTimeout(() => {
      if (r2.lockState === 'stage2') setLockStage('stage1');
    }, ms);
  }

  function renderLockPasswordSlot() {
    const slot = document.getElementById('lock2PwSquares');
    const ph = document.getElementById('lock2PwPlaceholder');
    const msg = document.getElementById('lock2AuthMsg');
    const card = document.getElementById('lock2AuthCard');
    const outer = card ? card.closest('.lock2-auth-outer') : null;
    if (!slot || !ph) return;

    const len = r2.lockTyped.length;
    ph.style.display = len === 0 ? '' : 'none';
    slot.innerHTML = Array.from({ length: len }, () => '<span class="lock2-pw-sq"></span>').join('');
    if (card) card.classList.toggle('wrong', r2.lockWrong);
    if (outer) outer.classList.toggle('is-wrong', r2.lockWrong);
    if (msg) {
      msg.classList.toggle('err', r2.lockWrong);
      msg.textContent = r2.lockWrong ? 'AUTHENTICATION FAILED' : '';
    }
  }

  function setLockStage(nextState) {
    const stage = document.getElementById('lock2Stage');
    if (!stage) return;
    r2.lockState = nextState;
    r2.lockWrong = false;
    stage.dataset.lockState = nextState;

    if (nextState === 'stage1') {
      r2.lockTyped = '';
      clearLockInactivityTimer();
      V2.pulseMotion('lock-s1', scaledMs(155), 'LOCK STAGE 1');
    } else if (nextState === 'stage2') {
      armLockInactivityTimer();
      V2.pulseMotion('lock-s2', scaledMs(200), 'LOCK STAGE 2');
    } else if (nextState === 'unlocked') {
      r2.lockTyped = '';
      clearLockInactivityTimer();
    }

    renderLockPasswordSlot();
    syncR2Controls();
  }

  function triggerWrongPassword() {
    if (r2.lockState !== 'stage2') setLockStage('stage2');
    r2.lockWrong = true;
    r2.lockTyped = '';
    armLockInactivityTimer();
    renderLockPasswordSlot();

    const card = document.getElementById('lock2AuthCard');
    const dur = scaledMs(220);
    if (card && dur > 0) {
      // Crisp horizontal mechanical shear (strictly zero rubbery overshoot)
      card.animate(
        [
          { transform: 'translateX(0px)' },
          { transform: 'translateX(-8px)', offset: 0.22 },
          { transform: 'translateX(7px)', offset: 0.48 },
          { transform: 'translateX(-4px)', offset: 0.74 },
          { transform: 'translateX(0px)' },
        ],
        { duration: dur, easing: 'linear' }
      );
    }
    V2.pulseMotion('lock-wrong', dur, 'AUTH ERROR');
  }

  function triggerSteppedPixelShutterUnlock() {
    const stage = document.getElementById('lock2Stage');
    const layer = document.getElementById('lock2ShutterLayer');
    if (!stage || !layer) return;

    clearLockInactivityTimer();
    const dur = scaledMs(320);
    if (dur === 0) {
      setLockStage('unlocked');
      return;
    }

    layer.innerHTML = '';
    const H = stage.clientHeight || 620;
    const bands = 12;
    const bandH = Math.ceil(H / bands);
    const T = V2.currentTokens();
    const ease = getActiveCurveCss('enter');
    const staggerPattern = [0, 2, 1, 3, 1, 0, 2, 3, 1, 2, 0, 3];

    // Switch underlying state to unlocked immediately behind the closing shutter bands
    stage.dataset.lockState = 'unlocked';
    r2.lockState = 'unlocked';
    r2.lockTyped = '';
    r2.lockWrong = false;
    syncR2Controls();

    let lastAnim = null;
    for (let i = 0; i < bands; i++) {
      const band = document.createElement('div');
      band.className = 'lock2-shutter-band';
      band.style.top = (i * bandH) + 'px';
      band.style.height = (bandH + 1) + 'px';
      band.style.background = T['surface-base'];

      // Razor 2px Signal Blade leading edge + stepped 0px pixel cutout blocks
      const dir = i % 2 === 0 ? 1 : -1;
      const blade = document.createElement('span');
      blade.style.cssText = `position:absolute;top:0;bottom:0;width:2px;background:${T['sig-vivid']};${dir > 0 ? 'left:0' : 'right:0'};`;
      band.appendChild(blade);

      // Subtle stepped pixel-cluster teeth on the opening edge
      const tooth = document.createElement('span');
      const toothW = 14 + (staggerPattern[i] * 8);
      tooth.style.cssText = `position:absolute;top:${(i % 3) * 8}px;width:${toothW}px;height:10px;background:${T['sig-vivid']};opacity:0.32;${dir > 0 ? 'left:2px' : 'right:2px'};`;
      band.appendChild(tooth);

      layer.appendChild(band);

      const delay = Math.round(staggerPattern[i] * 18 * V2.state.slowScale);
      const anim = band.animate(
        [
          { transform: 'translateX(0%)', opacity: 0.96 },
          { transform: `translateX(${dir * 102}%)`, opacity: 0.85 },
        ],
        { duration: dur, delay, easing: ease, fill: 'forwards' }
      );
      lastAnim = anim;
    }

    V2.pulseMotion('lock-shutter', dur + Math.round(70 * V2.state.slowScale), 'PIXEL SHUTTER');
    if (lastAnim) {
      lastAnim.onfinish = () => {
        layer.innerHTML = '';
      };
    }
  }

  function submitLockAuth() {
    if (r2.lockTyped.toLowerCase() === 'wrong' || r2.lockTyped.length < 4) {
      triggerWrongPassword();
    } else {
      triggerSteppedPixelShutterUnlock();
    }
  }

  function renderLock2() {
    const surface = document.getElementById('lock2Surface');
    const under = document.getElementById('lock2UnderDesktop');
    const clock = document.getElementById('lock2Clock');
    const microArt = document.getElementById('lock2MicroArt');
    const microLayer = document.getElementById('lock2MicroLayer');
    if (!surface || !clock) return;

    const wall = V2.currentWall();
    const ink = getStageInk();
    const font = getLockFontObj();

    surface.dataset.ink = ink;
    surface.style.backgroundImage = `url("${wall.v2Path}")`;
    if (under) under.style.backgroundImage = `url("${wall.v2Path}")`;
    if (microArt) microArt.style.backgroundImage = `url("${wall.v2Thumb}")`;
    if (microLayer) microLayer.style.opacity = r2.lockWidgets ? '1' : '0';

    clock.style.fontFamily = font.cssFamily;
    clock.style.fontWeight = String(font.defaultWeight);
    clock.style.letterSpacing = font.tracking;

    renderLockPasswordSlot();
  }

  /* ========================================================================
     SYNC CONTROLS & EVENT BINDING
     ======================================================================== */
  function syncR2Controls() {
    document.querySelectorAll('[data-r2-bar-form]').forEach(b => b.classList.toggle('active', b.dataset.r2BarForm === r2.barForm));
    document.querySelectorAll('[data-r2-bar-edge]').forEach(b => b.classList.toggle('active', b.dataset.r2BarEdge === r2.barEdge));
    document.querySelectorAll('[data-r2-bridge]').forEach(b => b.classList.toggle('active', (b.dataset.r2Bridge === 'on') === r2.barBridge));
    document.querySelectorAll('[data-r2-media]').forEach(b => b.classList.toggle('active', (b.dataset.r2Media === 'on') === r2.mediaVisible));
    document.querySelectorAll('[data-r2-wstyle]').forEach(b => b.classList.toggle('active', b.dataset.r2Wstyle === r2.widgetStyle));
    document.querySelectorAll('[data-r2-occ]').forEach(b => b.classList.toggle('active', (b.dataset.r2Occ === 'on') === r2.showOcclusionWin));
    document.querySelectorAll('[data-r2-wvis]').forEach(b => b.classList.toggle('active', !!r2.showWidgets[b.dataset.r2Wvis]));
    document.querySelectorAll('[data-r2-lock-state]').forEach(b => b.classList.toggle('active', b.dataset.r2LockState === r2.lockState));
    document.querySelectorAll('[data-r2-lock-widgets]').forEach(b => b.classList.toggle('active', (b.dataset.r2LockWidgets === 'on') === r2.lockWidgets));
    const fontSel = document.getElementById('r2LockFontSelect');
    if (fontSel && fontSel.value !== r2.lockFontId) fontSel.value = r2.lockFontId;
  }

  function syncAll() {
    renderAllBars();
    renderWidgets();
    renderLock2();
    syncR2Controls();
  }

  function initRound2() {
    // Populate 6 locked font presets into Lock Stage selector (defaulting to 01 Editorial Serif)
    const fontSel = document.getElementById('r2LockFontSelect');
    if (fontSel && window.SIGV_V2_FONTS) {
      fontSel.innerHTML = window.SIGV_V2_FONTS.map(f => (
        `<option value="${f.id}">${f.idx} · ${f.name}${f.recommended ? ' (Default)' : ''}</option>`
      )).join('');
      fontSel.value = r2.lockFontId;
      fontSel.addEventListener('change', () => {
        r2.lockFontId = fontSel.value;
        V2.pulseMotion('lock2-font', scaledMs(160), 'LOCK FONT');
        renderLock2();
      });
    }

    // Desktop Stage & Bar Comparator Controls
    document.querySelectorAll('[data-r2-bar-form]').forEach(b => {
      b.addEventListener('click', () => {
        r2.barForm = b.dataset.r2BarForm;
        V2.pulseMotion('bar-form', scaledMs(180), 'BAR FORM');
        renderAllBars();
        syncR2Controls();
      });
    });
    document.querySelectorAll('[data-r2-bar-edge]').forEach(b => {
      b.addEventListener('click', () => {
        r2.barEdge = b.dataset.r2BarEdge;
        V2.pulseMotion('bar-edge', scaledMs(200), 'BAR EDGE');
        renderAllBars();
        syncR2Controls();
        setTimeout(evaluateOcclusion, 220);
      });
    });
    document.querySelectorAll('[data-r2-bridge]').forEach(b => {
      b.addEventListener('click', () => {
        r2.barBridge = b.dataset.r2Bridge === 'on';
        renderAllBars();
        syncR2Controls();
      });
    });
    document.querySelectorAll('[data-r2-media]').forEach(b => {
      b.addEventListener('click', () => {
        r2.mediaVisible = b.dataset.r2Media === 'on';
        V2.pulseMotion('bar-media', scaledMs(160), 'MEDIA');
        renderAllBars();
        syncR2Controls();
      });
    });
    document.querySelectorAll('[data-r2-wstyle]').forEach(b => {
      b.addEventListener('click', () => {
        r2.widgetStyle = b.dataset.r2Wstyle;
        V2.pulseMotion('w-style', scaledMs(160), 'WIDGETS');
        renderWidgets();
        syncR2Controls();
      });
    });
    document.querySelectorAll('[data-r2-occ]').forEach(b => {
      b.addEventListener('click', () => {
        r2.showOcclusionWin = b.dataset.r2Occ === 'on';
        V2.pulseMotion('occ-win', scaledMs(180), 'OCCLUSION');
        renderWidgets();
        syncR2Controls();
      });
    });
    document.querySelectorAll('[data-r2-wvis]').forEach(b => {
      b.addEventListener('click', () => {
        const k = b.dataset.r2Wvis;
        r2.showWidgets[k] = !r2.showWidgets[k];
        renderWidgets();
        syncR2Controls();
      });
    });

    // W2 Album Controls (mother-child sync with Bar Media Capsule!)
    const prevT = document.getElementById('w2PrevBtn');
    const playT = document.getElementById('w2PlayBtn');
    const nextT = document.getElementById('w2NextBtn');
    if (prevT) prevT.addEventListener('click', () => {
      r2.trackIdx = (r2.trackIdx - 1 + TRACKS.length) % TRACKS.length;
      V2.pulseMotion('track-prev', scaledMs(160), 'ALBUM CHROMA');
      renderAllBars();
      renderWidgets();
    });
    if (nextT) nextT.addEventListener('click', () => {
      r2.trackIdx = (r2.trackIdx + 1) % TRACKS.length;
      V2.pulseMotion('track-next', scaledMs(160), 'ALBUM CHROMA');
      renderAllBars();
      renderWidgets();
    });
    if (playT) playT.addEventListener('click', () => {
      r2.mediaPaused = !r2.mediaPaused;
      V2.pulseMotion('track-play', scaledMs(140), 'PLAYBACK');
      renderAllBars();
      renderWidgets();
    });

    // Quick close on occlusion mock window
    const mnwClose = document.getElementById('mnwCloseBtn');
    if (mnwClose) mnwClose.addEventListener('click', () => {
      r2.showOcclusionWin = false;
      renderWidgets();
      syncR2Controls();
    });
    initOcclusionDrag();

    // Two-Stage Lock Screen Controls & Interactive Flow
    const lockSurface = document.getElementById('lock2Surface');
    const authCard = document.getElementById('lock2AuthCard');
    const submitBtn = document.getElementById('lock2SubmitBtn');
    const relockBtn = document.getElementById('lock2RelockBtn');

    if (lockSurface) {
      lockSurface.addEventListener('click', e => {
        if (authCard && authCard.contains(e.target)) return;
        if (r2.lockState === 'stage1') {
          setLockStage('stage2');
        } else if (r2.lockState === 'stage2') {
          armLockInactivityTimer();
        }
      });
    }
    if (submitBtn) submitBtn.addEventListener('click', submitLockAuth);
    if (relockBtn) relockBtn.addEventListener('click', () => setLockStage('stage1'));

    document.querySelectorAll('[data-r2-lock-state]').forEach(b => {
      b.addEventListener('click', () => setLockStage(b.dataset.r2LockState));
    });
    document.querySelectorAll('[data-r2-lock-widgets]').forEach(b => {
      b.addEventListener('click', () => {
        r2.lockWidgets = b.dataset.r2LockWidgets === 'on';
        renderLock2();
        syncR2Controls();
      });
    });

    const btnWrong = document.getElementById('r2LockWrongBtn');
    const btnUnlock = document.getElementById('r2LockUnlockBtn');
    if (btnWrong) btnWrong.addEventListener('click', triggerWrongPassword);
    if (btnUnlock) btnUnlock.addEventListener('click', () => {
      r2.lockTyped = 'sigv';
      renderLockPasswordSlot();
      triggerSteppedPixelShutterUnlock();
    });

    // Live Keyboard Capture for Two-Stage Lock Screen
    document.addEventListener('keydown', e => {
      if (V2.state.tab !== 'r2-lock') return;
      if (e.target && ['INPUT', 'TEXTAREA', 'SELECT'].includes(e.target.tagName)) return;
      if (e.altKey || e.ctrlKey || e.metaKey) return;

      if (r2.lockState === 'unlocked') {
        if (e.key === 'l' || e.key === 'L') {
          e.preventDefault();
          setLockStage('stage1');
        }
        return;
      }

      if (r2.lockState === 'stage1') {
        if (e.key === ' ' || e.key === 'Enter' || e.key.length === 1) {
          e.preventDefault();
          setLockStage('stage2');
          if (e.key.length === 1 && e.key !== ' ') {
            r2.lockTyped = e.key;
            renderLockPasswordSlot();
          }
        }
        return;
      }

      // Stage 2 Auth active typing
      if (e.key === 'Escape') {
        e.preventDefault();
        setLockStage('stage1');
      } else if (e.key === 'Enter') {
        e.preventDefault();
        submitLockAuth();
      } else if (e.key === 'Backspace') {
        e.preventDefault();
        r2.lockWrong = false;
        r2.lockTyped = r2.lockTyped.slice(0, -1);
        armLockInactivityTimer();
        renderLockPasswordSlot();
      } else if (e.key.length === 1) {
        e.preventDefault();
        r2.lockWrong = false;
        if (r2.lockTyped.length < 18) r2.lockTyped += e.key;
        armLockInactivityTimer();
        renderLockPasswordSlot();
        V2.pulseMotion('lock-type', 60, 'KEY');
      }
    });

    // Subscribe to global OKLCH / Polarity / Material / Motion updates
    V2.subscribe(() => syncAll());
    syncAll();

    // Optional deterministic URL inspection states for screenshot verification
    if (V2.state.tab === 'r2-lock') {
      if (initP.lockStage === '2') {
        setLockStage('stage2');
        r2.lockTyped = 'sigv..';
        renderLockPasswordSlot();
      } else if (initP.lockStage === 'wrong') {
        setLockStage('stage2');
        setTimeout(triggerWrongPassword, 80);
      } else if (initP.lockStage === 'shutter') {
        setLockStage('stage2');
        r2.lockTyped = 'sigv';
        renderLockPasswordSlot();
        setTimeout(triggerSteppedPixelShutterUnlock, 90);
      }
    }
    if (V2.state.tab === 'r2-stage' && new URLSearchParams(window.location.search).get('occ') === 'on') {
      r2.showOcclusionWin = true;
      renderWidgets();
      syncR2Controls();
    }
  }

  document.addEventListener('DOMContentLoaded', initRound2);
})();
