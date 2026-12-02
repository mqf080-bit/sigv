/* ==========================================================================
   SIGV // v2 Design Lab — Round 3 Macro Surfaces Engine
   Modules:
     1) Spatial Dashboard (sigv-dashboard — 12-col structured asymmetric grid,
        hover-lit 1px connectors, Pixel-Aperture Media Stage + 32-band FFT,
        Telemetry Pulse, Agenda, Quick Workspaces & Utility Toggles)
     2) Clean Settings v2 (sigv-settings — 216px 4-group/11-domain rail + Ctrl+K
        search, centered 760px hairline-row canvas, collapsed-by-default 348px
        slide-out Right Inspector with live contextual stage & TOML/KDL diff)
     3) v1 -> v2 Existing Popover Visual Parity Preview
   Zero idle loops; strictly event-triggered; Concept 3 snap locked everywhere.
   ========================================================================== */
(function () {
  'use strict';

  const V2 = window.SIGV_V2;
  const CL = window.SIGV_CHROMA_LIVE;
  const ME = window.SIGV_MOTION;

  if (!V2 || !CL || !ME) return;

  const initP = V2.state.initParams || {};

  /* ========================================================================
     SHARED TRACKS & PIXEL-APERTURE CANVAS FOR DASHBOARD MEDIA STAGE
     ======================================================================== */
  const DASH_TRACKS = [
    { title: 'AerAir — Boundless', artist: 'Motion Study · 2026', cur: '02:14', dur: '03:48', pct: 62, wallId: 'W03', seed: 11 },
    { title: 'Ember Horizon', artist: 'M83 · Midnight Tape', cur: '01:52', dur: '04:07', pct: 45, wallId: 'W01', seed: 29 },
    { title: 'Data.Matrix [04]', artist: 'Ryoji Ikeda · Supercodex', cur: '03:08', dur: '04:20', pct: 72, wallId: 'W05', seed: 47 },
  ];

  const dashState = {
    bgMode: 'wallpaper', // wallpaper | gallery
    dismissed: false,
    trackIdx: 0,
    paused: false,
    fftPhase: 0,
    activeWs: '01',
    toggles: { wifi: true, night: false, dnd: false, bal: true },
  };

  const dashImgCache = new Map();

  function getDashTrack() {
    return DASH_TRACKS[dashState.trackIdx] || DASH_TRACKS[0];
  }

  function getDashAlbumChroma(track) {
    const tw = V2.WALLS.find(w => w.id === track.wallId) || V2.WALLS[0];
    const tok = CL.getTokens(tw, 0, V2.state.pol);
    return {
      vivid: tok['sig-vivid'],
      soft: tok['sig-soft'],
      onv: tok['on-vivid'],
      wall: tw,
    };
  }

  function paintDashAlbumCanvas(track, alb) {
    const canvas = document.getElementById('dashAlbCanvas');
    if (!canvas) return;
    const ctx = canvas.getContext('2d');
    const W = 162, H = 162;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    if (canvas.width !== W * dpr || canvas.height !== H * dpr) {
      canvas.width = W * dpr;
      canvas.height = H * dpr;
    }
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, W, H);

    const url = alb.wall.v2Thumb;
    const cached = dashImgCache.get(url);

    const clusters = [
      { x: 126, y: 22, s: 12, m: 'img' },
      { x: 136, y: 36, s: 10, m: 'img' },
      { x: 122, y: 46, s: 14, m: 'img' },
      { x: 142, y: 54, s: 7, m: 'vivid', a: 0.85 },
      { x: 132, y: 68, s: 11, m: 'img' },
      { x: 146, y: 76, s: 6, m: 'soft', a: 0.70 },
      { x: 126, y: 88, s: 12, m: 'img' },
      { x: 140, y: 94, s: 6, m: 'vivid', a: 0.62 },
      { x: 92, y: 10, s: 10, m: 'img' },
      { x: 106, y: 8, s: 7, m: 'vivid', a: 0.78 },
      { x: 14, y: 112, s: 9, m: 'soft', a: 0.54 },
      { x: 24, y: 128, s: 10, m: 'img' },
    ];
    const notches = [
      { x: 20, y: 20, s: 11 },
      { x: 31, y: 20, s: 7 },
      { x: 114, y: 116, s: 13 },
      { x: 20, y: 120, s: 9 },
    ];

    function draw(img) {
      function rectImg(dx, dy, dw, dh) {
        if (!img || !img.naturalWidth) {
          ctx.fillStyle = alb.soft;
          ctx.fillRect(dx, dy, dw, dh);
          return;
        }
        const sc = Math.max(W / img.naturalWidth, H / img.naturalHeight);
        const sw = img.naturalWidth * sc;
        const sh = img.naturalHeight * sc;
        ctx.save();
        ctx.beginPath();
        ctx.rect(dx, dy, dw, dh);
        ctx.clip();
        ctx.drawImage(img, (W - sw) * 0.5, (H - sh) * 0.5, sw, sh);
        ctx.restore();
      }
      rectImg(20, 20, 110, 110);
      for (const n of notches) ctx.clearRect(n.x, n.y, n.s, n.s);
      for (const c of clusters) {
        if (c.m === 'img') rectImg(c.x, c.y, c.s, c.s);
        else if (c.m === 'vivid') {
          ctx.fillStyle = CL.rgba(alb.vivid, c.a || 0.78);
          ctx.fillRect(c.x, c.y, c.s, c.s);
        } else {
          ctx.fillStyle = CL.rgba(alb.soft, c.a || 0.65);
          ctx.fillRect(c.x, c.y, c.s, c.s);
        }
      }
      const step = 3;
      const bayer = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
      ctx.fillStyle = CL.rgba(alb.vivid, 0.24);
      for (let y = 20; y < 130; y += step) {
        for (let x = 94; x < 130; x += step) {
          const ramp = (x - 94) / 36;
          const th = (bayer[((y / step) | 0) & 3][((x / step) | 0) & 3] + 0.5) / 16;
          if (ramp > th) ctx.fillRect(x, y, step, step);
        }
      }
    }

    if (cached && cached.complete) draw(cached);
    else {
      draw(null);
      const img = new Image();
      img.onload = () => {
        dashImgCache.set(url, img);
        draw(img);
      };
      img.src = url;
    }
  }

  function renderDashFft(track) {
    const host = document.getElementById('dashFft');
    if (!host) return;
    host.classList.toggle('paused', dashState.paused);
    const bars = [];
    for (let i = 0; i < 32; i++) {
      // Deterministic logarithmic acoustic envelope (bass rich -> treble taper)
      const env = Math.pow(1 - i / 35, 0.65);
      const wave = 0.55 + 0.45 * Math.sin(i * 0.62 + track.seed + dashState.fftPhase * 1.3);
      const wave2 = 0.7 + 0.3 * Math.cos(i * 1.18 - dashState.fftPhase * 0.9);
      const pct = Math.max(12, Math.min(96, Math.round(env * wave * wave2 * 96)));
      bars.push(`<span class="dm-fft-bar" style="--h:${pct}%"></span>`);
    }
    host.innerHTML = bars.join('');
  }

  function renderDashboard() {
    const vp = document.getElementById('dashViewport');
    if (!vp) return;
    vp.dataset.dashBg = dashState.bgMode;
    vp.classList.toggle('is-dismissed', dashState.dismissed);
    vp.style.backgroundImage = `url("${V2.currentWall().v2Path}")`;

    const track = getDashTrack();
    const alb = getDashAlbumChroma(track);
    const mediaMod = document.getElementById('dashMediaMod');
    if (mediaMod) {
      mediaMod.style.setProperty('--alb-v', alb.vivid);
      mediaMod.style.setProperty('--alb-onv', alb.onv);
    }
    const set = (id, t) => { const e = document.getElementById(id); if (e) e.textContent = t; };
    set('dashTrackTitle', track.title);
    set('dashTrackArtist', track.artist);
    set('dashTrackCur', track.cur);
    set('dashTrackDur', track.dur);
    const prog = document.getElementById('dashTrackProg');
    if (prog) prog.style.width = track.pct + '%';

    const playBtn = document.getElementById('dashPlayBtn');
    if (playBtn) {
      playBtn.textContent = dashState.paused ? 'PLAY' : 'PAUSE';
    }

    paintDashAlbumCanvas(track, alb);
    renderDashFft(track);

    // CPU spark & Memory 24-cell matrix
    const cpuSpark = document.getElementById('dashCpuSpark');
    if (cpuSpark && !cpuSpark.children.length) {
      const vals = [14, 18, 22, 19, 26, 31, 24, 18, 16, 20, 28, 35, 29, 22, 18, 15, 19, 24, 21, 17, 16, 19, 20, 18];
      cpuSpark.innerHTML = vals.map(v => {
        const cls = v < 18 ? 'low' : (v > 32 ? 'hi' : '');
        return `<i class="${cls}" style="height:${Math.round(v * 2.1)}%"></i>`;
      }).join('');
    }
    const memMat = document.getElementById('dashMemMatrix');
    if (memMat && !memMat.children.length) {
      const cells = [];
      for (let i = 0; i < 24; i++) {
        cells.push(`<i class="${i < 10 ? 'used' : (i < 16 ? 'cache' : 'free')}"></i>`);
      }
      memMat.innerHTML = cells.join('');
    }

    // Active workspace & quick toggles
    document.querySelectorAll('[data-dash-ws]').forEach(b => {
      b.classList.toggle('active', b.dataset.dashWs === dashState.activeWs);
    });
    document.querySelectorAll('[data-dash-tog]').forEach(b => {
      b.classList.toggle('on', !!dashState.toggles[b.dataset.dashTog]);
    });
    document.querySelectorAll('[data-dash-bg]').forEach(b => {
      b.classList.toggle('active', b.dataset.dashBg === dashState.bgMode);
    });
  }

  /* ========================================================================
     MODULE 5: CLEAN SIGV-SETTINGS V2 (11 DOMAINS, 2-PANE AIRY DEFAULT,
               COLLAPSIBLE SLIDE-OUT RIGHT INSPECTOR)
     ======================================================================== */
  const SETTINGS_GROUPS = [
    {
      group: 'Connectivity & Audio',
      items: [
        { id: 'network', name: 'Network', telem: 'Atlas 5G', file: '~/.config/sigv/network.toml', sub: 'Wi-Fi, Ethernet, Tailscale VPN & Proxy Routing', tags: 'wifi ethernet vpn tailscale wireguard dns proxy' },
        { id: 'bluetooth', name: 'Bluetooth', telem: '2 active', file: '~/.config/sigv/bluetooth.toml', sub: 'Adapter Discovery, Paired Devices & Audio Codecs', tags: 'bluetooth ldac aac sbc audio headphones' },
        { id: 'audio', name: 'Audio', telem: '68%', file: '~/.config/sigv/audio.toml', sub: 'PipeWire Output/Input Faders & Per-App Streams', tags: 'pipewire volume mic speaker overdrive quantum' },
      ],
    },
    {
      group: 'Hardware & Niri',
      items: [
        { id: 'displays', name: 'Displays', telem: '2× 165Hz', file: '~/.config/niri/config.kdl', sub: 'Multi-Monitor Blueprint Topology, Fractional Scale & VRR', tags: 'monitor display resolution refresh vrr scale night light kdl' },
        { id: 'input', name: 'Input & Keybinds', telem: 'US · 拼', file: '~/.config/niri/config.kdl', sub: 'Niri + SIGV Keybinds, Fcitx5 IME & Touchpad Profile', tags: 'keyboard keybind fcitx5 ime touchpad accel pointer' },
        { id: 'power', name: 'Power & Thermal', telem: '88% · Bal', file: '~/.config/sigv/power.toml', sub: 'Power Profiles, 80% Battery Conservation & iGPU RC6 Guard', tags: 'battery power conservation 80% thermal sleep suspend rc6' },
      ],
    },
    {
      group: 'SIGV Shell',
      items: [
        { id: 'appearance', name: 'Appearance', telem: 'OKLCH', file: '~/.config/sigv/theme.toml', sub: 'Wallpaper Corpus, OKLCH 6-Color Chroma, Polarity, Material & Mineral Grain', tags: 'wallpaper oklch color theme dark light blur matte grain font serif' },
        { id: 'surfaces', name: 'Surfaces', telem: 'Form A', file: '~/.config/sigv/bar.toml', sub: 'Floating Bar Form A/B, Two-Stage Lock, Control, Inbox, Media & OSD', tags: 'bar floating rail island lock screen control inbox media osd notify' },
        { id: 'widgets', name: 'Widgets', telem: '3 corner', file: '~/.config/sigv/widgets.toml', sub: 'Standalone Desktop Widgets, Occlusion Auto-Sleep & Panel Slots', tags: 'widget clock solar album agenda occlusion sleep python' },
        { id: 'motion', name: 'Motion & Eco', telem: 'SIGV Expo', file: '~/.config/sigv/motion.toml', sub: 'Zero-Overshoot Cubic-Bezier Personality, Click Snap & Zero-Idle Budget', tags: 'motion bezier animation click wireframe snap expo zero idle' },
      ],
    },
    {
      group: 'System',
      items: [
        { id: 'system', name: 'System & Config', telem: 'Niri 26.04', file: '~/.config/sigv/config.toml', sub: 'Wayland Protocol Diagnostics, Hot-Reload Governance & Backup Export', tags: 'niri wayland ext-background-effect ext-session-lock toml kdl' },
      ],
    },
  ];

  const ALL_DOMAINS = SETTINGS_GROUPS.flatMap(g => g.items);

  const setState = {
    domain: ALL_DOMAINS.some(d => d.id === initP.settingsDomain) ? initP.settingsDomain : 'appearance',
    inspectorOpen: initP.inspector === 'stage' || initP.inspector === 'diff',
    inspectorMode: initP.inspector === 'diff' ? 'diff' : 'stage', // stage | diff
    search: '',
    selectedMon: 'DP-1',
    modified: new Set(),
    values: {
      // Network / BT / Audio
      wifiEnabled: true,
      tailscaleExit: false,
      btDiscoverable: false,
      btCodec: 'LDAC',
      masterVol: 68,
      micGain: 54,
      noiseSuppress: true,
      // Hardware & Niri
      vrrMode: 'on-demand',
      scale: '1.25×',
      nightLight: false,
      accelProfile: 'flat',
      naturalScroll: true,
      powerProfile: 'balanced',
      chargeLimit80: true,
      idleLockMin: '5 min',
      // SIGV Shell
      barForm: 'Form A · Rail',
      barEdge: 'Bottom',
      lockFont: '01 · Editorial Serif',
      lockStage1Micro: false,
      clickEffect: 'C3 · Offset Wireframe Snap',
      widgetStyle: 'Wireframe',
      occlusionSleep: true,
      blurRadius: 26,
      outline1px: true,
      // System
      hotReload: true,
    },
  };

  function markModified(key) {
    setState.modified.add(key);
    V2.pulseMotion('set-edit', 140, 'CONFIG');
  }

  function renderSettingsRail() {
    const host = document.getElementById('setNavScroll');
    if (!host) return;
    const q = setState.search.trim().toLowerCase();

    host.innerHTML = SETTINGS_GROUPS.map(grp => {
      const filtered = grp.items.filter(it => (
        !q || it.name.toLowerCase().includes(q) || it.sub.toLowerCase().includes(q) || it.tags.includes(q)
      ));
      if (!filtered.length) return '';
      return `
        <div class="set-group-title">${grp.group}</div>
        ${filtered.map(it => {
          let telem = it.telem;
          if (it.id === 'appearance') telem = `${V2.currentWall().id} · ${V2.state.pol === 'dark' ? 'Dark' : 'Light'}`;
          if (it.id === 'surfaces') telem = setState.values.barForm.startsWith('Form A') ? 'Form A' : 'Form B';
          if (it.id === 'audio') telem = `${setState.values.masterVol}%`;
          if (it.id === 'motion') telem = (ME.PRESETS[V2.state.motionPreset] || ME.PRESETS.expo).name;
          return `
            <button type="button" class="set-nav-item ${it.id === setState.domain ? 'active' : ''}" data-set-domain="${it.id}">
              <span>${it.name}</span>
              <span class="set-nav-telem num">${telem}</span>
            </button>
          `;
        }).join('')}
      `;
    }).join('');
  }

  function rowSwitch(key, title, desc) {
    const on = !!setState.values[key];
    const mod = setState.modified.has(key) ? 'modified' : '';
    return `
      <div class="set-row ${mod}">
        <div class="set-row-info">
          <div class="set-row-title">${title}</div>
          <div class="set-row-desc">${desc}</div>
        </div>
        <div class="set-row-ctrl">
          <button type="button" class="sw0 ${on ? 'on' : ''}" data-set-toggle="${key}" aria-pressed="${on}"></button>
        </div>
      </div>
    `;
  }

  function rowSeg(key, title, desc, options) {
    const cur = setState.values[key];
    const mod = setState.modified.has(key) ? 'modified' : '';
    return `
      <div class="set-row ${mod}">
        <div class="set-row-info">
          <div class="set-row-title">${title}</div>
          <div class="set-row-desc">${desc}</div>
        </div>
        <div class="set-row-ctrl">
          <div class="seg-group">
            ${options.map(opt => `<button type="button" class="seg-btn ${cur === opt ? 'active' : ''}" data-set-val-key="${key}" data-set-val="${opt}">${opt}</button>`).join('')}
          </div>
        </div>
      </div>
    `;
  }

  function rowFader(key, title, desc, unit, min, max) {
    const val = setState.values[key];
    const pct = Math.max(0, Math.min(100, ((val - min) / (max - min)) * 100));
    const mod = setState.modified.has(key) ? 'modified' : '';
    return `
      <div class="set-row ${mod}">
        <div class="set-row-info">
          <div class="set-row-title">${title}</div>
          <div class="set-row-desc">${desc}</div>
        </div>
        <div class="set-row-ctrl">
          <div class="fader0">
            <div class="fader0-track" data-fader-key="${key}" data-fader-min="${min}" data-fader-max="${max}">
              <div class="fader0-fill" style="width:${pct}%"></div>
              <div class="fader0-blade" style="left:calc(${pct}% - 1px)"></div>
            </div>
            <div class="fader0-val">${val}${unit}</div>
          </div>
        </div>
      </div>
    `;
  }

  function buildDomainContent(id) {
    if (id === 'appearance') {
      const walls = V2.WALLS.slice(0, 8);
      const T = V2.currentTokens();
      const swKeys = [
        ['VIVID', T['sig-vivid']], ['SOFT', T['sig-soft']], ['SEC', T['sig-secondary']],
        ['TER', T['sig-tertiary']], ['BASE', T['surface-base']], ['ELEV', T['surface-elevated']],
      ];
      return `
        <section class="set-section">
          <div class="set-sec-h"><span>Wallpaper &amp; Live OKLCH Chroma Extraction</span><span>${V2.currentWall().id} · ${V2.currentWall().label}</span></div>
          <div class="set-wall-picker">
            ${walls.map((w, i) => `
              <button type="button" class="set-wall-tile ${i === V2.state.wallIdx ? 'active' : ''}" data-set-wall-pick="${i}" style="background-image:url('${w.v2Thumb}')">
                <span class="set-wall-cap">${w.id} · ${w.label}</span>
              </button>
            `).join('')}
          </div>
          <div style="display:grid;grid-template-columns:repeat(6,1fr);gap:6px;margin-top:12px;">
            ${swKeys.map(([k, hex]) => `
              <div style="border:1px solid var(--outline);padding:6px 8px;background:${hex};color:${CL.relLumHex(hex) > 0.30 ? '#0d1016' : '#f7f9fc'};font-family:var(--f-mono);font-size:9.5px;">
                <div>${k}</div><div style="opacity:0.82;">${hex.toUpperCase()}</div>
              </div>
            `).join('')}
          </div>
        </section>

        <section class="set-section">
          <div class="set-sec-h"><span>Surface Polarity, Material &amp; Mineral Grain</span><span>THEME.TOML</span></div>
          <div class="set-row">
            <div class="set-row-info"><div class="set-row-title">Polarity Mode</div><div class="set-row-desc">First-class Dark matte-slate or Light gallery-paper contrast calibration.</div></div>
            <div class="set-row-ctrl"><div class="seg-group">
              <button type="button" class="seg-btn ${V2.state.pol === 'light' ? 'active' : ''}" data-set-global-pol="light">Light</button>
              <button type="button" class="seg-btn ${V2.state.pol === 'dark' ? 'active' : ''}" data-set-global-pol="dark">Dark</button>
            </div></div>
          </div>
          <div class="set-row">
            <div class="set-row-info"><div class="set-row-title">Compositor Surface Material</div><div class="set-row-desc">Single-pass Wayland ext-background-effect blur or zero-blur matte solid.</div></div>
            <div class="set-row-ctrl"><div class="seg-group">
              <button type="button" class="seg-btn ${V2.state.mat === 'blur' ? 'active' : ''}" data-set-global-mat="blur">Frosted Blur</button>
              <button type="button" class="seg-btn ${V2.state.mat === 'matte' ? 'active' : ''}" data-set-global-mat="matte">Matte Solid</button>
            </div></div>
          </div>
          <div class="set-row">
            <div class="set-row-info"><div class="set-row-title">Mineral Film Grain</div><div class="set-row-desc">Static 128×128 R8 shader noise tile (zero SVG filter or idle GPU overhead).</div></div>
            <div class="set-row-ctrl"><div class="seg-group">
              <button type="button" class="seg-btn ${V2.state.grainLevel === 0 ? 'active' : ''}" data-set-global-grain="0">0%</button>
              <button type="button" class="seg-btn ${Math.abs(V2.state.grainLevel - 0.032) < 0.004 ? 'active' : ''}" data-set-global-grain="0.032">3.2%</button>
              <button type="button" class="seg-btn ${Math.abs(V2.state.grainLevel - 0.06) < 0.004 ? 'active' : ''}" data-set-global-grain="0.06">6%</button>
            </div></div>
          </div>
          ${rowFader('blurRadius', 'Compositor Blur Radius', 'Applied once by Niri layer-rule on top-level SIGV surfaces.', 'px', 0, 40)}
          ${rowSwitch('outline1px', 'Polarity-Matched 1px Surface Outline', 'Guards panel edges across bright snow glare and dark terminals.')}
        </section>
      `;
    }

    if (id === 'surfaces') {
      return `
        <section class="set-section">
          <div class="set-sec-h"><span>Floating sigv-bar Architecture</span><span>BAR.TOML</span></div>
          ${rowSeg('barForm', 'Floating Bar Form', 'Form A (Unified Floating Rail) is locked default; Form B exposes live wallpaper between 3 islands.', ['Form A · Rail', 'Form B · Tri'])}
          ${rowSeg('barEdge', 'Screen Anchor Edge', 'Detached floating margin 10px 14px (Bottom/Top) or 14px 10px (Left 48px vertical).', ['Bottom', 'Top', 'Left'])}
        </section>
        <section class="set-section">
          <div class="set-sec-h"><span>Two-Stage Lock Screen (sigv-lock)</span><span>LOCK.TOML</span></div>
          ${rowSeg('lockFont', 'Stage 1 Ambient Clock Font', 'All 6 native fontconfig presets preserved; 01 Editorial Serif locked as default.', ['01 · Editorial Serif', '02 · Arch Serif', '03 · Swiss 200'])}
          ${rowSwitch('lockStage1Micro', 'Show Sparse Stage 1 Micro-Widgets', 'Keep resting lock screen gallery-clean by default, or enable subtle corner weather/now-playing.')}
        </section>
      `;
    }

    if (id === 'widgets') {
      return `
        <section class="set-section">
          <div class="set-sec-h"><span>Standalone Desktop Widgets (sigv-widget-*)</span><span>WIDGETS.TOML</span></div>
          ${rowSeg('widgetStyle', 'Surface Treatment', 'Corner-staggered placement leaves center desktop wallpaper open.', ['Wireframe', 'Frosted', 'Matte'])}
          ${rowSwitch('occlusionSleep', 'Occlusion Auto-Sleep (Zero-Idle Guard)', 'Automatically suspends widget timers and redraws whenever a Niri window covers the surface.')}
        </section>
      `;
    }

    if (id === 'motion') {
      return `
        <section class="set-section">
          <div class="set-sec-h"><span>Zero-Overshoot Motion Personality</span><span>MOTION.TOML</span></div>
          <div class="set-row">
            <div class="set-row-info"><div class="set-row-title">Active Curve Preset</div><div class="set-row-desc">All control points locked y1, y2 ∈ [0, 1] for crisp caliper deceleration.</div></div>
            <div class="set-row-ctrl"><div class="seg-group">
              ${['expo', 'tactical', 'sculptural', 'zero'].map(p => `<button type="button" class="seg-btn ${V2.state.motionPreset === p ? 'active' : ''}" data-set-global-motion="${p}">${ME.PRESETS[p].name.split(' ')[0]}</button>`).join('')}
            </div></div>
          </div>
          ${rowSeg('clickEffect', 'System Button Click Feedback', 'Locked Concept 03 Offset Wireframe Snap (+3px ghost, 5 wgpu quads, 80ms flush snap).', ['C3 · Offset Wireframe Snap', 'Zero Motion'])}
        </section>
      `;
    }

    if (id === 'displays') {
      return `
        <section class="set-section">
          <div class="set-sec-h"><span>Multi-Monitor Orthogonal Blueprint Topology</span><span>NIRI/CONFIG.KDL</span></div>
          <div class="set-disp-canvas">
            <button type="button" class="set-disp-mon ${setState.selectedMon === 'eDP-1' ? 'active' : ''}" data-set-mon="eDP-1" style="width:162px;height:102px;">
              <div class="mono" style="font-size:10px;color:var(--v);">eDP-1 · BUILT-IN</div>
              <div class="mono" style="font-size:10px;color:var(--tx2);">1920×1080 · 144Hz</div>
              <div class="set-disp-bar-mark"></div>
            </button>
            <button type="button" class="set-disp-mon ${setState.selectedMon === 'DP-1' ? 'active' : ''}" data-set-mon="DP-1" style="width:214px;height:122px;">
              <div class="mono" style="font-size:10px;color:var(--v);">DP-1 · PRIMARY ■</div>
              <div class="mono" style="font-size:10px;color:var(--tx2);">2560×1440 · 165Hz · VRR</div>
              <div class="set-disp-bar-mark"></div>
            </button>
          </div>
        </section>
        <section class="set-section">
          <div class="set-sec-h"><span>Selected Output · ${setState.selectedMon}</span><span>OUTPUT KDL</span></div>
          ${rowSeg('scale', 'Fractional Scale Factor', 'Pixel-snapped integer hairline borders preserved across HiDPI scaling.', ['1.0×', '1.25×', '1.5×', '2.0×'])}
          ${rowSeg('vrrMode', 'Variable Refresh Rate (VRR)', 'Niri output variable-refresh-rate policy.', ['off', 'on-demand', 'on'])}
          ${rowSwitch('nightLight', 'Night Light Color Temperature', 'Warm 4200K evening display shift with zero shader overhead.')}
        </section>
      `;
    }

    if (id === 'network') {
      return `
        <section class="set-section">
          <div class="set-sec-h"><span>Wireless &amp; Tunnel Interfaces</span><span>NETWORKMANAGER</span></div>
          ${rowSwitch('wifiEnabled', 'Wi-Fi Radio (Atlas 5G · 1.2 Gbps)', 'Connected via WPA3-SAE on 5GHz Ch.149 · 192.168.1.42/24.')}
          ${rowSwitch('tailscaleExit', 'Tailscale Exit Node Routing', 'Route outbound traffic through wireguard mesh exit node.')}
        </section>
      `;
    }

    if (id === 'bluetooth') {
      return `
        <section class="set-section">
          <div class="set-sec-h"><span>BlueZ Adapter &amp; Codec Negotiation</span><span>BLUEZ</span></div>
          ${rowSwitch('btDiscoverable', 'Adapter Discoverable Mode', 'Temporarily advertise host over Bluetooth LE (auto-disables after 120s).')}
          ${rowSeg('btCodec', 'Preferred Audio Codec', 'Active PipeWire A2DP profile for Sony WH-1000XM5 (Bat 74%).', ['LDAC', 'AAC', 'SBC'])}
        </section>
      `;
    }

    if (id === 'audio') {
      return `
        <section class="set-section">
          <div class="set-sec-h"><span>PipeWire Acoustic Console (48kHz · 256 Quantum)</span><span>PIPEWIRE</span></div>
          ${rowFader('masterVol', 'Master Output · Built-in Speakers', 'Recessed meter fader (>90% transitions blade to --ter overdrive warning).', '%', 0, 100)}
          ${rowFader('micGain', 'Microphone Input Gain', 'Page-scoped Zero-Poll meter; stops sampling immediately when closed.', '%', 0, 100)}
          ${rowSwitch('noiseSuppress', 'RNNoise Voice Suppression Filter', 'Lightweight PipeWire filter-chain node on default capture stream.')}
        </section>
      `;
    }

    if (id === 'input') {
      return `
        <section class="set-section">
          <div class="set-sec-h"><span>Pointer, Touchpad &amp; Fcitx5 IME</span><span>NIRI INPUT</span></div>
          ${rowSeg('accelProfile', 'Pointer Acceleration Profile', 'Raw 1:1 linear precision (Flat) or adaptive curve.', ['flat', 'adaptive'])}
          ${rowSwitch('naturalScroll', 'Touchpad Natural Scrolling', 'Aligned with Niri horizontal column swipe ergonomics.')}
        </section>
      `;
    }

    if (id === 'power') {
      return `
        <section class="set-section">
          <div class="set-sec-h"><span>Battery Health (94%) &amp; iGPU RC6 Conservation</span><span>UPOWER</span></div>
          ${rowSeg('powerProfile', 'Active Power Profile', 'Coordinates CPU EPP governor and thermal envelope.', ['power-saver', 'balanced', 'performance'])}
          ${rowSwitch('chargeLimit80', '80% Battery Conservation Mode', 'Caps AC charge threshold at 80% to preserve Li-Ion cycle longevity.')}
          ${rowSeg('idleLockMin', 'Auto-Lock Inactivity Timeout', 'Engages ext-session-lock-v1 Stage 1 Ambient at 0.0% GPU rest.', ['3 min', '5 min', '10 min', 'Never'])}
        </section>
      `;
    }

    // System & Config
    return `
      <section class="set-section">
        <div class="set-sec-h"><span>Wayland &amp; Niri 26.04 Protocol Verification</span><span>SYSTEM</span></div>
        ${rowSwitch('hotReload', 'Atomic TOML/KDL Hot-Reload', 'Applies edits to running SIGV surfaces within 16ms without restarting Niri.')}
        <div class="set-row">
          <div class="set-row-info"><div class="set-row-title">Compositor Environment</div><div class="set-row-desc">EndeavourOS · Intel Core i7-11800H (UHD Xe + RTX 3060) · Niri 26.04</div></div>
          <div class="set-row-ctrl"><span class="tb-badge">EXT-BG-EFFECT OK</span><span class="tb-badge">SESSION-LOCK OK</span></div>
        </div>
      </section>
    `;
  }

  function buildInspectorHtml() {
    const dom = ALL_DOMAINS.find(d => d.id === setState.domain) || ALL_DOMAINS[0];
    const T = V2.currentTokens();

    if (setState.inspectorMode === 'diff') {
      const isKdl = dom.id === 'displays' || dom.id === 'input';
      const lines = isKdl
        ? [
            { t: `// ${dom.file}`, hl: false },
            { t: `// status: ${setState.modified.size ? setState.modified.size + ' modified · HOT-RELOAD' : 'synced with niri 26.04'}`, hl: false },
            { t: `output "${setState.selectedMon}" {`, hl: false },
            { t: `  mode "${setState.selectedMon === 'DP-1' ? '2560x1440@165.000' : '1920x1080@144.000'}"`, hl: false },
            { t: `  scale ${setState.values.scale.replace('×', '')}`, hl: true },
            { t: `  variable-refresh-rate ${setState.values.vrrMode === 'on-demand' ? 'on-demand=true' : setState.values.vrrMode}`, hl: true },
            { t: `}`, hl: false },
            { t: `input {`, hl: false },
            { t: `  touchpad { ${setState.values.naturalScroll ? 'natural-scroll' : '// standard-scroll'} }`, hl: true },
            { t: `  mouse { accel-profile "${setState.values.accelProfile}" }`, hl: true },
            { t: `}`, hl: false },
          ]
        : [
            { t: `# ${dom.file}`, hl: false },
            { t: `# status: ${setState.modified.size ? setState.modified.size + ' modified · HOT-RELOAD' : 'clean v2 baseline'}`, hl: false },
            { t: `[sigv.v2]`, hl: false },
            { t: `polarity = "${V2.state.pol}"`, hl: true },
            { t: `material = "${V2.state.mat}"`, hl: true },
            { t: `mineral_grain = ${V2.state.grainLevel}`, hl: true },
            { t: `blur_radius_px = ${setState.values.blurRadius}`, hl: false },
            { t: `bar_form = "${setState.values.barForm.startsWith('Form A') ? 'rail-a' : 'tri-island-b'}"`, hl: true },
            { t: `bar_edge = "${setState.values.barEdge.toLowerCase()}"`, hl: false },
            { t: `lock_clock_font = "${setState.values.lockFont}"`, hl: true },
            { t: `click_animation = "offset-wireframe-snap"`, hl: true },
            { t: `motion_preset = "${V2.state.motionPreset}"`, hl: false },
            { t: `widget_occlusion_sleep = ${setState.values.occlusionSleep}`, hl: false },
            { t: `battery_charge_limit_80 = ${setState.values.chargeLimit80}`, hl: false },
          ];
      return `
        <div class="cp-label"><span>Live Config Diff</span><span>${dom.file}</span></div>
        <pre class="set-diff-pre">${lines.map(l => `<span class="diff-line ${l.hl ? 'diff-hl' : ''}">${l.t}</span>`).join('')}</pre>
      `;
    }

    // LIVE STAGE contextual preview
    const preset = ME.PRESETS[V2.state.motionPreset] || ME.PRESETS.expo;
    return `
      <div class="cp-label"><span>Live Context Stage</span><span>${dom.name.toUpperCase()}</span></div>
      <div class="set-live-preview-box" style="background-image:url('${V2.currentWall().v2Thumb}')">
        <div style="position:absolute;left:10px;right:10px;bottom:10px;height:28px;border:1px solid var(--outline);background:var(--base-a);display:flex;align-items:center;justify-content:space-between;padding:0 10px;font-family:var(--f-mono);font-size:9.5px;">
          <span>■ 01 · ${setState.values.barForm.startsWith('Form A') ? 'RAIL A' : 'TRI B'}</span>
          <span style="color:var(--v);">22:14</span>
        </div>
      </div>
      <div class="cp-label" style="margin-top:4px;"><span>Active Motion Curve</span><span>${preset.name} (${preset.enterMs}ms)</span></div>
      <div style="border:1px solid var(--hair-soft);background:var(--base);padding:10px;display:flex;align-items:center;justify-content:center;">
        <svg id="setInspBezierSvg" width="146" height="146" viewBox="0 0 146 146"></svg>
      </div>
      <div class="cp-label"><span>WCAG Worst-Case Contrast</span><span>TONE-LOCKED</span></div>
      <div style="display:grid;grid-template-columns:1fr 1fr;gap:6px;font-family:var(--f-mono);font-size:10px;">
        <div style="padding:8px;border:1px solid var(--hair-soft);background:var(--base);">PRIMARY TEXT<br><b style="color:var(--v);">${T.contrast ? T.contrast.text : '14.0'}:1</b></div>
        <div style="padding:8px;border:1px solid var(--hair-soft);background:var(--base);">VIVID ACCENT<br><b style="color:var(--v);">${T.contrast ? T.contrast.vivid : '5.4'}:1</b></div>
      </div>
    `;
  }

  function renderSettings() {
    const win = document.getElementById('setWindow');
    const titleEl = document.getElementById('setPageTitle');
    const subEl = document.getElementById('setPageSub');
    const contentEl = document.getElementById('setContent');
    const inspBody = document.getElementById('setInspBody');
    const modBadge = document.getElementById('setModBadge');
    if (!win || !contentEl) return;

    const dom = ALL_DOMAINS.find(d => d.id === setState.domain) || ALL_DOMAINS[0];
    win.classList.toggle('inspector-open', setState.inspectorOpen);

    if (titleEl) titleEl.textContent = dom.name;
    if (subEl) subEl.textContent = `${dom.sub}  //  ${dom.file}`;
    if (modBadge) {
      modBadge.classList.toggle('show', setState.modified.size > 0);
      modBadge.textContent = `MODIFIED (${setState.modified.size})`;
    }

    renderSettingsRail();
    contentEl.innerHTML = buildDomainContent(dom.id);
    if (inspBody) {
      inspBody.innerHTML = buildInspectorHtml();
      const bezSvg = document.getElementById('setInspBezierSvg');
      if (bezSvg) {
        const preset = ME.PRESETS[V2.state.motionPreset] || ME.PRESETS.expo;
        ME.renderBezierSvg(bezSvg, preset.enterBezier, preset.exitBezier, 'enter');
      }
    }

    // Sync inspector header buttons
    document.querySelectorAll('[data-set-open-insp]').forEach(b => {
      const m = b.dataset.setOpenInsp;
      b.classList.toggle('active', setState.inspectorOpen && setState.inspectorMode === m);
    });
    document.querySelectorAll('[data-set-insp-tab]').forEach(b => {
      b.classList.toggle('active', setState.inspectorMode === b.dataset.setInspTab);
    });
  }

  /* ========================================================================
     TAB 09: V1 -> V2 EXISTING POPOVER VISUAL ALIGNMENT PREVIEW
     ======================================================================== */
  function renderParityStage() {
    const stage = document.getElementById('parityStage');
    if (stage) {
      stage.style.backgroundImage = `url("${V2.currentWall().v2Path}")`;
    }
    const bar = document.getElementById('parityBarHost');
    if (bar) {
      const T = V2.currentTokens();
      bar.innerHTML = `
        <div class="fbar-rail">
          <div class="fbar-zone-l">
            <span class="fb-btn fb-start">󰣇</span><span class="fb-sep"></span>
            <div class="fb-vernier">
              <span class="fb-ws occ active"><span class="fb-ws-tick"></span><span class="fb-ws-num">01</span></span>
              <span class="fb-ws occ"><span class="fb-ws-tick"></span></span>
              <span class="fb-ws occ"><span class="fb-ws-tick"></span></span>
              <span class="fb-ws"><span class="fb-ws-tick"></span></span>
              <span class="fb-ws occ"><span class="fb-ws-tick"></span></span>
            </div>
            <span class="fb-sep"></span>
            <div class="fb-win"><span class="fb-win-app">Zed</span><span class="fb-win-title">sigv-v2 · parity</span></div>
          </div>
          <div class="fbar-zone-c">
            <div class="fb-media" style="--alb-v:${T['sig-vivid']};--alb-tint:var(--tint);">
              <span class="fb-media-eq"><i style="height:7px"></i><i style="height:12px"></i><i style="height:8px"></i></span>
              <span class="fb-media-txt"><span class="fb-media-song">AerAir — Boundless</span></span>
              <span class="fb-media-prog"><span style="width:62%"></span></span>
            </div>
          </div>
          <div class="fbar-zone-r">
            <span class="fb-btn fb-ime">拼</span><span class="fb-sep"></span>
            <span class="fb-btn fb-ctrl active"><span>68%</span><span>88%</span></span><span class="fb-sep"></span>
            <span class="fb-btn fb-clock active"><span>22:14</span><span class="reg-sq sm"></span></span>
          </div>
        </div>
      `;
    }
  }

  /* ========================================================================
     EVENT BINDINGS & BOOT
     ======================================================================== */
  function initRound3() {
    // Dashboard Controls
    document.querySelectorAll('[data-dash-bg]').forEach(b => {
      b.addEventListener('click', () => {
        dashState.bgMode = b.dataset.dashBg;
        renderDashboard();
      });
    });

    const dashToggleBtn = document.getElementById('dashToggleOpenBtn');
    const dashReopenBtn = document.getElementById('dashReopenBtn');
    function toggleDashboardDismiss() {
      dashState.dismissed = !dashState.dismissed;
      V2.pulseMotion('dash-toggle', dashState.dismissed ? 155 : 200, 'DASHBOARD');
      renderDashboard();
    }
    if (dashToggleBtn) dashToggleBtn.addEventListener('click', toggleDashboardDismiss);
    if (dashReopenBtn) dashReopenBtn.addEventListener('click', toggleDashboardDismiss);

    const dashPrev = document.getElementById('dashPrevBtn');
    const dashPlay = document.getElementById('dashPlayBtn');
    const dashNext = document.getElementById('dashNextBtn');
    const dashPulse = document.getElementById('dashPulseFftBtn');
    if (dashPrev) dashPrev.addEventListener('click', () => {
      dashState.trackIdx = (dashState.trackIdx - 1 + DASH_TRACKS.length) % DASH_TRACKS.length;
      V2.pulseMotion('dash-track', 160, 'ALBUM CHROMA');
      renderDashboard();
    });
    if (dashNext) dashNext.addEventListener('click', () => {
      dashState.trackIdx = (dashState.trackIdx + 1) % DASH_TRACKS.length;
      V2.pulseMotion('dash-track', 160, 'ALBUM CHROMA');
      renderDashboard();
    });
    if (dashPlay) dashPlay.addEventListener('click', () => {
      dashState.paused = !dashState.paused;
      V2.pulseMotion('dash-play', 160, dashState.paused ? 'ZERO-IDLE' : 'FFT');
      renderDashboard();
    });
    if (dashPulse) dashPulse.addEventListener('click', () => {
      dashState.paused = false;
      dashState.fftPhase += 1;
      V2.pulseMotion('dash-fft', 160, 'FFT STEP');
      renderDashboard();
    });

    document.querySelectorAll('[data-dash-ws]').forEach(b => {
      b.addEventListener('click', () => {
        dashState.activeWs = b.dataset.dashWs;
        V2.pulseMotion('dash-ws', 140, 'NIRI WS');
        renderDashboard();
      });
    });
    document.querySelectorAll('[data-dash-tog]').forEach(b => {
      b.addEventListener('click', () => {
        const k = b.dataset.dashTog;
        dashState.toggles[k] = !dashState.toggles[k];
        V2.pulseMotion('dash-tog', 140, k.toUpperCase());
        renderDashboard();
      });
    });

    // Hovering any Dashboard module illuminates its connected 1px orthogonal SVG links
    const dashLinks = document.querySelectorAll('#dashConnSvg line');
    document.querySelectorAll('.dash-mod').forEach(mod => {
      const ids = (mod.dataset.links || '').split(',').filter(Boolean);
      mod.addEventListener('mouseenter', () => {
        dashLinks.forEach(l => l.classList.toggle('lit', ids.includes(l.id)));
      });
      mod.addEventListener('mouseleave', () => {
        dashLinks.forEach(l => l.classList.remove('lit'));
      });
    });

    // Settings v2 Events
    const setNav = document.getElementById('setNavScroll');
    if (setNav) {
      setNav.addEventListener('click', e => {
        const btn = e.target.closest('[data-set-domain]');
        if (!btn) return;
        setState.domain = btn.dataset.setDomain;
        V2.pulseMotion('set-nav', 140, 'SETTINGS');
        renderSettings();
      });
    }

    const setSearch = document.getElementById('setSearchInput');
    if (setSearch) {
      setSearch.addEventListener('input', () => {
        setState.search = setSearch.value;
        renderSettingsRail();
      });
      setSearch.addEventListener('keydown', e => {
        if (e.key === 'Enter') {
          const first = document.querySelector('#setNavScroll [data-set-domain]');
          if (first) {
            setState.domain = first.dataset.setDomain;
            renderSettings();
          }
        }
      });
    }

    // Ctrl+K focuses Settings Search when in Tab 08
    document.addEventListener('keydown', e => {
      if (V2.state.tab === 'r3-settings' && (e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        if (setSearch) setSearch.focus();
      }
    });

    // Inspector open/switch/collapse controls
    document.querySelectorAll('[data-set-open-insp]').forEach(b => {
      b.addEventListener('click', () => {
        const mode = b.dataset.setOpenInsp;
        if (setState.inspectorOpen && setState.inspectorMode === mode) {
          setState.inspectorOpen = false;
        } else {
          setState.inspectorOpen = true;
          setState.inspectorMode = mode;
        }
        V2.pulseMotion('set-insp', setState.inspectorOpen ? 200 : 155, 'INSPECTOR');
        renderSettings();
      });
    });
    document.querySelectorAll('[data-set-insp-tab]').forEach(b => {
      b.addEventListener('click', () => {
        setState.inspectorMode = b.dataset.setInspTab;
        renderSettings();
      });
    });
    const inspClose = document.getElementById('setInspCollapse');
    if (inspClose) inspClose.addEventListener('click', () => {
      setState.inspectorOpen = false;
      V2.pulseMotion('set-insp-close', 155, 'INSPECTOR');
      renderSettings();
    });

    // Delegated interactive controls inside Settings Canvas
    const setContent = document.getElementById('setContent');
    if (setContent) {
      setContent.addEventListener('click', e => {
        const tog = e.target.closest('[data-set-toggle]');
        if (tog) {
          const k = tog.dataset.setToggle;
          setState.values[k] = !setState.values[k];
          markModified(k);
          renderSettings();
          return;
        }
        const seg = e.target.closest('[data-set-val-key]');
        if (seg) {
          const k = seg.dataset.setValKey;
          setState.values[k] = seg.dataset.setVal;
          markModified(k);
          renderSettings();
          return;
        }
        const wp = e.target.closest('[data-set-wall-pick]');
        if (wp) {
          V2.setWallByIndex(Number(wp.dataset.setWallPick));
          markModified('wallpaper');
          return;
        }
        const gpol = e.target.closest('[data-set-global-pol]');
        if (gpol) { V2.setPolarity(gpol.dataset.setGlobalPol); markModified('polarity'); return; }
        const gmat = e.target.closest('[data-set-global-mat]');
        if (gmat) { V2.setMaterial(gmat.dataset.setGlobalMat); markModified('material'); return; }
        const ggr = e.target.closest('[data-set-global-grain]');
        if (ggr) { V2.setGrainLevel(Number(ggr.dataset.setGlobalGrain)); markModified('grain'); return; }
        const gmot = e.target.closest('[data-set-global-motion]');
        if (gmot) { V2.setMotionPreset(gmot.dataset.setGlobalMotion); markModified('motion'); return; }
        const mon = e.target.closest('[data-set-mon]');
        if (mon) { setState.selectedMon = mon.dataset.setMon; renderSettings(); return; }
      });

      // Interactive Recessed Meter Fader click/drag
      setContent.addEventListener('pointerdown', e => {
        const track = e.target.closest('.fader0-track');
        if (!track) return;
        const k = track.dataset.faderKey;
        const min = Number(track.dataset.faderMin);
        const max = Number(track.dataset.faderMax);
        const update = ev => {
          const r = track.getBoundingClientRect();
          const t = Math.max(0, Math.min(1, (ev.clientX - r.left) / r.width));
          setState.values[k] = Math.round(min + t * (max - min));
          markModified(k);
          renderSettings();
        };
        update(e);
      });
    }

    // Parity Preview interactive tiles
    const pStage = document.getElementById('parityStage');
    if (pStage) {
      pStage.addEventListener('click', e => {
        const tile = e.target.closest('.p-tile');
        if (!tile) return;
        tile.classList.toggle('on');
        V2.pulseMotion('parity-tile', 140, 'C3 SNAP');
      });
    }

    /* ======================================================================
       TAB 09: SIGV-LAUNCHER V2 (660PX EDITORIAL COMMAND DECK)
       ====================================================================== */
    const LC_PINNED = [
      { id: 'zed', name: 'Zed', glyph: 'ZD', sub: 'Code Editor · WS 01', ws: 'WS 01' },
      { id: 'foot', name: 'Foot', glyph: 'FT', sub: 'Wayland Terminal · WS 02', ws: 'WS 02' },
      { id: 'firefox', name: 'Firefox', glyph: 'FX', sub: 'Web Browser', ws: '' },
      { id: 'settings', name: 'Settings v2', glyph: 'SG', sub: 'SIGV Control Center', ws: '' },
    ];

    const LC_APPS = [
      { id: 'zed', name: 'Zed Editor', glyph: 'ZD', sub: 'Rust / TypeScript IDE · crates/sigv-render/quad.wgsl', ws: 'WS 01 · RUNNING' },
      { id: 'foot', name: 'Foot Terminal', glyph: 'FT', sub: 'Fast Wayland Terminal · cargo test --workspace', ws: 'WS 02 · RUNNING' },
      { id: 'chromium', name: 'Chromium', glyph: 'CR', sub: 'Web Browser · SIGV v2 Design Lab', ws: 'WS 03 · RUNNING' },
      { id: 'alacritty', name: 'Alacritty', glyph: 'AL', sub: 'GPU Terminal Emulator · niri msg outputs', ws: 'WS 05 · RUNNING' },
      { id: 'spotify', name: 'Spotify', glyph: 'SP', sub: 'Music Streaming · Per-Track Album Chroma', ws: 'WS 06 · RUNNING' },
      { id: 'settings', name: 'SIGV Settings v2', glyph: 'SG', sub: 'Desktop Control Center · 11 Domains', ws: '' },
      { id: 'firefox', name: 'Firefox Developer', glyph: 'FX', sub: 'Wayland Native Browser', ws: '' },
      { id: 'blender', name: 'Blender 4.x', glyph: 'BL', sub: '3D Modeling & Shader Authoring', ws: '' },
    ];

    const LC_COMMANDS = [
      { id: 'cmd-dash', name: 'Toggle Spatial Dashboard', glyph: '>', sub: 'sigv dashboard toggle · 12-Col Swiss Overlay', key: 'Mod+A' },
      { id: 'cmd-lock', name: 'Lock Session (Stage 1 Ambient)', glyph: '>', sub: 'sigv lock --stage1 · ext-session-lock-v1', key: 'Mod+L' },
      { id: 'cmd-bar', name: 'Switch Bar Form (Rail A ↔ Tri-Island B)', glyph: '>', sub: 'sigv bar toggle-form · 38px floating', key: 'Mod+B' },
      { id: 'cmd-chroma', name: 'Re-Extract Live OKLCH Wallpaper Chroma', glyph: '>', sub: 'sigv chroma reload · 6-color WCAG lock', key: 'Mod+C' },
      { id: 'cmd-over', name: 'Niri Overview Mode', glyph: '>', sub: 'niri msg action toggle-overview', key: 'Mod+O' },
      { id: 'cmd-col', name: 'Consume Window into Column', glyph: '>', sub: 'niri msg action consume-window-into-column', key: 'Mod+,' },
    ];

    const LC_FILES = [
      { id: 'f-theme', name: 'theme.toml', glyph: '~', sub: '~/.config/sigv/theme.toml · OKLCH & Mineral Grain', key: '1.4 KB' },
      { id: 'f-bar', name: 'bar.toml', glyph: '~', sub: '~/.config/sigv/bar.toml · Floating Form A/B & Vernier', key: '0.9 KB' },
      { id: 'f-niri', name: 'config.kdl', glyph: '~', sub: '~/.config/niri/config.kdl · Outputs, Blur & Keybinds', key: '6.2 KB' },
      { id: 'f-quad', name: 'quad.wgsl', glyph: '~', sub: 'crates/sigv-render/src/quad.wgsl · 0px Instanced Quad', key: '3.8 KB' },
      { id: 'f-brief', name: 'V2_DESIGN_BRIEF.md', glyph: '~', sub: 'design/V2_DESIGN_BRIEF.md · v2 Evolution Contract', key: '14.7 KB' },
    ];

    const lcState = {
      open: true,
      mode: ['apps', 'commands', 'calc', 'files'].includes(initP.lcMode) ? initP.lcMode : 'apps',
      query: initP.lcQuery || '',
      selIdx: 0,
    };

    // Pure arithmetic expression evaluator (no eval/Function; supports + - * / ( ) unary -)
    function safeEvalMath(expr) {
      const s = (expr || '').replace(/\s+/g, '');
      if (!s || !/^[0-9+\-*/().]+$/.test(s)) return null;
      let i = 0;
      function parseExpr() {
        let v = parseTerm();
        while (i < s.length && (s[i] === '+' || s[i] === '-')) {
          const op = s[i++];
          const r = parseTerm();
          v = op === '+' ? v + r : v - r;
        }
        return v;
      }
      function parseTerm() {
        let v = parseFactor();
        while (i < s.length && (s[i] === '*' || s[i] === '/')) {
          const op = s[i++];
          const r = parseFactor();
          v = op === '*' ? v * r : (r === 0 ? NaN : v / r);
        }
        return v;
      }
      function parseFactor() {
        if (s[i] === '-') { i++; return -parseFactor(); }
        if (s[i] === '+') { i++; return parseFactor(); }
        if (s[i] === '(') {
          i++;
          const v = parseExpr();
          if (s[i] !== ')') return NaN;
          i++;
          return v;
        }
        const start = i;
        while (i < s.length && /[0-9.]/.test(s[i])) i++;
        if (start === i) return NaN;
        return Number(s.slice(start, i));
      }
      const res = parseExpr();
      if (i !== s.length || !Number.isFinite(res)) return null;
      return res;
    }

    function showLauncherToast(msg) {
      const toast = document.getElementById('lc2Toast');
      const txt = document.getElementById('lc2ToastText');
      if (!toast || !txt) return;
      txt.textContent = msg;
      toast.classList.add('show');
      clearTimeout(showLauncherToast._tid);
      showLauncherToast._tid = setTimeout(() => toast.classList.remove('show'), 2200);
    }

    function getLauncherItems() {
      const q = lcState.query.trim().toLowerCase();
      if (lcState.mode === 'commands') {
        return LC_COMMANDS.filter(c => !q || c.name.toLowerCase().includes(q) || c.sub.toLowerCase().includes(q));
      }
      if (lcState.mode === 'files') {
        return LC_FILES.filter(f => !q || f.name.toLowerCase().includes(q) || f.sub.toLowerCase().includes(q));
      }
      if (lcState.mode === 'apps') {
        return LC_APPS.filter(a => !q || a.name.toLowerCase().includes(q) || a.sub.toLowerCase().includes(q));
      }
      return [];
    }

    function renderLauncherBar() {
      const bar = document.getElementById('lc2BarHost');
      if (!bar) return;
      const T = V2.currentTokens();
      bar.innerHTML = `
        <div class="fbar-rail">
          <div class="fbar-zone-l">
            <button type="button" class="fb-btn fb-start ${lcState.open ? 'active' : ''}" id="lc2BarStartBtn" title="Toggle sigv-launcher (Mod+D)">󰣇</button>
            <span class="fb-sep"></span>
            <div class="fb-vernier">
              <span class="fb-ws occ active"><span class="fb-ws-tick"></span><span class="fb-ws-num">01</span></span>
              <span class="fb-ws occ"><span class="fb-ws-tick"></span></span>
              <span class="fb-ws occ"><span class="fb-ws-tick"></span></span>
              <span class="fb-ws"><span class="fb-ws-tick"></span></span>
              <span class="fb-ws occ"><span class="fb-ws-tick"></span></span>
            </div>
            <span class="fb-sep"></span>
            <div class="fb-win"><span class="fb-win-app">Zed</span><span class="fb-win-title">crates/sigv-render/src/quad.wgsl</span></div>
          </div>
          <div class="fbar-zone-c">
            <div class="fb-media" style="--alb-v:${T['sig-vivid']};--alb-tint:var(--tint);">
              <span class="fb-media-eq"><i style="height:7px"></i><i style="height:12px"></i><i style="height:8px"></i></span>
              <span class="fb-media-txt"><span class="fb-media-song">AerAir — Boundless</span></span>
              <span class="fb-media-prog"><span style="width:62%"></span></span>
            </div>
          </div>
          <div class="fbar-zone-r">
            <span class="fb-btn fb-ime">拼</span><span class="fb-sep"></span>
            <span class="fb-btn fb-ctrl"><span>68%</span><span>88%</span></span><span class="fb-sep"></span>
            <span class="fb-btn fb-clock"><span>22:14</span><span class="reg-sq sm"></span></span>
          </div>
        </div>
      `;
      const startBtn = document.getElementById('lc2BarStartBtn');
      if (startBtn) {
        startBtn.addEventListener('click', () => {
          lcState.open = !lcState.open;
          V2.pulseMotion('lc-toggle', lcState.open ? 200 : 155, 'LAUNCHER');
          renderLauncher();
        });
      }
    }

    function renderLauncher() {
      const stage = document.getElementById('lc2Stage');
      const body = document.getElementById('lc2Body');
      const pfx = document.getElementById('lc2Pfx');
      const inp = document.getElementById('lc2Input');
      const hitMeta = document.getElementById('lc2HitMeta');
      const footMode = document.getElementById('lc2FootMode');
      if (!stage || !body) return;

      stage.style.backgroundImage = `url("${V2.currentWall().v2Path}")`;
      stage.classList.toggle('is-closed', !lcState.open);

      const pfxMap = { apps: '/', commands: '>', calc: '=', files: '~' };
      const phMap = {
        apps: 'Search applications, workspaces...',
        commands: 'Run Niri IPC or SIGV command...',
        calc: 'e.g. 1920 / 16 * 9',
        files: 'Jump to config or project path...',
      };
      if (pfx) pfx.textContent = pfxMap[lcState.mode] || '/';
      if (inp) {
        if (inp.value !== lcState.query) inp.value = lcState.query;
        inp.placeholder = phMap[lcState.mode] || '';
      }

      document.querySelectorAll('[data-lc-mode]').forEach(b => {
        b.classList.toggle('active', b.dataset.lcMode === lcState.mode);
      });

      if (lcState.mode === 'calc') {
        const expr = lcState.query.trim() || '1920 / 16 * 9';
        const val = safeEvalMath(expr);
        const formatted = val === null ? '—' : (Number.isInteger(val) ? String(val) : Number(val.toFixed(4)).toString());
        const intVal = val !== null ? Math.trunc(val) : 0;
        const hexStr = val !== null ? '0x' + (intVal >>> 0).toString(16).toUpperCase() : '—';
        const binStr = val !== null && Math.abs(intVal) < 65536 ? '0b' + (intVal >>> 0).toString(2) : '—';
        if (hitMeta) hitMeta.innerHTML = '<span>PRECISION CALC</span><span class="lc2-keycap">ESC</span>';
        if (footMode) footMode.textContent = 'CALC · 0MS EVAL';
        body.innerHTML = `
          <div class="lc2-calc-panel">
            <div class="lc2-calc-expr">${expr} =</div>
            <div class="lc2-calc-res">${formatted}</div>
            <div class="lc2-calc-meta">
              <div><span>HEXADECIMAL</span><b class="num">${hexStr}</b></div>
              <div><span>BINARY</span><b class="num">${binStr}</b></div>
              <div><span>ACTION</span><b>↵ COPY TO CLIPBOARD</b></div>
            </div>
          </div>
        `;
      } else {
        const items = getLauncherItems();
        lcState.selIdx = Math.max(0, Math.min(Math.max(0, items.length - 1), lcState.selIdx));
        if (hitMeta) hitMeta.innerHTML = `<span class="num">${items.length} MATCHES</span><span class="lc2-keycap">ESC</span>`;
        if (footMode) footMode.textContent = `${lcState.mode.toUpperCase()} · 0MS TYPING STAGGER`;

        const showPins = lcState.mode === 'apps' && lcState.query.trim() === '';
        const visibleItems = showPins ? items.slice(0, 3) : items;
        const pinsHtml = showPins ? `
          <div class="lc2-sec-label"><span>Pinned Quick Launch</span><span>CONCEPT 03 SNAP</span></div>
          <div class="lc2-pins">
            ${LC_PINNED.map((p, idx) => `
              <span class="v2-c3-wrap sm">
                <button type="button" class="lc2-pin ${idx === 0 ? 'sel' : ''}" data-lc-exec="${p.name}">
                  <div class="lc2-pin-top">
                    <span class="mono" style="font-size:11px;font-weight:500;">${p.glyph}</span>
                    ${idx === 0 ? '<span class="reg-sq sm"></span>' : ''}
                  </div>
                  <div class="lc2-pin-name">${p.name}</div>
                </button>
              </span>
            `).join('')}
          </div>
          <div class="lc2-sec-label"><span>Active &amp; Recent on Niri</span><span>FLUSH 2PX SIGNAL BLADE</span></div>
        ` : '';

        const listRows = visibleItems.length
          ? visibleItems.map((it, idx) => `
              <button type="button" class="lc2-row ${idx === lcState.selIdx ? 'sel' : ''}" data-lc-idx="${idx}" data-lc-exec="${it.name}">
                <div class="lc2-row-l">
                  <span class="lc2-glyph">${it.glyph}</span>
                  <div class="lc2-row-copy">
                    <div class="lc2-row-title">${it.name}</div>
                    <div class="lc2-row-sub">${it.sub}</div>
                  </div>
                </div>
                <div class="lc2-row-r">
                  ${it.ws ? `<span class="lc2-ws-tag">${it.ws}</span>` : ''}
                  ${it.key ? `<span class="lc2-keycap">${it.key}</span>` : ''}
                  ${idx === lcState.selIdx ? `<span class="lc2-keycap">${it.ws ? '↵ Focus' : '↵ Open'}</span>` : ''}
                </div>
              </button>
            `).join('')
          : `<div style="padding:36px 24px;text-align:center;font-family:var(--f-mono);font-size:11px;color:var(--tx3);">NO MATCHES FOR "${lcState.query.toUpperCase()}"</div>`;

        body.innerHTML = `${pinsHtml}<div class="lc2-list">${listRows}</div>`;
      }

      renderLauncherBar();
    }

    // Bind Launcher v2 Interactions
    const lcModes = ['apps', 'commands', 'calc', 'files'];
    document.querySelectorAll('[data-lc-mode]').forEach(b => {
      b.addEventListener('click', () => {
        lcState.mode = b.dataset.lcMode;
        lcState.selIdx = 0;
        if (lcState.mode === 'calc' && !lcState.query) lcState.query = '1920 / 16 * 9';
        else if (lcState.mode !== 'calc' && lcState.query === '1920 / 16 * 9') lcState.query = '';
        V2.pulseMotion('lc-mode', 160, 'PIVOT');
        renderLauncher();
      });
    });

    const lcInput = document.getElementById('lc2Input');
    if (lcInput) {
      lcInput.addEventListener('input', () => {
        let v = lcInput.value;
        if (v.startsWith('>')) { lcState.mode = 'commands'; v = v.slice(1).trimStart(); }
        else if (v.startsWith('=')) { lcState.mode = 'calc'; v = v.slice(1).trimStart(); }
        else if (v.startsWith('~')) { lcState.mode = 'files'; v = v.slice(1).trimStart(); }
        lcState.query = v;
        lcState.selIdx = 0;
        renderLauncher();
      });
      lcInput.addEventListener('keydown', e => {
        if (e.key === 'Tab') {
          e.preventDefault();
          const next = (lcModes.indexOf(lcState.mode) + 1) % lcModes.length;
          lcState.mode = lcModes[next];
          lcState.selIdx = 0;
          V2.pulseMotion('lc-tab', 160, 'PIVOT');
          renderLauncher();
        } else if (e.key === 'ArrowDown') {
          e.preventDefault();
          lcState.selIdx += 1;
          renderLauncher();
        } else if (e.key === 'ArrowUp') {
          e.preventDefault();
          lcState.selIdx = Math.max(0, lcState.selIdx - 1);
          renderLauncher();
        } else if (e.key === 'Enter') {
          e.preventDefault();
          if (lcState.mode === 'calc') {
            const val = safeEvalMath(lcState.query.trim() || '1920 / 16 * 9');
            showLauncherToast(`COPIED RESULT · ${val !== null ? val : 'INVALID'}`);
          } else {
            const items = getLauncherItems();
            const pick = items[lcState.selIdx];
            if (pick) showLauncherToast(`${e.ctrlKey ? 'NEW NIRI COLUMN' : 'EXECUTED'} · ${pick.name.toUpperCase()}`);
          }
          V2.pulseMotion('lc-exec', 160, 'LAUNCH');
        } else if (e.key === 'Escape') {
          e.preventDefault();
          lcState.open = false;
          V2.pulseMotion('lc-esc', 155, 'LAUNCHER');
          renderLauncher();
        }
      });
    }

    const lcBody = document.getElementById('lc2Body');
    if (lcBody) {
      lcBody.addEventListener('click', e => {
        const execBtn = e.target.closest('[data-lc-exec]');
        if (!execBtn) return;
        if (execBtn.dataset.lcIdx !== undefined) lcState.selIdx = Number(execBtn.dataset.lcIdx);
        showLauncherToast(`LAUNCHED · ${execBtn.dataset.lcExec.toUpperCase()}`);
        V2.pulseMotion('lc-click', 160, 'LAUNCH');
        renderLauncher();
      });
    }

    const lcToggleBtn = document.getElementById('lc2ToggleBtn');
    if (lcToggleBtn) {
      lcToggleBtn.addEventListener('click', () => {
        lcState.open = !lcState.open;
        V2.pulseMotion('lc-toggle', lcState.open ? 200 : 155, 'LAUNCHER');
        renderLauncher();
        if (lcState.open && lcInput) lcInput.focus();
      });
    }

    const lcQuickSearch = document.getElementById('lc2DemoSearchBtn');
    if (lcQuickSearch) {
      lcQuickSearch.addEventListener('click', () => {
        lcState.open = true;
        lcState.mode = 'apps';
        lcState.query = 'sigv';
        lcState.selIdx = 0;
        renderLauncher();
      });
    }

    V2.subscribe(() => {
      renderDashboard();
      renderSettings();
      renderParityStage();
      renderLauncher();
    });

    renderDashboard();
    renderSettings();
    renderParityStage();
    renderLauncher();
  }

  document.addEventListener('DOMContentLoaded', initRound3);
})();
