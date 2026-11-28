/* ==========================================================================
   SIGV // Stage 2 — Interactive Desktop Simulation & Motion Lab Runtime
   Implements all 8 locked v1.0 Shell surfaces, live PipeWire 32-band FFT,
   zero-poll telemetry, safe math evaluator, draggable mock windows,
   day/night geometric weather, and edge-adaptive Win8 non-linear motion.
   ========================================================================== */
(function () {
  'use strict';

  const CL = window.SIGV_CHROMA_LIVE;
  const ME = window.SIGV_MOTION;

  /* ---------------------------------------------------------------- Icons (1.5px Square Miter) */
  const P = {
    wifi: '<path d="M1.5 6.25 8 2l6.5 4.25M4.25 9.25 8 6.75l3.75 2.5"/><rect class="f" x="7" y="11.5" width="2" height="2"/>',
    bt: '<path d="M4.5 4.75 11.25 10.75 8 13.75V2.25l3.25 3-6.75 6"/>',
    perf: '<path d="M9.5 1.75 3.75 9h4.5l-1.5 5.25L12.5 7H8z"/>',
    night: '<path d="M11.25 2.5H6.5l-3 3v5l3 3h4.75L8.75 11V5z"/>',
    dnd: '<rect x="2.25" y="2.25" width="11.5" height="11.5"/><path d="M5 8h6"/>',
    mic: '<rect x="6" y="1.75" width="4" height="7.5"/><path d="M3.5 7v2.5l2 2h5l2-2V7M8 11.5v2.75M5.25 14.25h5.5"/>',
    micoff: '<rect x="6" y="1.75" width="4" height="7.5"/><path d="M3.5 7v2.5l2 2h5l2-2V7M8 11.5v2.75M5.25 14.25h5.5M2 2l12 12"/>',
    vol: '<path d="M2 6h3l4-3.25v10.5L5 10H2z"/><path d="M11 5.5 12.5 8 11 10.5M13 3.5 15 8l-2 4.5"/>',
    mute: '<path d="M2 6h3l4-3.25v10.5L5 10H2z"/><path d="M11 6l4 4M15 6l-4 4"/>',
    bri: '<rect x="5.25" y="5.25" width="5.5" height="5.5"/><path d="M8 1v2M8 13v2M1 8h2M13 8h2M3 3l1.25 1.25M11.75 11.75 13 13M13 3l-1.25 1.25M4.25 11.75 3 13"/>',
    bat: '<rect x="1.75" y="4.75" width="11.5" height="6.5"/><rect class="f" x="13.25" y="6.5" width="1.5" height="3"/><rect class="f" x="3.5" y="6.5" width="7.25" height="3"/>',
    lock: '<rect x="2.75" y="7.25" width="10.5" height="7"/><path d="M5 7.25v-3l1.5-2h3l1.5 2v3"/>',
    suspend: '<rect x="2.25" y="2.25" width="11.5" height="11.5"/><rect class="f" x="3" y="8" width="10" height="5"/>',
    reboot: '<path d="M13.25 8.5v4.75H2.75V2.75H9"/><path class="f" d="M8.5 0.5 12 3 8.5 5.5z"/>',
    power: '<path d="M8 1.5v6M5.25 3.25h-2.5v10h10.5v-10h-2.5"/>',
    search: '<rect x="2.25" y="2.25" width="8" height="8"/><path d="M10.25 10.25 14 14"/>',
    term: '<rect x="1.75" y="2.75" width="12.5" height="10.5"/><path d="M4.5 6 7 8l-2.5 2M8.5 10.5h3"/>',
    code: '<path d="M5.5 4 1.75 8l3.75 4M10.5 4l3.75 4-3.75 4M9.5 2.5l-3 11"/>',
    globe: '<path d="M8 1.5 14.5 8 8 14.5 1.5 8zM1.5 8h13M8 1.5 5.25 8 8 14.5 10.75 8z"/>',
    folder: '<path d="M1.75 3.25h4.5l1.5 1.5h6.5v8.5H1.75z"/>',
    gear: '<path d="M5.5 1.75h5l3.75 3.75v5l-3.75 3.75h-5L1.75 10.5v-5z"/><rect x="6" y="6" width="4" height="4"/>',
    calc: '<rect x="2.75" y="1.75" width="10.5" height="12.5"/><path d="M5 4.75h6"/><rect class="f" x="4.5" y="7.5" width="2" height="2"/><rect class="f" x="7" y="7.5" width="2" height="2"/><rect class="f" x="9.5" y="7.5" width="2" height="2"/><rect class="f" x="4.5" y="10.5" width="2" height="2"/><rect class="f" x="7" y="10.5" width="2" height="2"/><rect class="f" x="9.5" y="10.5" width="2" height="2"/>',
    chat: '<path d="M1.75 2.25h12.5v8.5H7l-3 3v-3H1.75z"/>',
    close: '<path d="M4 4l8 8M12 4l-8 8"/>',
    prev: '<path class="f" d="M12.5 3v10L5.5 8z"/><rect class="f" x="3" y="3" width="1.75" height="10"/>',
    next: '<path class="f" d="M3.5 3v10l7-5z"/><rect class="f" x="11.25" y="3" width="1.75" height="10"/>',
    play: '<path class="f" d="M4 2.5v11L13 8z"/>',
    pause: '<rect class="f" x="4" y="3" width="3" height="10"/><rect class="f" x="9" y="3" width="3" height="10"/>',
    arrow: '<path d="M2.5 8h11M9.5 4l4 4-4 4"/>',
    chevUp: '<path d="M3.5 10.5 8 6l4.5 4.5"/>',
    chevDown: '<path d="M3.5 5.5 8 10l4.5-4.5"/>',
    chevLeft: '<path d="M10 3.5 5.5 8 10 12.5"/>',
    chevRight: '<path d="M6 3.5 10.5 8 6 12.5"/>',
    cmd: '<path d="M2 3.5 6.5 8 2 12.5M8 12.5h6"/>',
    dl: '<path d="M8 1.75v8.5M4.5 7 8 10.5 11.5 7M2 14.25h12"/>',
    proxy: '<path d="M8 1.5 14 5v6l-6 3.5L2 11V5z"/><path d="M5.5 8h5M8 5.5v5"/>',
    vpn: '<path d="M8 1.5 13.5 4v4.5L8 14.5 2.5 8.5V4z"/><rect class="f" x="7" y="6.5" width="2" height="3.5"/>',
    sync: '<path d="M13 7.5V3H8.5M3 8.5V13h4.5M3 7.5 7.5 3M13 8.5 8.5 13"/>',
    clip: '<rect x="3" y="3" width="10" height="11"/><rect x="5.5" y="1.5" width="5" height="2.5"/>',
    game: '<rect x="1.75" y="4.25" width="12.5" height="7.5"/><path d="M4.5 8h3M6 6.5v3"/><rect class="f" x="10" y="6.75" width="1.5" height="1.5"/><rect class="f" x="11.5" y="8.25" width="1.5" height="1.5"/>',
    note: '<path d="M3 1.75h7l3 3v9.5H3z"/><path d="M6 7.5h4M6 10.5h4"/>',
    audio: '<path d="M2 8h2l1.5-4.5L8 12.5 10.5 5 12 8h2"/>',
    shuffle: '<path d="M2 5h3.5l5 6H14M2 11h3.5l1.5-1.8M9 6.8 10.5 5H14M12 3l2 2-2 2M12 9l2 2-2 2"/>',
    list: '<path d="M2 4h12M2 8h12M2 12h8"/>',
    file: '<path d="M3 1.75h6.5l3.5 3.5v9H3z"/><path d="M9.5 1.75v3.5H13"/>',
  };
  function icon(name, size) {
    size = size || 16;
    return `<svg class="ic" width="${size}" height="${size}" viewBox="0 0 16 16" aria-hidden="true">${P[name] || ''}</svg>`;
  }

  const DISTROS = [
    { id: 'eos',    cp: '&#xF322;' },
    { id: 'arch',   cp: '&#xF303;' },
    { id: 'nix',    cp: '&#xF313;' },
    { id: 'sigv',   cp: null },
    { id: 'fedora', cp: '&#xF30A;' },
    { id: 'tux',    cp: '&#xF31A;' },
  ];

  function distroMark(kind) {
    if (kind === 'sigv') {
      return `<svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
        <path d="M2 12L9 2h4.5L6.5 12H2z" fill="currentColor"/>
        <rect x="10.5" y="10.5" width="3.5" height="3.5" fill="var(--v)"/></svg>`;
    }
    const d = DISTROS.find(x => x.id === kind) || DISTROS[0];
    return `<i class="distro-glyph" aria-hidden="true">${d.cp}</i>`;
  }

  /* Stage 1 -> Stage 2 Polish #1: Centered 0px Geometric Sun & Geometric Moon */
  function weatherGlyph(isDay) {
    if (isDay) {
      return `<svg width="26" height="26" viewBox="0 0 26 26" class="ic wx-ic" aria-hidden="true">
        <rect x="9" y="9" width="8" height="8" stroke="var(--v)" stroke-width="1.5"/>
        <path d="M13 2.5v3.5M13 20v3.5M2.5 13h3.5M20 13h3.5M5.6 5.6l2.2 2.2M20.4 5.6l-2.2 2.2M5.6 20.4l2.2-2.2M20.4 20.4l-2.2-2.2" stroke="currentColor" stroke-width="1.4"/></svg>`;
    }
    /* Mathematically centered 0px architectural crescent moon + crisp 2x2 registration star */
    return `<svg width="26" height="26" viewBox="0 0 26 26" class="ic wx-ic" aria-hidden="true">
      <path d="M16 5.5H9.5v15H16v-3.5h-3v-8h3V5.5z" stroke="var(--v)" stroke-width="1.5"/>
      <rect class="f" x="18.5" y="8" width="2" height="2" fill="currentColor"/>
      <rect class="f" x="19.5" y="13.5" width="1.5" height="1.5" fill="currentColor" opacity="0.65"/></svg>`;
  }

  /* ---------------------------------------------------------------- Static Domain Catalogs */
  const TRACKS = [
    { wallIdx: 1, title: 'Crimson Signal', artist: 'Halcyon Array', album: 'Redline · 2026', durSec: 258, posSec: 102, src: 'Spotify', bpm: 124, bassBias: 1.05 },
    { wallIdx: 0, title: 'Hyperion Drift', artist: 'Kaelen Voss',   album: 'Low Orbit · 2026', durSec: 236, posSec: 134, src: 'Spotify', bpm: 108, bassBias: 0.92 },
    { wallIdx: 4, title: 'Chlorophyll IV', artist: 'Nora Vane',     album: 'Glasshouse · 2025', durSec: 280, posSec: 68,  src: 'MPD',     bpm: 132, bassBias: 1.15 },
    { wallIdx: 5, title: 'Nocturne Lake',  artist: 'Aether Unit',   album: 'Deep Violet · 2026', durSec: 252, posSec: 185, src: 'Spotify', bpm: 96,  bassBias: 0.85 },
  ];

  const APPS = [
    { id: 'ghostty',  ic: 'term',   name: 'Ghostty',        desc: 'GPU-accelerated terminal · Workspace 02',    tag: 'Running', win: 'ghostty', ws: 2 },
    { id: 'helix',    ic: 'code',   name: 'Helix',          desc: 'Modal Rust code editor · Workspace 02',      tag: 'Running', win: 'helix',   ws: 2 },
    { id: 'spec',     ic: 'globe',  name: 'Zen Browser',    desc: 'Whitepaper spec contrast sheet · WS 01',     tag: 'Running', win: 'spec',    ws: 1 },
    { id: 'firefox',  ic: 'globe',  name: 'Firefox',        desc: 'Web browser · Wayland native',               tag: 'App' },
    { id: 'files',    ic: 'folder', name: 'Files',          desc: 'System file manager · /home/lain',           tag: 'App' },
    { id: 'fish',     ic: 'term',   name: 'Fish',           desc: 'Interactive command shell · /usr/bin/fish',  tag: 'CLI' },
    { id: 'fileroll', ic: 'dl',     name: 'File Roller',    desc: 'Archive manager · tar / zstd / zip',         tag: 'Utility' },
    { id: 'yazi',     ic: 'folder', name: 'Yazi',           desc: 'Terminal file manager · ~/dev/sigv',         tag: '2m ago' },
    { id: 'signal',   ic: 'chat',   name: 'Signal',         desc: 'Encrypted desktop messenger',                tag: '14m ago' },
    { id: 'obsidian', ic: 'note',   name: 'Obsidian',       desc: 'Knowledge vault · Synced',                   tag: '1h ago' },
    { id: 'spotify',  ic: 'audio',  name: 'Spotify',        desc: 'MPRIS2 media player · Opens sigv-media',     tag: 'Media', act: 'media' },
    { id: 'settings', ic: 'gear',   name: 'Configure SIGV', desc: 'SIGV Settings (Draft — deferred post-Stage 2)', tag: 'Draft', act: 'settings' },
  ];

  const COMMANDS = [
    { id: 'ws-next',  ic: 'cmd',   name: 'focus-workspace-down', desc: 'Niri IPC · switch to next workspace',           kcap: 'Mod+J' },
    { id: 'ws-prev',  ic: 'cmd',   name: 'focus-workspace-up',   desc: 'Niri IPC · switch to previous workspace',       kcap: 'Mod+K' },
    { id: 'pol-tog',  ic: 'gear',  name: 'sigv toggle-polarity', desc: 'Switch obsidian Dark / mineral Light polarity', kcap: 'Key D' },
    { id: 'mat-tog',  ic: 'gear',  name: 'sigv toggle-material', desc: 'Switch Frosted Blur / Zero-Blur Matte',         kcap: 'Key B' },
    { id: 'edge-cyc', ic: 'cmd',   name: 'sigv cycle-bar-edge',  desc: 'Mirror sigv-bar across Bottom / Top / Left',    kcap: 'Key E' },
    { id: 'lab-tog',  ic: 'gear',  name: 'sigv toggle-lab',      desc: 'Open or collapse Motion & Sandbox Lab',         kcap: 'Key `' },
    { id: 'reload',   ic: 'sync',  name: 'sigv reload',          desc: 'Hot-reload dynamic OKLCH chroma & surfaces',    kcap: 'Shell' },
    { id: 'settings', ic: 'gear',  name: 'sigv settings',        desc: 'Settings window placeholder (Draft)',           kcap: 'Draft' },
  ];

  const FILES = [
    { id: 'f1', ic: 'file', name: 'design/LANGUAGE.md',       desc: 'v1.0 Locked · OKLCH 6-color & Zero-Idle laws', meta: '123 L' },
    { id: 'f2', ic: 'file', name: 'design/SURFACES.md',       desc: 'v1.0 Locked · 8 core Shell surfaces spec',     meta: '145 L' },
    { id: 'f3', ic: 'code', name: 'src/render/quad.rs',       desc: 'wgpu instanced axis-aligned Quad pipeline',    meta: 'Rust', win: 'helix', tab: 0 },
    { id: 'f4', ic: 'code', name: 'src/motion/bezier.rs',     desc: 'Win8 Expo non-linear spring-free evaluator',   meta: 'Rust', win: 'helix', tab: 1 },
    { id: 'f5', ic: 'code', name: 'src/chroma/oklch.rs',      desc: 'Wallpaper OKLCH tone-locked palette solver',   meta: 'Rust', win: 'helix', tab: 2 },
    { id: 'f6', ic: 'file', name: '~/.config/niri/config.kdl', desc: 'Niri 26.04 layer-rules & ext-background-effect', meta: 'KDL' },
  ];

  const AGENDA_BY_DAY = {
    6:  [{ t: '11:00', title: 'Wayland layer-shell review', col: 'var(--v)' }],
    12: [{ t: '15:30', title: 'OKLCH contrast audit', col: 'var(--sec)' }],
    18: [{ t: '10:00', title: 'wgpu quad batching', col: 'var(--v)' }],
    24: [{ t: '16:00', title: 'PipeWire FFT prototype', col: 'var(--sec)' }],
    27: [
      { t: '14:00', title: 'Niri sync', col: 'var(--v)' },
      { t: '19:30', title: 'Rust study', col: 'var(--sec)' },
    ],
    28: [
      { t: '10:30', title: 'Stage 2 curve lock', col: 'var(--v)' },
      { t: '16:00', title: 'Rust sctk bootstrap', col: 'var(--sec)' },
    ],
    29: [{ t: '10:30', title: 'Stage 2 motion sign-off', col: 'var(--v)' }],
  };

  const TRAY_APPS = [
    { id: 'clash',     ic: 'proxy', name: 'Clash · Rule',     active: true,  group: 0 },
    { id: 'tailscale', ic: 'vpn',   name: 'Tailscale · HK',   active: true,  group: 0 },
    { id: 'fcitx',     ic: 'gear',  name: 'Fcitx5 · IME',     active: true,  group: 0 },
    { id: 'syncthing', ic: 'sync',  name: 'Syncthing',        active: true,  group: 0 },
    { id: 'obsidian',  ic: 'note',  name: 'Obsidian',         active: false, group: 1 },
    { id: 'steam',     ic: 'game',  name: 'Steam',            active: false, group: 1 },
    { id: 'copyq',     ic: 'clip',  name: 'CopyQ',            active: false, group: 1 },
    { id: 'easyfx',    ic: 'audio', name: 'EasyEffects',      active: false, group: 1 },
  ];

  /* ---------------------------------------------------------------- Central Simulation State */
  const defaultPreset = ME.PRESETS.expo;
  const nowInit = new Date();

  const state = {
    // Visual & Chroma
    wallIdx: 0, // W01 EMBER HORIZON (vivid warm blade on dark obsidian)
    schemeIdx: 0,
    pol: 'dark',
    mat: 'blur',
    stroke: 'on',
    edge: 'bottom',
    distro: 'eos',
    startStyle: 'blade', // 'blade' (unified) | 'solid'
    grid: false,
    viewport16x9: false,
    zenPill: false,

    // Active surfaces
    openSurf: null, // 'control' | 'inbox' | 'media' | 'tray' | 'launcher' | null
    labOpen: false,
    labTab: 'motion',
    exportKind: 'motion',
    editCurve: 'enter',

    // Bar / Workspace state
    ws: 2,
    wsCount: 5,
    ime: '拼',

    // Control Center live state
    wifi: true,
    bt: true,
    profileIdx: 0, // 0: Balanced, 1: Perf, 2: PowerSave
    nightLight: false,
    quiet: false,
    micMuted: false,
    vol: 68,
    muted: false,
    bri: 78,
    cpuHist: [12,16,14,20,28,34,24,18,14,11,13,15,44,62,70,52,30,22,17,14,13,15,12,14],
    cpuTemp: 48,
    cpuGhz: 2.8,
    memUsedPct: 38,
    memCachePct: 12,

    // Inbox state
    liveClock: true,
    clockMinutes: nowInit.getHours() * 60 + nowInit.getMinutes(),
    calExpanded: false,
    calYear: nowInit.getFullYear(),
    calMonth: nowInit.getMonth(),
    calSelectedDay: nowInit.getDate(),
    inboxNotifs: [
      { id: 101, src: 'Cargo',  col: 'var(--v)',   time: '00:12', title: 'Release build finished', body: 'sigv 0.1.0 compiled in 41.2s' },
      { id: 102, src: 'Signal', col: 'var(--sec)', time: '23:58', title: 'Mira Okafor',            body: 'Updated the Niri layout config — builds cleanly.' },
      { id: 103, src: 'System', col: 'var(--ter)', time: '23:41', title: 'Thermal limit reached',  body: 'CPU 86°C — governor clamped cleanly.' },
    ],

    // Media state
    trackIdx: 0,
    playing: true,
    shuffle: false,
    showQueue: false,

    // Launcher state
    lcMode: 'apps', // 'apps' | 'cmd' | 'calc' | 'files'
    lcQuery: '',
    lcSel: 0,

    // Motion config
    motion: {
      preset: 'expo',
      slowScale: 1,
      enterBezier: defaultPreset.enterBezier.slice(),
      exitBezier: defaultPreset.exitBezier.slice(),
      enterMs: defaultPreset.enterMs,
      exitMs: defaultPreset.exitMs,
      shiftPx: defaultPreset.shiftPx,
      staggerMs: defaultPreset.staggerMs,
      reveal: defaultPreset.reveal,
      bladeMs: defaultPreset.bladeMs,
      osdInMs: defaultPreset.osdInMs,
      osdOutMs: defaultPreset.osdOutMs,
      osdTrackMs: defaultPreset.osdTrackMs,
    },

    // Mock windows (draggable, focusable, workspace-aware)
    focusedWin: 'ghostty',
    winZ: 12,
    helixTab: 0,
    specPaper: true, // bright white paper mode for contrast stress-test
    windows: {
      ghostty: { id: 'ghostty', app: 'Ghostty', title: '~/dev/sigv',        x: 56,  y: 58,  w: 580, h: 520, visible: true,  ws: 2, z: 12 },
      helix:   { id: 'helix',   app: 'Helix',   title: 'quad.rs',           x: 656, y: 58,  w: 640, h: 520, visible: true,  ws: 2, z: 11 },
      spec:    { id: 'spec',    app: 'Zen',     title: 'SIGV Whitepaper',   x: 240, y: 92,  w: 620, h: 480, visible: false, ws: 1, z: 10 },
    },
    eventLog: [
      'sigv-bar mapped · W4 vernier ready',
      'zero-idle engine armed · 0.0% GPU',
    ],
  };

  const PROFILES = [
    { id: 'bal',  label: 'Balanced',  osd: 'BALANCED', cpuBase: 16, tempBase: 48, ghz: 2.8 },
    { id: 'perf', label: 'Perf',      osd: 'HIGH PERF', cpuBase: 54, tempBase: 68, ghz: 4.4 },
    { id: 'save', label: 'PowerSave', osd: 'POWER SAVE', cpuBase: 8, tempBase: 41, ghz: 1.7 },
  ];

  /* ---------------------------------------------------------------- DOM Refs */
  const elHost       = document.getElementById('viewportHost');
  const elDesk       = document.getElementById('desk');
  const elWallImg    = document.getElementById('wallImg');
  const elWinLayer   = document.getElementById('winLayer');
  const elBar        = document.getElementById('sigvBar');
  const elControl    = document.getElementById('sigvControl');
  const elInbox      = document.getElementById('sigvInbox');
  const elMedia      = document.getElementById('sigvMedia');
  const elTray       = document.getElementById('sigvTray');
  const elLauncher   = document.getElementById('sigvLauncher');
  const elOsd        = document.getElementById('sigvOsd');
  const elNotify     = document.getElementById('sigvNotify');
  const elBriMask    = document.getElementById('deskBrightness');
  const elNightMask  = document.getElementById('deskNight');
  const elLabPill    = document.getElementById('labPill');
  const elLabDrawer  = document.getElementById('labDrawer');
  const elDropOverlay = document.getElementById('dropOverlay');

  /* ---------------------------------------------------------------- Zero-Idle Energy Monitor */
  let lastIdleSnap = { idle: true, hz: 0, wakeups: 0, gpu: 0.0, tags: [] };

  const idleMon = ME.createIdleMonitor(snap => {
    lastIdleSnap = snap;
    const strip = document.getElementById('idleStrip');
    const main = document.getElementById('idleMain');
    const tags = document.getElementById('idleTags');
    const pillLed = document.getElementById('pillLed');
    const pillStatus = document.getElementById('pillStatus');

    if (snap.idle) {
      strip.classList.remove('active');
      main.textContent = 'IDLE · 0.0% GPU · 0 WAKEUPS/S';
      tags.textContent = 'ZERO-IDLE';
      pillLed.classList.remove('active-gpu');
      pillStatus.textContent = `LAB · IDLE 0%`;
    } else {
      strip.classList.add('active');
      const hzTxt = snap.hz >= 60 ? 'ACTIVE · 60HZ' : `POLL · ${snap.hz.toFixed(1)}HZ`;
      main.textContent = `${hzTxt} · ${snap.gpu.toFixed(1)}% GPU`;
      tags.textContent = snap.tags.slice(0, 2).join(' + ');
      pillLed.classList.add('active-gpu');
      pillStatus.textContent = `LAB · ${hzTxt}`;
    }
    updateTerminalContent();
  });

  function scaledMs(ms) {
    return Math.round(ms * state.motion.slowScale);
  }

  function logEvent(msg) {
    const t = formatClock(getEffectiveMinutes());
    state.eventLog.push(`[${t}] ${msg}`);
    if (state.eventLog.length > 5) state.eventLog.shift();
    updateTerminalContent();
  }

  /* ---------------------------------------------------------------- Time Utilities */
  function getEffectiveMinutes() {
    if (state.liveClock) {
      const d = new Date();
      return d.getHours() * 60 + d.getMinutes();
    }
    return state.clockMinutes;
  }

  function formatClock(mins) {
    const m = ((Math.floor(mins) % 1440) + 1440) % 1440;
    const hh = String(Math.floor(m / 60)).padStart(2, '0');
    const mm = String(m % 60).padStart(2, '0');
    return `${hh}:${mm}`;
  }

  function formatSec(sec) {
    const s = Math.max(0, Math.floor(sec));
    const m = Math.floor(s / 60);
    const r = s % 60;
    return `${String(m).padStart(2, '0')}:${String(r).padStart(2, '0')}`;
  }

  function getDayInfo() {
    const d = new Date();
    const days = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'];
    const shorts = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];
    const months = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
    return {
      dayLong: days[d.getDay()],
      dayShort: shorts[d.getDay()],
      monthShort: months[d.getMonth()],
      dayNum: d.getDate(),
    };
  }

  /* ---------------------------------------------------------------- Chroma & Global Apply */
  function activeWall() {
    return CL.WALLS[state.wallIdx] || CL.WALLS[0];
  }

  function activeTokens() {
    return CL.getTokens(activeWall(), state.schemeIdx, state.pol);
  }

  function applyGlobalTheme() {
    const w = activeWall();
    const T = activeTokens();
    CL.applyTokensToElement(elDesk, T, state.pol, state.mat);
    CL.applyTokensToElement(document.documentElement, T, state.pol, state.mat);
    elWallImg.style.backgroundImage = `url("${w.path}")`;

    elDesk.dataset.pol = state.pol;
    elDesk.dataset.mat = state.mat;
    elDesk.dataset.stroke = state.stroke;
    elDesk.dataset.edge = state.edge;
    elDesk.dataset.startStyle = state.startStyle;
    elDesk.classList.toggle('grid-on', state.grid);

    // Position Lab Drawer & Trigger away from active bar edge
    const onLeft = state.edge === 'left';
    const onTop = state.edge === 'top';
    elLabPill.classList.toggle('pos-right', onLeft);
    elLabPill.classList.toggle('pos-below-top', onTop);
    elLabPill.classList.toggle('hidden-zen', state.zenPill && !state.labOpen);
    elLabDrawer.classList.toggle('pos-right', onLeft);
    elLabDrawer.classList.toggle('pos-below-top', onTop);

    // Hardware simulated display overlays
    const dimOpacity = Math.max(0, Math.min(0.48, (100 - state.bri) / 100 * 0.48));
    elBriMask.style.opacity = dimOpacity.toFixed(3);
    elNightMask.classList.toggle('on', state.nightLight);

    ME.applyMotionVars(elDesk, state.motion);
    applyPerTrackMediaChroma();
    renderBar();
    renderControlContent();
    renderInboxContent();
    renderTrayContent();
    updateTerminalContent();
    renderLabChromaSection();
    updateExportPreview();
  }

  function applyPerTrackMediaChroma() {
    const trk = TRACKS[state.trackIdx] || TRACKS[0];
    // Map track album art to one of the real wallpapers in CL.WALLS (preserving custom index offsets safely)
    const baseWalls = CL.WALLS.filter(w => !w.custom);
    const coverWall = baseWalls[trk.wallIdx] || CL.WALLS[0];
    const mT = CL.getTokens(coverWall, 0, state.pol);
    CL.applyTokensToElement(elMedia, mT, state.pol, state.mat);
    elMedia.dataset.pol = state.pol;
    elMedia.dataset.mat = state.mat;
    elMedia.dataset.stroke = state.stroke;
    return { trk, coverWall, mT };
  }

  /* ---------------------------------------------------------------- Viewport 16:9 Fit */
  function fitViewport() {
    elHost.classList.toggle('mode-16x9', state.viewport16x9);
    if (state.viewport16x9) {
      const s = Math.min(window.innerWidth / 1920, window.innerHeight / 1080);
      elDesk.style.transform = `scale(${s})`;
    } else {
      elDesk.style.transform = '';
    }
    requestAnimationFrame(() => {
      syncWsBlade(false);
      if (state.openSurf === 'tray') positionTrayPopover();
      if (state.openSurf === 'launcher') syncLauncherPivotBlade(false);
    });
  }

  /* ---------------------------------------------------------------- SURFACE 01: sigv-bar */
  const VISIBLE_WS_SLOTS = 5;
  const DYNAMIC_OCC_POOL = new Set([1, 2, 3, 5, 6, 8, 9, 11, 13, 14]);

  function padWs(n) {
    return String(n).padStart(2, '0');
  }

  function isWsOccupied(k) {
    // Niri keeps the trailing workspace empty by design
    if (k >= state.wsCount) return false;
    return DYNAMIC_OCC_POOL.has(k);
  }

  function barFocusContext() {
    const fw = state.windows[state.focusedWin];
    if (fw && fw.visible) return { app: fw.app, ttl: fw.title };
    return { app: 'Desktop', ttl: `Workspace ${padWs(state.ws)}` };
  }

  function wsScrollIndex(wsNum) {
    const maxScroll = Math.max(0, state.wsCount - VISIBLE_WS_SLOTS);
    return Math.max(0, Math.min(maxScroll, (wsNum - 1) - 2));
  }

  function wsTrackTransform(wsNum) {
    const offset = wsScrollIndex(wsNum) * 22;
    return state.edge === 'left'
      ? `translate3d(0, ${-offset}px, 0)`
      : `translate3d(${-offset}px, 0, 0)`;
  }

  function wsBladeTransform(wsNum) {
    const idx = Math.max(0, Math.min(state.wsCount - 1, wsNum - 1));
    if (state.edge === 'left') {
      // track padding-top 4px + idx * (16px height + 6px gap) + 3px center inside 28px cur
      return `translate3d(0, ${7 + idx * 22}px, 0)`;
    }
    // track padding-left 4px + idx * (14px width + 8px gap)
    return `translate3d(${4 + idx * 22}px, 0, 0)`;
  }

  function wsOverflowMeta(wsNum) {
    const sc = wsScrollIndex(wsNum);
    const prevHidden = sc;
    const nextHidden = Math.max(0, state.wsCount - VISIBLE_WS_SLOTS - sc);
    let prevHasOcc = false;
    for (let k = 1; k <= prevHidden; k++) {
      if (isWsOccupied(k)) { prevHasOcc = true; break; }
    }
    let nextHasOcc = false;
    for (let k = sc + VISIBLE_WS_SLOTS + 1; k <= state.wsCount; k++) {
      if (isWsOccupied(k)) { nextHasOcc = true; break; }
    }
    return { prevHidden, nextHidden, prevHasOcc, nextHasOcc };
  }

  function renderBar() {
    const edge = state.edge;
    const isLeft = edge === 'left';
    elBar.dataset.edge = edge;

    const mins = getEffectiveMinutes();
    const clkStr = formatClock(mins);
    const dInfo = getDayInfo();
    const { trk, mT } = applyPerTrackMediaChroma();
    const pct = Math.min(100, Math.max(0, (trk.posSec / trk.durSec) * 100));
    const mStyle = `--v:${mT['sig-vivid']};--tint:${CL.rgba(mT['sig-soft'], state.pol === 'dark' ? 0.13 : 0.62)};--vfill:${CL.rgba(mT['sig-vivid'], state.pol === 'dark' ? 0.24 : 0.18)}`;

    const hasOv = state.wsCount > VISIBLE_WS_SLOTS;
    const visSlots = Math.min(state.wsCount, VISIBLE_WS_SLOTS);
    const vpSize = isLeft
      ? `height:${(visSlots - 1) * 22 + 28 + 8}px`
      : `width:${(visSlots - 1) * 22 + 34 + 8}px`;
    const ov = wsOverflowMeta(state.ws);

    const wsItems = [];
    for (let n = 1; n <= state.wsCount; n++) {
      const cur = n === state.ws;
      const occ = isWsOccupied(n);
      const cls = cur ? 'cur' : (occ ? 'occ' : 'emp');
      wsItems.push(`<i class="${cls} num" data-ws-num="${n}" title="Workspace ${padWs(n)} (Scroll wheel or click)"><span class="ws-num">${padWs(n)}</span></i>`);
    }

    const wsHtml = `<div class="ws-wrap${hasOv ? ' has-ov' : ''}" id="barWsWrap" title="Scroll wheel to switch workspaces">
      ${hasOv ? `<button class="ws-ov ws-ov-prev${ov.prevHidden > 0 ? ' active' : ''}${ov.prevHasOcc ? ' has-occ' : ''}" id="wsOvPrev" data-ws-step="-1" title="${ov.prevHidden} earlier workspaces">
        ${icon(isLeft ? 'chevUp' : 'chevLeft', 10)}<span class="num">${ov.prevHidden || ''}</span>
      </button>` : ''}
      <div class="ws-vp" id="barWsVp" style="${vpSize}">
        <div class="ws-track" data-ws="w4" id="barWs" style="transform:${wsTrackTransform(state.ws)}">
          <span class="ws-blade" id="wsBlade" style="transform:${wsBladeTransform(state.ws)}"></span>
          ${wsItems.join('')}
        </div>
      </div>
      ${hasOv ? `<button class="ws-ov ws-ov-next${ov.nextHidden > 0 ? ' active' : ''}${ov.nextHasOcc ? ' has-occ' : ''}" id="wsOvNext" data-ws-step="1" title="${ov.nextHidden} more workspaces">
        <span class="num">${ov.nextHidden || ''}</span>${icon(isLeft ? 'chevDown' : 'chevRight', 10)}
      </button>` : ''}
    </div>`;

    const focusCtx = barFocusContext();
    const chevIcon = edge === 'top' ? 'chevDown' : (edge === 'left' ? 'chevRight' : 'chevUp');
    const volPeak = !state.muted && state.vol > 90;
    const volHtml = state.muted
      ? `<span class="muted">${icon('mute', 15)}<span class="val-txt">Mute</span></span>`
      : `<span class="${volPeak ? 'peak' : ''}">${icon('vol', 15)}<span class="val-txt num">${state.vol}</span></span>`;
    const unreadDot = state.quiet
      ? '<span class="dot dnd" title="Quiet / DND active"></span>'
      : (state.inboxNotifs.length > 0 ? `<span class="dot" title="${state.inboxNotifs.length} unread"></span>` : '');

    elBar.innerHTML = `
      <div class="z z-start">
        <button class="b-start${state.openSurf === 'launcher' ? ' on' : ''}" id="barStartBtn" title="Launcher (/)">${distroMark(state.distro)}</button>
        ${wsHtml}
        <div class="focus" id="barFocus"><span class="app" id="barFocusApp">${focusCtx.app}</span><span class="sep">·</span><span class="ttl ell" id="barFocusTtl">${focusCtx.ttl}</span></div>
      </div>
      <div class="z z-center">
        <button class="b-media${state.openSurf === 'media' ? ' on' : ''}${state.playing ? '' : ' paused'}" id="barMediaBtn" style="${mStyle}" title="Media (A)">
          <span class="eq" id="barEq"><b style="height:5px"></b><b style="height:10px"></b><b style="height:7px"></b></span>
          <span class="tr ell">${trk.title} <span class="ar">— ${trk.artist}</span></span>
          <span class="pg"><b id="barMediaPg" style="width:${pct.toFixed(1)}%"></b></span>
        </button>
      </div>
      <div class="z z-end">
        <div class="tray${state.openSurf === 'tray' ? ' on' : ''}" id="barTrayBtn" title="System Tray (T)">
          <span class="ime" id="barImeBtn" title="Toggle IME">${state.ime}</span>
          <span class="ti live">${icon('proxy', 14)}</span>
          <span class="ti">${icon('vpn', 14)}</span>
          ${isLeft ? '' : `<span class="ti">${icon('note', 14)}</span><span class="more">${icon(chevIcon, 11)}<span class="num">5</span></span>`}
        </div>
        <button class="b-ctrl${state.openSurf === 'control' ? ' on' : ''}" id="barCtrlBtn" title="Control Center (C)">
          <span class="${state.wifi ? '' : 'off-ic'}">${icon('wifi', 15)}</span>
          ${volHtml}
          <span>${icon('bat', 15)}<span class="val-txt num">82%</span></span>
        </button>
        <button class="b-clk${state.openSurf === 'inbox' ? ' on' : ''}" id="barClkBtn" title="Inbox &amp; Calendar (I)">
          <span class="t num">${isLeft ? clkStr.replace(':', '<br>') : clkStr}</span>
          <span class="d num">${isLeft ? dInfo.dayNum : `${dInfo.dayShort} ${dInfo.dayNum}`}</span>
          ${unreadDot}
        </button>
      </div>
    `;
  }

  function syncWsBlade(animate) {
    const track = document.getElementById('barWs');
    const blade = document.getElementById('wsBlade');
    if (!blade || !track) return;
    if (!animate) {
      track.style.transition = 'none';
      blade.style.transition = 'none';
      track.style.transform = wsTrackTransform(state.ws);
      blade.style.transform = wsBladeTransform(state.ws);
      void blade.offsetWidth;
      track.style.transition = '';
      blade.style.transition = '';
    } else {
      track.style.transform = wsTrackTransform(state.ws);
      blade.style.transform = wsBladeTransform(state.ws);
      idleMon.pulse('ws-blade', scaledMs(state.motion.bladeMs), 'W4-BLADE');
    }
  }

  function updateBarWorkspaceInPlace(oldWs, newWs) {
    const track = document.getElementById('barWs');
    const blade = document.getElementById('wsBlade');
    if (!track || !blade) {
      renderBar();
      return;
    }
    const dirPos = newWs > oldWs;
    const enterCls = dirPos ? 'enter-pos' : 'enter-neg';

    // Update persistent workspace items in-place so width/height/tick transitions run smoothly
    track.querySelectorAll('i[data-ws-num]').forEach(el => {
      const k = +el.dataset.wsNum;
      const isCur = k === newWs;
      const isOcc = isWsOccupied(k);
      el.classList.toggle('cur', isCur);
      el.classList.toggle('occ', !isCur && isOcc);
      el.classList.toggle('emp', !isCur && !isOcc);

      const numEl = el.querySelector('.ws-num');
      if (numEl) {
        numEl.classList.remove('enter-pos', 'enter-neg');
        if (isCur && state.motion.bladeMs > 0) {
          numEl.classList.add(enterCls);
          void numEl.offsetWidth;
          numEl.classList.remove(enterCls);
        }
      }
    });

    // Slide both the Vernier track aperture and the 2px signal blade in lockstep
    track.style.transform = wsTrackTransform(newWs);
    blade.style.transform = wsBladeTransform(newWs);

    // Update overflow indicators in-place (zero layout shift)
    const ovPrev = document.getElementById('wsOvPrev');
    const ovNext = document.getElementById('wsOvNext');
    if (ovPrev && ovNext) {
      const ov = wsOverflowMeta(newWs);
      ovPrev.classList.toggle('active', ov.prevHidden > 0);
      ovPrev.classList.toggle('has-occ', ov.prevHasOcc);
      ovPrev.title = `${ov.prevHidden} earlier workspaces`;
      const ps = ovPrev.querySelector('span');
      if (ps) ps.textContent = ov.prevHidden ? String(ov.prevHidden) : '';

      ovNext.classList.toggle('active', ov.nextHidden > 0);
      ovNext.classList.toggle('has-occ', ov.nextHasOcc);
      ovNext.title = `${ov.nextHidden} more workspaces`;
      const ns = ovNext.querySelector('span');
      if (ns) ns.textContent = ov.nextHidden ? String(ov.nextHidden) : '';
    }

    // Smooth directional handoff for focused window identity text
    const focusEl = document.getElementById('barFocus');
    const appEl = document.getElementById('barFocusApp');
    const ttlEl = document.getElementById('barFocusTtl');
    if (focusEl && appEl && ttlEl) {
      const ctx = barFocusContext();
      appEl.textContent = ctx.app;
      ttlEl.textContent = ctx.ttl;
      if (state.motion.bladeMs > 0) {
        const swCls = dirPos ? 'swap-pos' : 'swap-neg';
        focusEl.classList.remove('swap-pos', 'swap-neg');
        focusEl.classList.add(swCls);
        void focusEl.offsetWidth;
        focusEl.classList.remove(swCls);
      }
    }

    idleMon.pulse('ws-blade', scaledMs(state.motion.bladeMs), 'W4-BLADE');
  }

  function switchWorkspace(n) {
    const target = Math.max(1, Math.min(state.wsCount, n));
    if (target === state.ws) return;
    const oldWs = state.ws;
    state.ws = target;

    // Contextually map mock windows across workspaces (trailing workspace always clean)
    if (target === 1) {
      state.windows.spec.visible = true;
      state.windows.ghostty.visible = false;
      state.windows.helix.visible = false;
      state.focusedWin = 'spec';
    } else if (target === 2) {
      state.windows.ghostty.visible = true;
      state.windows.helix.visible = true;
      state.windows.spec.visible = false;
      state.focusedWin = 'ghostty';
    } else if (target === 3) {
      state.windows.ghostty.visible = true;
      state.windows.spec.visible = true;
      state.windows.helix.visible = false;
      state.focusedWin = 'spec';
    } else if (isWsOccupied(target)) {
      // Occupied workspaces > 3 show Ghostty or Helix cleanly for live blur verification
      const odd = target % 2 === 1;
      state.windows.ghostty.visible = odd;
      state.windows.helix.visible = !odd;
      state.windows.spec.visible = false;
      state.focusedWin = odd ? 'ghostty' : 'helix';
    } else {
      state.windows.ghostty.visible = false;
      state.windows.helix.visible = false;
      state.windows.spec.visible = false;
    }

    renderWindows();
    updateBarWorkspaceInPlace(oldWs, target);
    syncSandboxWinButtons();
    logEvent(`workspace -> ${padWs(target)}/${padWs(state.wsCount)}`);
  }

  function stepWorkspace(delta) {
    const next = Math.max(1, Math.min(state.wsCount, state.ws + delta));
    if (next !== state.ws) switchWorkspace(next);
  }

  function setWorkspaceCount(count) {
    const nextCount = Math.max(3, Math.min(16, Math.round(count)));
    state.wsCount = nextCount;
    if (state.ws > state.wsCount) state.ws = state.wsCount;
    renderBar();
    syncSandboxControls();
    updateTerminalContent();
    logEvent(`niri workspaces -> ${state.wsCount}`);
  }

  /* ---------------------------------------------------------------- Surface Mutual Exclusion & Lifecycle */
  function getSurfEl(name) {
    const map = {
      control: elControl,
      inbox: elInbox,
      media: elMedia,
      tray: elTray,
      launcher: elLauncher,
    };
    return map[name] || null;
  }

  function syncBarActiveStates() {
    const map = [
      ['barStartBtn', state.openSurf === 'launcher'],
      ['barMediaBtn', state.openSurf === 'media'],
      ['barTrayBtn',  state.openSurf === 'tray'],
      ['barCtrlBtn',  state.openSurf === 'control'],
      ['barClkBtn',   state.openSurf === 'inbox'],
    ];
    for (const [id, on] of map) {
      const el = document.getElementById(id);
      if (el) el.classList.toggle('on', on);
    }
  }

  function syncBarStatusBitsInPlace() {
    const ctrlBtn = document.getElementById('barCtrlBtn');
    if (ctrlBtn) {
      const volPeak = !state.muted && state.vol > 90;
      const volHtml = state.muted
        ? `<span class="muted">${icon('mute', 15)}<span class="val-txt">Mute</span></span>`
        : `<span class="${volPeak ? 'peak' : ''}">${icon('vol', 15)}<span class="val-txt num">${state.vol}</span></span>`;
      ctrlBtn.innerHTML = `<span class="${state.wifi ? '' : 'off-ic'}">${icon('wifi', 15)}</span>${volHtml}<span>${icon('bat', 15)}<span class="val-txt num">82%</span></span>`;
    }
    const clkBtn = document.getElementById('barClkBtn');
    if (clkBtn) {
      let dot = clkBtn.querySelector('.dot');
      const showDot = state.quiet || state.inboxNotifs.length > 0;
      if (showDot) {
        if (!dot) {
          dot = document.createElement('span');
          dot.className = 'dot';
          clkBtn.appendChild(dot);
        }
        dot.classList.toggle('dnd', state.quiet);
        dot.title = state.quiet ? 'Quiet / DND active' : `${state.inboxNotifs.length} unread`;
      } else if (dot) {
        dot.remove();
      }
    }
    const mediaBtn = document.getElementById('barMediaBtn');
    if (mediaBtn) mediaBtn.classList.toggle('paused', !state.playing);
  }

  function closeSurface(name, silent) {
    if (!name) return;
    const el = getSurfEl(name);
    if (el) el.classList.remove('is-open');

    // Enforce Zero-Poll & Zero-Idle immediately on unmap!
    if (name === 'control') stopTelemetryPoll();
    if (name === 'media') stopMediaFft();

    if (state.openSurf === name) state.openSurf = null;
    if (!silent) {
      idleMon.pulse(`exit-${name}`, scaledMs(state.motion.exitMs), `EXIT:${name.toUpperCase()}`);
      syncBarActiveStates();
      logEvent(`sigv-${name} unmapped · idle`);
    }
  }

  function openSurface(name) {
    const prev = state.openSurf;
    if (prev === name) {
      closeSurface(name, false);
      return;
    }
    if (prev) closeSurface(prev, true);

    state.openSurf = name;
    if (name === 'control') {
      renderControlContent();
      startTelemetryPoll();
    } else if (name === 'inbox') {
      renderInboxContent();
    } else if (name === 'media') {
      renderMediaContent();
      if (state.playing) startMediaFft();
    } else if (name === 'tray') {
      renderTrayContent();
      positionTrayPopover();
    } else if (name === 'launcher') {
      state.lcQuery = '';
      state.lcSel = 0;
      elLauncher.classList.remove('no-stagger');
      renderLauncherContent(true);
    }

    const el = getSurfEl(name);
    if (el) {
      void el.offsetWidth;
      el.classList.add('is-open');
    }

    const totalIn = scaledMs(state.motion.enterMs + Math.min(state.motion.staggerMs * 4, 60));
    idleMon.pulse(`enter-${name}`, totalIn, `ENTER:${name.toUpperCase()}`);
    syncBarActiveStates();
    logEvent(`sigv-${name} mapped · ${state.motion.enterMs}ms`);

    if (name === 'launcher') {
      requestAnimationFrame(() => {
        syncLauncherPivotBlade(false);
        const inp = document.getElementById('lcInput');
        if (inp) inp.focus();
      });
    }
  }

  function closeAllSurfaces() {
    if (state.openSurf) closeSurface(state.openSurf, false);
  }

  /* ---------------------------------------------------------------- SURFACE 02A: sigv-control (C2) */
  let telemetryTimer = null;

  function startTelemetryPoll() {
    stopTelemetryPoll();
    idleMon.setActive('telemetry', { hz: 1.2, wakeups: 1.2, gpu: 0.3, label: 'PROC 1.2HZ' });
    telemetryTimer = setInterval(() => {
      if (state.openSurf !== 'control') {
        stopTelemetryPoll();
        return;
      }
      const prof = PROFILES[state.profileIdx];
      const prev = state.cpuHist[state.cpuHist.length - 1];
      const delta = (Math.random() - 0.46) * 14;
      const next = Math.max(4, Math.min(96, Math.round(prev * 0.55 + prof.cpuBase * 0.45 + delta)));
      state.cpuHist.shift();
      state.cpuHist.push(next);
      state.cpuTemp = Math.round(prof.tempBase + (next - prof.cpuBase) * 0.25);
      state.cpuGhz = +(prof.ghz + (Math.random() - 0.5) * 0.35).toFixed(1);
      state.memUsedPct = Math.max(28, Math.min(78, state.memUsedPct + (Math.random() > 0.65 ? (Math.random() > 0.5 ? 1 : -1) : 0)));
      updateControlTelemetryDom();
    }, 850);
  }

  function stopTelemetryPoll() {
    if (telemetryTimer) {
      clearInterval(telemetryTimer);
      telemetryTimer = null;
    }
    idleMon.setActive('telemetry', null);
  }

  function sparkHtml(arr) {
    return arr.map((v, i) => {
      const h = Math.max(8, Math.round(v * 0.96));
      const isLive = i === arr.length - 1;
      const cls = v >= 76 ? 'hot' : (isLive || v >= 48 ? 'hi' : (v >= 28 ? 'mid' : ''));
      return `<b class="${cls}" style="height:${h}%"></b>`;
    }).join('');
  }

  function memAllocHtml(usedPct, cachePct) {
    const total = 24;
    const usedN = Math.round((total * usedPct) / 100);
    const cacheN = Math.round((total * cachePct) / 100);
    let cells = '';
    for (let i = 0; i < total; i++) {
      const cls = i < usedN ? 'used' : (i < usedN + cacheN ? 'cache' : '');
      cells += `<b class="${cls}"></b>`;
    }
    return cells;
  }

  function updateControlTelemetryDom() {
    const spark = document.getElementById('ctrlSpark');
    const cpuVal = document.getElementById('ctrlCpuVal');
    const cpuMeta = document.getElementById('ctrlCpuMeta');
    const alloc = document.getElementById('ctrlAlloc');
    const memVal = document.getElementById('ctrlMemVal');
    const memMeta = document.getElementById('ctrlMemMeta');
    if (!spark) return;

    const latest = state.cpuHist[state.cpuHist.length - 1];
    spark.innerHTML = sparkHtml(state.cpuHist);
    cpuVal.innerHTML = `${latest}<small>%</small>`;
    cpuMeta.innerHTML = `<span>${state.cpuTemp}°C</span><span>${state.cpuGhz.toFixed(1)} GHz</span>`;
    alloc.innerHTML = memAllocHtml(state.memUsedPct, state.memCachePct);
    memVal.innerHTML = `${state.memUsedPct}<small>%</small>`;
    const usedGb = ((state.memUsedPct / 100) * 16).toFixed(1);
    const cacheGb = ((state.memCachePct / 100) * 16).toFixed(1);
    memMeta.innerHTML = `<span>${usedGb} / 16 GB</span><span>Cache ${cacheGb}G</span>`;
  }

  function renderControlContent() {
    const T = activeTokens();
    const prof = PROFILES[state.profileIdx];
    const ticks4 = '<span class="ticks"><i></i><i></i><i></i><i></i></span>';
    const latestCpu = state.cpuHist[state.cpuHist.length - 1];
    const usedGb = ((state.memUsedPct / 100) * 16).toFixed(1);
    const cacheGb = ((state.memCachePct / 100) * 16).toFixed(1);
    const volPeak = !state.muted && state.vol > 90;

    const swHtml = ['sig-vivid', 'sig-soft', 'sig-secondary', 'sig-tertiary', 'surface-base', 'surface-elevated']
      .map(k => `<i style="background:${T[k]}" title="${k}: ${T[k]}"></i>`).join('');

    elControl.innerHTML = `
      <div class="ctrl-top">
        <div class="ctrl-hd stg" style="--st-i:0">
          <div class="title">Controls</div>
          <div class="right">
            <span class="bat-pill num">${icon('bat', 14)}82%</span>
            <span class="hd-sep"></span>
            <div class="cp-pw">
              <button data-pw="Lock" title="Lock Session">${icon('lock', 14)}</button>
              <button data-pw="Suspend" title="Suspend">${icon('suspend', 14)}</button>
              <button data-pw="Reboot" title="Reboot">${icon('reboot', 14)}</button>
              <button data-pw="Power" class="warn" title="Power Off">${icon('power', 14)}</button>
            </div>
          </div>
        </div>
        <div>
          <div class="bento-top stg" style="--st-i:1">
            <button class="bento-hero${state.wifi ? ' on' : ''}" data-ctog="wifi">
              <div class="row">
                ${icon('wifi', 17)}
                <span class="sig-bars">
                  <b style="height:4px" class="${state.wifi ? '' : 'dim'}"></b>
                  <b style="height:7px" class="${state.wifi ? '' : 'dim'}"></b>
                  <b style="height:10px" class="${state.wifi ? '' : 'dim'}"></b>
                  <b style="height:12px" class="dim"></b>
                </span>
              </div>
              <div class="bento-bot">
                <div><div class="nm">${state.wifi ? 'Atlas 5G' : 'Wi-Fi'}</div><div class="st num">${state.wifi ? '866 Mbps · Wi-Fi 6' : 'Disconnected'}</div></div>
                <span class="bento-chev">${icon('chevRight', 12)}</span>
              </div>
            </button>
            <button class="bento-sec${state.bt ? ' on' : ''}" data-ctog="bt">
              <div>${icon('bt', 17)}</div>
              <div class="bento-bot">
                <div><div class="nm">Bluetooth</div><div class="st">${state.bt ? '2 devices' : 'Off'}</div></div>
                <span class="bento-chev">${icon('chevRight', 12)}</span>
              </div>
            </button>
          </div>

          <div class="bento-row4 stg" style="--st-i:2">
            <button class="bento-sq on" data-ctog="profile">${icon('perf', 16)}<span>${prof.label}</span></button>
            <button class="bento-sq${state.nightLight ? ' on' : ''}" data-ctog="night">${icon('night', 16)}<span>${state.nightLight ? '3400K' : 'Night'}</span></button>
            <button class="bento-sq${state.quiet ? ' alert' : ''}" data-ctog="quiet">${icon('dnd', 16)}<span>Quiet</span></button>
            <button class="bento-sq${state.micMuted ? ' alert' : ''}" data-ctog="mic">${icon(state.micMuted ? 'micoff' : 'mic', 16)}<span>${state.micMuted ? 'Muted' : 'Mic'}</span></button>
          </div>

          <div class="mf-stack stg" style="--st-i:3">
            <div class="mf${state.muted ? ' mute' : (volPeak ? ' peak' : '')}" id="faderVol" data-fader="vol" title="Drag or scroll to adjust volume">
              <span class="fill" id="faderVolFill" style="width:${state.muted ? 0 : state.vol}%"></span>${ticks4}
              <span class="l">
                <button class="ic-btn" data-mute-toggle="1" title="Toggle Mute">${icon(state.muted ? 'mute' : 'vol', 16)}</button>
                <span class="lb">Speakers</span>
              </span>
              <span class="val num" id="faderVolVal">${state.muted ? 'MUTED' : state.vol}</span>
            </div>
            <div class="mf sec" id="faderBri" data-fader="bri" title="Drag or scroll to adjust display brightness">
              <span class="fill" id="faderBriFill" style="width:${state.bri}%"></span>${ticks4}
              <span class="l">
                <span class="ic-btn" style="pointer-events:none">${icon('bri', 16)}</span>
                <span class="lb">Display</span>
              </span>
              <span class="val num" id="faderBriVal">${state.bri}</span>
            </div>
          </div>
        </div>
      </div>

      <div class="perf-zone stg" style="--st-i:4">
        <div class="perf-grid">
          <div class="pf-ch">
            <div class="pf-hd"><span class="lb">CPU</span><span class="val num" id="ctrlCpuVal">${latestCpu}<small>%</small></span></div>
            <div class="spark" id="ctrlSpark">${sparkHtml(state.cpuHist)}</div>
            <div class="pf-meta num" id="ctrlCpuMeta"><span>${state.cpuTemp}°C</span><span>${state.cpuGhz.toFixed(1)} GHz</span></div>
          </div>
          <div class="pf-ch">
            <div class="pf-hd"><span class="lb">Memory</span><span class="val num" id="ctrlMemVal">${state.memUsedPct}<small>%</small></span></div>
            <div class="alloc" id="ctrlAlloc">${memAllocHtml(state.memUsedPct, state.memCachePct)}</div>
            <div class="pf-meta num" id="ctrlMemMeta"><span>${usedGb} / 16 GB</span><span>Cache ${cacheGb}G</span></div>
          </div>
        </div>
      </div>

      <div class="ctrl-foot stg" style="--st-i:4">
        <div class="sw-dots">${swHtml}</div>
        <div class="txt-sw">
          <button class="on" data-cfoot="pol">${state.pol === 'dark' ? 'Dark' : 'Light'}</button>
          <button class="on" data-cfoot="mat">${state.mat === 'blur' ? 'Blur' : 'Matte'}</button>
        </div>
      </div>
    `;
  }

  function updateControlTogglesInPlace() {
    const prof = PROFILES[state.profileIdx];
    const wifiBtn = elControl.querySelector('[data-ctog="wifi"]');
    if (wifiBtn) {
      wifiBtn.classList.toggle('on', state.wifi);
      const bars = wifiBtn.querySelectorAll('.sig-bars b');
      bars.forEach((b, i) => b.classList.toggle('dim', i === 3 || !state.wifi));
      const nm = wifiBtn.querySelector('.nm');
      const st = wifiBtn.querySelector('.st');
      if (nm) nm.textContent = state.wifi ? 'Atlas 5G' : 'Wi-Fi';
      if (st) st.textContent = state.wifi ? '866 Mbps · Wi-Fi 6' : 'Disconnected';
    }
    const btBtn = elControl.querySelector('[data-ctog="bt"]');
    if (btBtn) {
      btBtn.classList.toggle('on', state.bt);
      const st = btBtn.querySelector('.st');
      if (st) st.textContent = state.bt ? '2 devices' : 'Off';
    }
    const profBtn = elControl.querySelector('[data-ctog="profile"]');
    if (profBtn) {
      const sp = profBtn.querySelector('span');
      if (sp) sp.textContent = prof.label;
    }
    const nightBtn = elControl.querySelector('[data-ctog="night"]');
    if (nightBtn) {
      nightBtn.classList.toggle('on', state.nightLight);
      const sp = nightBtn.querySelector('span');
      if (sp) sp.textContent = state.nightLight ? '3400K' : 'Night';
    }
    const quietBtn = elControl.querySelector('[data-ctog="quiet"]');
    if (quietBtn) quietBtn.classList.toggle('alert', state.quiet);
    const micBtn = elControl.querySelector('[data-ctog="mic"]');
    if (micBtn) {
      micBtn.classList.toggle('alert', state.micMuted);
      const svg = micBtn.querySelector('svg');
      if (svg) svg.innerHTML = P[state.micMuted ? 'micoff' : 'mic'];
      const sp = micBtn.querySelector('span');
      if (sp) sp.textContent = state.micMuted ? 'Muted' : 'Mic';
    }
    const fVol = document.getElementById('faderVol');
    const fill = document.getElementById('faderVolFill');
    const valEl = document.getElementById('faderVolVal');
    if (fVol && fill && valEl) {
      const volPeak = !state.muted && state.vol > 90;
      fVol.classList.toggle('mute', state.muted);
      fVol.classList.toggle('peak', volPeak);
      fill.style.width = `${state.muted ? 0 : state.vol}%`;
      valEl.textContent = state.muted ? 'MUTED' : String(state.vol);
      const icBtn = fVol.querySelector('[data-mute-toggle]');
      if (icBtn) icBtn.innerHTML = icon(state.muted ? 'mute' : 'vol', 16);
    }
  }

  function updateFaderLive(kind, val) {
    const v = Math.max(0, Math.min(100, Math.round(val)));
    if (kind === 'vol') {
      state.vol = v;
      if (v > 0 && state.muted) state.muted = false;
      const el = document.getElementById('faderVol');
      const fill = document.getElementById('faderVolFill');
      const valEl = document.getElementById('faderVolVal');
      if (el && fill && valEl) {
        el.classList.toggle('mute', state.muted);
        el.classList.toggle('peak', !state.muted && state.vol > 90);
        fill.style.width = `${state.muted ? 0 : state.vol}%`;
        valEl.textContent = state.muted ? 'MUTED' : String(state.vol);
        const icBtn = el.querySelector('[data-mute-toggle]');
        if (icBtn) icBtn.innerHTML = icon(state.muted ? 'mute' : 'vol', 16);
      }
      syncBarStatusBitsInPlace();
    } else {
      state.bri = Math.max(10, v);
      const fill = document.getElementById('faderBriFill');
      const valEl = document.getElementById('faderBriVal');
      if (fill && valEl) {
        fill.style.width = `${state.bri}%`;
        valEl.textContent = String(state.bri);
      }
      const dimOpacity = Math.max(0, Math.min(0.48, (100 - state.bri) / 100 * 0.48));
      elBriMask.style.opacity = dimOpacity.toFixed(3);
    }
  }

  /* ---------------------------------------------------------------- SURFACE 02B: sigv-inbox */
  const MONTH_NAMES = ['January','February','March','April','May','June','July','August','September','October','November','December'];

  function buildWeekStripHtml() {
    const y = state.calYear;
    const m = state.calMonth;
    const nowDate = new Date();
    const todayDay = nowDate.getDate();
    const todayMatch = (y === nowDate.getFullYear() && m === nowDate.getMonth());
    const eventsSet = todayMatch ? new Set(Object.keys(AGENDA_BY_DAY).map(Number)) : new Set([4, 15, 22]);
    const dowMon = (nowDate.getDay() + 6) % 7;
    const monDate = new Date(nowDate.getFullYear(), nowDate.getMonth(), nowDate.getDate() - dowMon);
    const dowLetters = ['M', 'T', 'W', 'T', 'F', 'S', 'S'];
    const weekDays = dowLetters.map((dl, idx) => {
      const dObj = new Date(monDate.getFullYear(), monDate.getMonth(), monDate.getDate() + idx);
      return [dl, dObj.getDate(), dObj.getMonth() === m];
    });
    return `<div class="week">${weekDays.map(([dl, dn, sameM]) => {
      const isNow = todayMatch && sameM && dn === todayDay;
      const isSel = sameM && dn === state.calSelectedDay;
      const hasEv = sameM && eventsSet.has(dn);
      return `<button class="wd${isNow ? ' now' : ''}${isSel ? ' sel' : ''}" data-cal-day="${dn}">
        <em>${dl}</em><b class="num">${dn}</b>${hasEv ? '<i class="ev"></i>' : ''}
      </button>`;
    }).join('')}</div>`;
  }

  function buildCalAgendaSlotHtml() {
    const y = state.calYear;
    const m = state.calMonth;
    const nowDate = new Date();
    const todayMatch = (y === nowDate.getFullYear() && m === nowDate.getMonth());
    const dayAgenda = (todayMatch && AGENDA_BY_DAY[state.calSelectedDay]) || [
      { t: 'Free', title: `No events scheduled on ${MONTH_NAMES[m].slice(0, 3)} ${state.calSelectedDay}`, col: 'var(--hair)' },
    ];
    return `<div class="cal-evs ell">
      ${dayAgenda.map(ev => `<span class="cal-ev"><span class="reg sm" style="--rc:${ev.col}"></span><b class="num">${ev.t}</b> ${ev.title}</span>`).join('')}
    </div>
    <button class="cal-add" data-cal-add="1" title="Add quick focus reminder">+</button>`;
  }

  function buildMonthGridHtml() {
    const y = state.calYear;
    const m = state.calMonth;
    const nowDate = new Date();
    const todayDay = nowDate.getDate();
    const todayMatch = (y === nowDate.getFullYear() && m === nowDate.getMonth());
    const eventsSet = todayMatch ? new Set(Object.keys(AGENDA_BY_DAY).map(Number)) : new Set([4, 15, 22]);

    const first = new Date(y, m, 1);
    const startOffset = (first.getDay() + 6) % 7;
    const daysInMonth = new Date(y, m + 1, 0).getDate();
    const prevDays = new Date(y, m, 0).getDate();

    const cells = [];
    for (let i = startOffset - 1; i >= 0; i--) cells.push({ n: prevDays - i, out: true });
    for (let d = 1; d <= daysInMonth; d++) cells.push({ n: d, out: false });
    let nextD = 1;
    while (cells.length % 7 !== 0) cells.push({ n: nextD++, out: true });

    const dows = ['M', 'T', 'W', 'T', 'F', 'S', 'S'];
    const gridHtml = cells.map((c, idx) => {
      const wknd = (idx % 7) >= 5;
      const isNow = !c.out && todayMatch && c.n === todayDay;
      const isSel = !c.out && c.n === state.calSelectedDay;
      const hasEv = !c.out && eventsSet.has(c.n);
      return `<button class="cal-d num${c.out ? ' out' : ''}${wknd && !c.out ? ' wknd' : ''}${isNow ? ' now' : ''}${isSel ? ' sel' : ''}" ${c.out ? 'disabled' : `data-cal-day="${c.n}"`}>
        ${c.n}${hasEv ? '<i class="ev"></i>' : ''}
      </button>`;
    }).join('');

    return `
      <div class="cal-dow">${dows.map(x => `<span>${x}</span>`).join('')}</div>
      <div class="cal-grid">${gridHtml}</div>
      <div class="cal-slot" id="calSlot">${buildCalAgendaSlotHtml()}</div>
    `;
  }

  function buildCalendarBodyHtml() {
    return `<div class="cal-inner" id="calInner">${state.calExpanded ? buildMonthGridHtml() : buildWeekStripHtml()}</div>`;
  }

  function renderInboxContent() {
    const mins = getEffectiveMinutes();
    const clkStr = formatClock(mins);
    const dInfo = getDayInfo();

    // Sunrise 07:12 (432m) .. Sunset 17:48 (1068m)
    const sunriseM = 432;
    const sunsetM = 1068;
    const isDay = mins >= sunriseM && mins <= sunsetM;
    const railPct = Math.max(2, Math.min(98, (mins / 1440) * 100));
    const hour = Math.floor(mins / 60);
    const bucketIdx = Math.floor(hour / 2);

    // Realistic hourly stepped temperature profile (11°C overnight -> 18°C mid-afternoon)
    const wxTemps = [22, 18, 16, 26, 44, 68, 86, 98, 82, 62, 42, 28];
    const tempVal = Math.round(11 + (wxTemps[bucketIdx] / 100) * 7);
    const wxBars = wxTemps.map((h, i) => `<i class="${i === bucketIdx ? 'now' : (h >= 62 ? 'warm' : '')}" style="height:${h}%"></i>`).join('');

    const solarStatus = isDay
      ? `Daylight 10h 36m`
      : (mins < sunriseM ? `Sunrise in ${Math.floor((sunriseM - mins) / 60)}h ${(sunriseM - mins) % 60}m` : `Night · Clear Sky`);

    const feedHtml = state.inboxNotifs.length
      ? state.inboxNotifs.map(n => `
          <div class="in-item" data-in-id="${n.id}" style="--ic-c:${n.col}">
            <div class="ih">
              <span class="reg sm" style="--rc:${n.col}"></span>
              <span class="src">${n.src}</span>
              <span class="tm num">${n.time}</span>
              <button class="ix" data-in-dismiss="${n.id}" title="Dismiss">${icon('close', 11)}</button>
            </div>
            <div class="it">${n.title}</div>
            <div class="ib">${n.body}</div>
          </div>`).join('')
      : `<div class="in-empty">${state.quiet ? 'All clear · Quiet mode active' : 'All clear · Zero pending notifications'}</div>`;

    elInbox.innerHTML = `
      <div class="in-atmo stg" style="--st-i:0">
        <div class="in-row1">
          <div>
            <div class="in-clk num">${clkStr}</div>
            <div class="in-date">${dInfo.dayLong}<span>${dInfo.monthShort} ${dInfo.dayNum}</span></div>
          </div>
          <div class="wx">
            <div class="wx-top">${weatherGlyph(isDay)}<span class="wx-temp num">${tempVal}°</span></div>
            <div class="wx-sub">${isDay ? 'Clear' : 'Clear Night'} · <span class="num">11° / 18°</span></div>
          </div>
        </div>
        <div class="wx-viz">
          <div class="wx-bars">${wxBars}</div>
          <div class="solar">
            <div class="solar-rail">
              <span class="day-span"></span>
              <span class="sun-sq${isDay ? '' : ' night'}" style="left:${railPct.toFixed(1)}%"></span>
            </div>
            <div class="solar-times num"><span>07:12 ↑</span><span>${solarStatus}</span><span>↓ 17:48</span></div>
          </div>
        </div>
      </div>

      <div class="cal-zone stg" style="--st-i:1">
        <div class="cal-bar">
          <span class="cal-month" id="calMonthLbl">${MONTH_NAMES[state.calMonth]} ${state.calYear}</span>
          <span class="cal-ctl">
            <span class="cal-nav-wrap${state.calExpanded ? ' open' : ''}" id="calNavWrap">
              <button class="cal-nav" data-cal-nav="-1">‹</button>
              <button class="cal-nav" data-cal-nav="0">Today</button>
              <button class="cal-nav" data-cal-nav="1">›</button>
            </span>
            <button class="cal-tog${state.calExpanded ? ' exp' : ''}" id="calTogBtn" data-cal-toggle="1">
              <span class="cal-tog-lbl">${state.calExpanded ? 'Week' : 'Month'}</span>${icon('chevDown', 11)}
            </button>
          </span>
        </div>
        <div class="cal-body-stage" id="calBodyStage">${buildCalendarBodyHtml()}</div>
      </div>

      <div class="in-feed-wrap stg" style="--st-i:2">
        <div class="in-nh">
          <h3>Notifications</h3>
          <button class="clr" data-in-clear="1">${state.inboxNotifs.length ? 'Clear all' : 'Quiet'}</button>
        </div>
        <div class="in-list" id="inboxList">${feedHtml}</div>
      </div>
    `;
  }

  let calAnimTimer = null;

  function toggleCalendarWithMotion() {
    const stage = document.getElementById('calBodyStage');
    if (!stage) {
      state.calExpanded = !state.calExpanded;
      renderInboxContent();
      return;
    }
    if (calAnimTimer) {
      clearTimeout(calAnimTimer);
      calAnimTimer = null;
    }

    const startH = stage.getBoundingClientRect().height;
    const expanding = !state.calExpanded;
    state.calExpanded = expanding;

    // Update header toggle & nav controls smoothly in-place (chevron rotates 180deg)
    const navWrap = document.getElementById('calNavWrap');
    if (navWrap) navWrap.classList.toggle('open', expanding);
    const togBtn = document.getElementById('calTogBtn');
    if (togBtn) {
      togBtn.classList.toggle('exp', expanding);
      const lbl = togBtn.querySelector('.cal-tog-lbl');
      if (lbl) lbl.textContent = expanding ? 'Week' : 'Month';
    }

    if (expanding) {
      // EXPAND (Week -> Month): measure natural month height with height:auto first
      stage.classList.remove('collapsing');
      stage.style.transition = 'none';
      stage.innerHTML = `<div class="cal-inner cal-enter" id="calInner">${buildMonthGridHtml()}</div>`;
      stage.style.height = 'auto';
      const targetH = stage.getBoundingClientRect().height;
      stage.style.height = `${startH}px`;
      void stage.offsetHeight;

      stage.style.transition = '';
      stage.style.height = `${targetH}px`;
      const inner = document.getElementById('calInner');
      if (inner) inner.classList.remove('cal-enter');

      const dur = scaledMs(state.motion.enterMs);
      idleMon.pulse('cal-expand', dur, 'CAL-EXPAND');
      calAnimTimer = setTimeout(() => {
        calAnimTimer = null;
        if (stage) stage.style.height = 'auto';
      }, dur + 24);
    } else {
      // COLLAPSE (Month -> Week): keep month pane clipped & fading out while shutter shrinks to week height
      const prevInner = document.getElementById('calInner');
      const prevMonthHtml = prevInner ? prevInner.innerHTML : buildMonthGridHtml();

      stage.style.transition = 'none';
      stage.innerHTML = `<div class="cal-inner" id="calInner">${buildWeekStripHtml()}</div><div class="cal-month-over" id="calMonthOver">${prevMonthHtml}</div>`;
      const inner = document.getElementById('calInner');
      const targetH = inner ? inner.getBoundingClientRect().height : 46;

      stage.style.height = `${startH}px`;
      void stage.offsetHeight;

      stage.classList.add('collapsing');
      stage.style.transition = '';
      stage.style.height = `${targetH}px`;
      const over = document.getElementById('calMonthOver');
      if (over) over.classList.add('fade-out');

      const dur = scaledMs(state.motion.exitMs);
      idleMon.pulse('cal-collapse', dur, 'CAL-COLLAPSE');
      calAnimTimer = setTimeout(() => {
        calAnimTimer = null;
        const ov = document.getElementById('calMonthOver');
        if (ov) ov.remove();
        stage.classList.remove('collapsing');
        stage.style.height = 'auto';
      }, dur + 24);
    }
  }

  /* ---------------------------------------------------------------- SURFACE 02D: sigv-media (M1 + 32-Band FFT) */
  const FFT_BANDS = 32;
  const fftBars = new Float32Array(FFT_BANDS);
  const fftCaps = new Float32Array(FFT_BANDS);
  const fftCapHold = new Float32Array(FFT_BANDS);
  let fftRafId = null;
  let fftLastTs = 0;

  function renderMediaContent() {
    const { trk, coverWall, mT } = applyPerTrackMediaChroma();
    const pct = Math.min(100, Math.max(0, (trk.posSec / trk.durSec) * 100));
    const badgeSw = ['sig-vivid', 'sig-soft', 'sig-secondary'].map(k => `<i style="background:${mT[k]}"></i>`).join('');

    let colsHtml = '';
    for (let i = 0; i < FFT_BANDS; i++) {
      colsHtml += `<span class="fft-col"><b class="fft-bar"></b><i class="fft-cap"></i></span>`;
    }

    const queueHtml = state.showQueue ? `<div class="mp-queue">
      ${TRACKS.map((t, i) => `
        <button class="mp-qrow${i === state.trackIdx ? ' on' : ''}" data-media-pick="${i}">
          <span class="qix">0${i + 1}</span>
          <span class="ell">${t.title} — ${t.artist}</span>
          <span class="qdur">${formatSec(t.durSec)}</span>
        </button>`).join('')}
    </div>` : '';

    elMedia.innerHTML = `
      <div class="mp-sleeve stg" style="--st-i:0;background-image:url('${coverWall.path}')">
        <span class="top-tag"><span class="reg sm"></span>${trk.src}</span>
        <span class="chroma-badge" title="Per-track independent album chroma">${badgeSw}</span>
      </div>
      <div class="mp-body">
        <div class="stg" style="--st-i:1">
          <div class="mp-track ell">${trk.title}</div>
          <div class="mp-artist ell">${trk.artist}</div>
          <div class="mp-album ell">${trk.album}</div>
        </div>

        <div class="mp-viz-wrap stg" style="--st-i:2">
          <div class="mp-viz${state.playing ? '' : ' silent'}" id="mediaFft" aria-label="32-band PipeWire FFT">${colsHtml}</div>
          <div class="mp-seek-wrap">
            <div class="mp-seek-hit" id="mediaSeekHit" title="Click or drag to seek">
              <div class="mp-seek">
                <span class="fill" id="mediaSeekFill" style="width:${pct.toFixed(2)}%"></span>
                <span class="head" id="mediaSeekHead" style="left:${pct.toFixed(2)}%"></span>
              </div>
            </div>
            <div class="wf-times num"><span id="mediaTimeCur">${formatSec(trk.posSec)}</span><span id="mediaTimeTot">${formatSec(trk.durSec)}</span></div>
          </div>
        </div>

        <div class="mp-actions stg" style="--st-i:3">
          <div class="mp-trans">
            <button data-media-act="prev" title="Previous Track">${icon('prev', 16)}</button>
            <button class="play-main" data-media-act="play" title="Play / Pause">${icon(state.playing ? 'pause' : 'play', 17)}</button>
            <button data-media-act="next" title="Next Track">${icon('next', 16)}</button>
          </div>
          <div class="mp-vol-mini">
            <button class="${state.shuffle ? 'on' : ''}" data-media-act="shuffle" title="Shuffle">${icon('shuffle', 15)}</button>
            <button class="${state.showQueue ? 'on' : ''}" data-media-act="queue" title="Track Queue">${icon('list', 15)}</button>
          </div>
        </div>
        ${queueHtml}
      </div>
    `;
  }

  function zeroFftVisuals() {
    fftBars.fill(0);
    fftCaps.fill(0);
    fftCapHold.fill(0);
    const viz = document.getElementById('mediaFft');
    if (!viz) return;
    viz.classList.add('silent');
    const bars = viz.querySelectorAll('.fft-bar');
    const caps = viz.querySelectorAll('.fft-cap');
    for (let i = 0; i < bars.length; i++) {
      bars[i].style.height = '0%';
      caps[i].style.bottom = '0px';
    }
  }

  function stopMediaFft() {
    if (fftRafId != null) {
      cancelAnimationFrame(fftRafId);
      fftRafId = null;
    }
    fftLastTs = 0;
    zeroFftVisuals();
    idleMon.setActive('fft', null);
  }

  function startMediaFft() {
    if (fftRafId != null) return;
    if (!state.playing || state.openSurf !== 'media') return;

    const viz = document.getElementById('mediaFft');
    if (viz) viz.classList.remove('silent');
    idleMon.setActive('fft', { hz: 60, wakeups: 60, gpu: 2.1, label: 'FFT 32-BAND' });
    fftLastTs = performance.now();

    function step(now) {
      if (!state.playing || state.openSurf !== 'media') {
        stopMediaFft();
        return;
      }
      const dt = Math.min(0.05, Math.max(0.004, (now - fftLastTs) / 1000));
      fftLastTs = now;

      const trk = TRACKS[state.trackIdx];
      // Advance MPRIS2 playback smoothly
      trk.posSec += dt;
      if (trk.posSec >= trk.durSec) {
        trk.posSec = 0;
        switchTrack(1);
        return;
      }

      // Logarithmic frequency-domain synthesized energy (kick bass -> vocal mid -> crisp treble)
      const t = now * 0.001;
      const beatPhase = (t * (trk.bpm / 60)) % 1;
      const kick = Math.pow(Math.max(0, 1 - beatPhase * 2.8), 2.2) * trk.bassBias;
      const snarePhase = ((t * (trk.bpm / 60)) + 0.5) % 1;
      const snare = Math.pow(Math.max(0, 1 - snarePhase * 4.2), 2.5);

      const vizEl = document.getElementById('mediaFft');
      if (vizEl) {
        const bars = vizEl.querySelectorAll('.fft-bar');
        const caps = vizEl.querySelectorAll('.fft-cap');
        const maxH = 30; // 32px container - 2px peak cap

        for (let i = 0; i < FFT_BANDS; i++) {
          const u = i / (FFT_BANDS - 1); // 0 = 32Hz sub-bass, 1 = 16kHz treble
          const bassEnv = Math.exp(-u * 3.8) * (0.34 + kick * 0.68);
          const midEnv = Math.exp(-Math.pow((u - 0.36) / 0.22, 2)) * (0.26 + snare * 0.42 + 0.18 * Math.sin(t * 5.2 + i * 0.7));
          const highEnv = Math.exp(-Math.pow((u - 0.76) / 0.24, 2)) * (0.12 + 0.16 * Math.abs(Math.sin(t * 9.3 + i * 1.4)));
          const shimmer = 0.06 * Math.sin(t * (11 + i * 0.6) + state.trackIdx * 2.1);
          const target = Math.max(0.05, Math.min(0.98, bassEnv + midEnv + highEnv + shimmer));

          // Fast attack, smooth exponential decay
          const k = target > fftBars[i] ? 0.52 : 0.16;
          fftBars[i] += (target - fftBars[i]) * k;

          // Gravity-falling 2px peak cap
          if (fftBars[i] >= fftCaps[i]) {
            fftCaps[i] = fftBars[i];
            fftCapHold[i] = 0.14; // brief 140ms hold at peak
          } else if (fftCapHold[i] > 0) {
            fftCapHold[i] -= dt;
          } else {
            fftCaps[i] = Math.max(fftBars[i], fftCaps[i] - dt * 0.62);
          }

          if (bars[i]) bars[i].style.height = `${Math.round(fftBars[i] * 100)}%`;
          if (caps[i]) caps[i].style.bottom = `${Math.round(fftCaps[i] * maxH)}px`;
        }
      }

      // Sync linear seekbar + bar capsule progress & mini EQ
      syncSeekDom();
      const barEq = document.getElementById('barEq');
      if (barEq) {
        const eb = barEq.children;
        if (eb.length === 3) {
          eb[0].style.height = `${Math.max(2, Math.round(fftBars[2] * 10))}px`;
          eb[1].style.height = `${Math.max(2, Math.round(fftBars[8] * 10))}px`;
          eb[2].style.height = `${Math.max(2, Math.round(fftBars[16] * 10))}px`;
        }
      }

      fftRafId = requestAnimationFrame(step);
    }
    fftRafId = requestAnimationFrame(step);
  }

  function syncSeekDom() {
    const trk = TRACKS[state.trackIdx];
    const pct = Math.min(100, Math.max(0, (trk.posSec / trk.durSec) * 100));
    const fill = document.getElementById('mediaSeekFill');
    const head = document.getElementById('mediaSeekHead');
    const cur = document.getElementById('mediaTimeCur');
    const barPg = document.getElementById('barMediaPg');
    if (fill) fill.style.width = `${pct.toFixed(2)}%`;
    if (head) head.style.left = `${pct.toFixed(2)}%`;
    if (cur) cur.textContent = formatSec(trk.posSec);
    if (barPg) barPg.style.width = `${pct.toFixed(2)}%`;
  }

  function switchTrack(deltaOrIdx, isDirect) {
    if (isDirect) {
      state.trackIdx = (deltaOrIdx + TRACKS.length) % TRACKS.length;
    } else if (state.shuffle) {
      let next = state.trackIdx;
      while (next === state.trackIdx && TRACKS.length > 1) {
        next = Math.floor(Math.random() * TRACKS.length);
      }
      state.trackIdx = next;
    } else {
      state.trackIdx = (state.trackIdx + deltaOrIdx + TRACKS.length) % TRACKS.length;
    }
    const wasOpen = state.openSurf === 'media';
    applyPerTrackMediaChroma();
    renderBar();
    if (wasOpen) {
      renderMediaContent();
      if (state.playing) startMediaFft();
      else zeroFftVisuals();
    }
    logEvent(`media -> ${TRACKS[state.trackIdx].title}`);
  }

  function togglePlay() {
    state.playing = !state.playing;
    syncBarStatusBitsInPlace();
    if (state.openSurf === 'media') {
      const btn = elMedia.querySelector('[data-media-act="play"]');
      if (btn) btn.innerHTML = icon(state.playing ? 'pause' : 'play', 17);
      if (state.playing) startMediaFft();
      else stopMediaFft();
    }
    logEvent(state.playing ? 'media playing · FFT active' : 'media paused · FFT zero-idle');
  }

  /* ---------------------------------------------------------------- SURFACE 02C: sigv-tray */
  function renderTrayContent() {
    const g0 = TRAY_APPS.filter(x => x.group === 0);
    const g1 = TRAY_APPS.filter(x => x.group === 1);
    elTray.innerHTML = `
      ${g0.map(a => `<button class="ts-btn${a.active ? ' active' : ''}" data-tray-id="${a.id}" title="${a.name}">${icon(a.ic, 16)}</button>`).join('')}
      <span class="ts-div"></span>
      ${g1.map(a => `<button class="ts-btn${a.active ? ' active' : ''}" data-tray-id="${a.id}" title="${a.name}">${icon(a.ic, 16)}</button>`).join('')}
    `;
  }

  function positionTrayPopover() {
    const trig = document.getElementById('barTrayBtn');
    if (!trig) return;
    const deskR = elDesk.getBoundingClientRect();
    const trigR = trig.getBoundingClientRect();
    const scaleX = deskR.width / elDesk.offsetWidth || 1;
    const scaleY = deskR.height / elDesk.offsetHeight || 1;
    const trayW = elTray.offsetWidth || 340;

    if (state.edge === 'left') {
      const topLocal = (trigR.top - deskR.top) / scaleY;
      const clampedTop = Math.max(16, Math.min(elDesk.offsetHeight - 64, topLocal));
      elTray.style.left = '62px';
      elTray.style.right = 'auto';
      elTray.style.top = `${Math.round(clampedTop)}px`;
      elTray.style.bottom = 'auto';
    } else {
      const centerLocal = ((trigR.left + trigR.right) / 2 - deskR.left) / scaleX;
      const leftLocal = Math.max(16, Math.min(elDesk.offsetWidth - trayW - 16, centerLocal - trayW / 2));
      elTray.style.left = `${Math.round(leftLocal)}px`;
      elTray.style.right = 'auto';
      elTray.style.top = state.edge === 'top' ? '52px' : 'auto';
      elTray.style.bottom = state.edge === 'bottom' ? '52px' : 'auto';
    }
  }

  /* ---------------------------------------------------------------- SURFACE 03: sigv-launcher + Safe Math Parser */
  function safeEvalMath(expr) {
    const cleaned = expr.trim();
    if (!cleaned) return { empty: true };
    const tokens = [];
    let i = 0;
    while (i < cleaned.length) {
      const ch = cleaned[i];
      if (/\s/.test(ch)) { i++; continue; }
      if ('+-*/%^(),'.includes(ch)) { tokens.push({ t: 'op', v: ch }); i++; continue; }
      // Hex / Binary / Octal / Decimal numbers
      if (/[0-9.]/.test(ch)) {
        const rest = cleaned.slice(i);
        let m;
        if ((m = rest.match(/^0x[0-9a-fA-F]+/))) {
          tokens.push({ t: 'num', v: parseInt(m[0], 16) }); i += m[0].length; continue;
        }
        if ((m = rest.match(/^0b[01]+/))) {
          tokens.push({ t: 'num', v: parseInt(m[0].slice(2), 2) }); i += m[0].length; continue;
        }
        if ((m = rest.match(/^0o[0-7]+/))) {
          tokens.push({ t: 'num', v: parseInt(m[0].slice(2), 8) }); i += m[0].length; continue;
        }
        if ((m = rest.match(/^(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?/i))) {
          tokens.push({ t: 'num', v: parseFloat(m[0]) }); i += m[0].length; continue;
        }
        return { error: 'Invalid number' };
      }
      if (/[a-zA-Z_]/.test(ch)) {
        const m = cleaned.slice(i).match(/^[a-zA-Z_][a-zA-Z0-9_]*/);
        tokens.push({ t: 'id', v: m[0].toLowerCase() }); i += m[0].length; continue;
      }
      return { error: `Unexpected token '${ch}'` };
    }

    let pos = 0;
    const peek = () => tokens[pos];
    const take = () => tokens[pos++];

    function parseExpr() {
      let left = parseTerm();
      while (peek() && peek().t === 'op' && (peek().v === '+' || peek().v === '-')) {
        const op = take().v;
        const right = parseTerm();
        left = op === '+' ? left + right : left - right;
      }
      return left;
    }

    function parseTerm() {
      let left = parsePower();
      while (peek() && peek().t === 'op' && (peek().v === '*' || peek().v === '/' || peek().v === '%')) {
        const op = take().v;
        const right = parsePower();
        if (op === '*') left *= right;
        else if (op === '/') { if (right === 0) throw new Error('Division by zero'); left /= right; }
        else left %= right;
      }
      return left;
    }

    function parsePower() {
      let base = parseUnary();
      if (peek() && peek().t === 'op' && peek().v === '^') {
        take();
        const exp = parsePower();
        base = Math.pow(base, exp);
      }
      return base;
    }

    function parseUnary() {
      if (peek() && peek().t === 'op' && (peek().v === '-' || peek().v === '+')) {
        const op = take().v;
        const val = parseUnary();
        return op === '-' ? -val : val;
      }
      return parsePrimary();
    }

    const FNS = {
      sqrt: Math.sqrt, abs: Math.abs, sin: Math.sin, cos: Math.cos, tan: Math.tan,
      log: Math.log10, ln: Math.log, round: Math.round, floor: Math.floor, ceil: Math.ceil,
    };
    const CONSTS = { pi: Math.PI, e: Math.E, tau: Math.PI * 2 };

    function parsePrimary() {
      const tk = peek();
      if (!tk) throw new Error('Incomplete expression');
      if (tk.t === 'num') { take(); return tk.v; }
      if (tk.t === 'id') {
        take();
        if (tk.v in CONSTS) return CONSTS[tk.v];
        if (tk.v in FNS) {
          if (!peek() || peek().v !== '(') throw new Error(`Expected '(' after ${tk.v}`);
          take();
          const arg = parseExpr();
          if (!peek() || peek().v !== ')') throw new Error("Missing ')'");
          take();
          return FNS[tk.v](arg);
        }
        throw new Error(`Unknown symbol '${tk.v}'`);
      }
      if (tk.t === 'op' && tk.v === '(') {
        take();
        const val = parseExpr();
        if (!peek() || peek().v !== ')') throw new Error("Missing ')'");
        take();
        return val;
      }
      throw new Error('Syntax error');
    }

    try {
      const val = parseExpr();
      if (pos !== tokens.length) return { error: 'Trailing input' };
      if (!Number.isFinite(val)) return { error: 'Result out of range' };
      return { value: val };
    } catch (err) {
      return { error: err.message };
    }
  }

  function fuzzyScore(text, query) {
    if (!query) return { score: 1, html: text };
    const tl = text.toLowerCase();
    const ql = query.toLowerCase();
    const idx = tl.indexOf(ql);
    if (idx >= 0) {
      const html = text.slice(0, idx) + `<mark>${text.slice(idx, idx + query.length)}</mark>` + text.slice(idx + query.length);
      return { score: 100 - idx, html };
    }
    let qi = 0;
    let out = '';
    let streak = 0;
    let score = 0;
    for (let i = 0; i < text.length; i++) {
      if (qi < ql.length && tl[i] === ql[qi]) {
        out += `<mark>${text[i]}</mark>`;
        qi++;
        streak++;
        score += 10 + streak * 4;
      } else {
        out += text[i];
        streak = 0;
      }
    }
    return qi === ql.length ? { score, html: out } : null;
  }

  let currentLauncherItems = [];

  function computeLauncherResults() {
    const raw = state.lcQuery;
    let mode = state.lcMode;
    let q = raw;

    if (raw.startsWith('>')) { mode = 'cmd'; q = raw.slice(1).trim(); }
    else if (raw.startsWith('=')) { mode = 'calc'; q = raw.slice(1).trim(); }

    if (mode === 'calc') {
      const expr = q || '1920 * 1080 / 4';
      const ev = safeEvalMath(expr);
      if (ev.error || ev.empty) {
        return { mode, calc: ev, items: [] };
      }
      const n = ev.value;
      const isInt = Math.abs(n - Math.round(n)) < 1e-9;
      const intVal = Math.round(n);
      const plain = isInt ? String(intVal) : String(+n.toFixed(6));
      const grouped = isInt ? plain.replace(/\B(?=(\d{3})+(?!\d))/g, ' ') : plain;
      const hex = isInt && intVal >= 0 ? '0x' + intVal.toString(16).toUpperCase() : '—';
      const oct = isInt && intVal >= 0 ? '0o' + intVal.toString(8) : '—';
      const ratio = isInt && intVal > 0 && intVal <= 1920 * 1080
        ? `${((intVal / (1920 * 1080)) * 100).toFixed(1)}% · 1080p`
        : (isInt && intVal >= 0 && intVal < 65536 ? '0b' + intVal.toString(2) : 'FLOAT64');
      return {
        mode,
        calc: { value: n, plain, grouped, hex, oct, ratio, expr },
        items: [
          { kind: 'copy', copyText: plain, ic: 'calc', nmHtml: plain, ds: 'Copy decimal result to clipboard', badge: '↵ Copy' },
          ...(hex !== '—' ? [{ kind: 'copy', copyText: hex, ic: 'calc', nmHtml: hex, ds: 'Copy hexadecimal literal', kcap: 'HEX' }] : []),
        ],
      };
    }

    if (mode === 'cmd') {
      const matched = COMMANDS.map(c => {
        const m = fuzzyScore(c.name, q);
        if (!m && !c.desc.toLowerCase().includes(q.toLowerCase())) return null;
        return { kind: 'cmd', cmd: c, score: m ? m.score : 10, ic: c.ic, nmHtml: m ? m.html : c.name, ds: c.desc, kcap: c.kcap, isCmd: true };
      }).filter(Boolean).sort((a, b) => b.score - a.score);
      return { mode, items: matched };
    }

    if (mode === 'files') {
      const matched = FILES.map(f => {
        const m = fuzzyScore(f.name, q);
        if (!m && !f.desc.toLowerCase().includes(q.toLowerCase())) return null;
        return { kind: 'file', file: f, score: m ? m.score : 10, ic: f.ic, nmHtml: m ? m.html : f.name, ds: f.desc, mt: f.meta };
      }).filter(Boolean).sort((a, b) => b.score - a.score);
      return { mode, items: matched };
    }

    // Apps mode
    if (!q.trim()) {
      const pins = [
        { kind: 'app', app: APPS[0] },
        { kind: 'app', app: APPS[2] },
        { kind: 'app', app: APPS[1] },
        { kind: 'app', app: APPS[11] },
      ];
      const recents = [APPS[7], APPS[8], APPS[9]].map(a => ({ kind: 'app', app: a, ic: a.ic, nmHtml: a.name, ds: a.desc, mt: a.tag }));
      return { mode, emptyPins: pins, items: [...pins.map(p => ({ kind: 'app', app: p.app })), ...recents], recents };
    }

    const matched = APPS.map(a => {
      const m = fuzzyScore(a.name, q);
      if (!m && !a.desc.toLowerCase().includes(q.toLowerCase())) return null;
      return { kind: 'app', app: a, score: m ? m.score : 8, ic: a.ic, nmHtml: m ? m.html : a.name, ds: a.desc, mt: a.tag };
    }).filter(Boolean).sort((a, b) => b.score - a.score);
    return { mode, items: matched };
  }

  function renderLauncherContent(fullRebuild) {
    const res = computeLauncherResults();
    currentLauncherItems = res.items;
    if (state.lcSel >= currentLauncherItems.length) state.lcSel = Math.max(0, currentLauncherItems.length - 1);

    const modes = [
      ['apps', 'Apps'],
      ['cmd', 'Commands'],
      ['calc', 'Calculator'],
      ['files', 'Files'],
    ];

    if (fullRebuild || !document.getElementById('lcInput')) {
      const pfx = res.mode === 'cmd' ? '&gt;' : (res.mode === 'calc' ? '=' : '');
      elLauncher.innerHTML = `
        <div class="lc-top">
          <div class="lc-pivbar">
            <div class="lc-modes" id="lcModes">
              <span class="lc-piv-blade" id="lcPivBlade"></span>
              ${modes.map(([id, nm]) => `<button data-lc-mode="${id}" class="${res.mode === id ? 'on' : ''}">${nm}</button>`).join('')}
            </div>
            <span class="lc-tab-hint">Tab ↹</span>
          </div>
          <div class="lc-head">
            ${icon('search', 19)}
            <div class="q-wrap">
              <span class="pfx" id="lcPfx" style="${pfx ? '' : 'display:none'}">${pfx}</span>
              <input class="lc-input" id="lcInput" type="text" autocomplete="off" spellcheck="false"
                placeholder="Search apps, > commands, or = math…" value="">
            </div>
          </div>
        </div>
        <div id="lcBody"></div>
        <div class="lc-ft" id="lcFoot"></div>
      `;
    } else {
      // Update active pivot tab without recreating the text input
      const pfxEl = document.getElementById('lcPfx');
      const showPfx = (res.mode === 'cmd' && !state.lcQuery.startsWith('>'))
        ? '>'
        : ((res.mode === 'calc' && !state.lcQuery.startsWith('=')) ? '=' : '');
      if (pfxEl) {
        pfxEl.textContent = showPfx;
        pfxEl.style.display = showPfx ? '' : 'none';
      }
      elLauncher.querySelectorAll('[data-lc-mode]').forEach(b => {
        b.classList.toggle('on', b.dataset.lcMode === res.mode);
      });
    }

    renderLauncherBody(res);
  }

  function renderLauncherBody(res) {
    const bodyEl = document.getElementById('lcBody');
    const footEl = document.getElementById('lcFoot');
    if (!bodyEl || !footEl) return;

    const rowHtml = (it, idx, compact) => {
      const sel = idx === state.lcSel;
      const right = sel
        ? (it.kind === 'app' && it.app && it.app.win
          ? `<span class="act-sec">Ctrl+↵ Col</span><span class="act-pri">↵ Focus</span>`
          : `<span class="act-pri">${it.badge || '↵ Run'}</span>`)
        : `${it.kcap ? `<span class="kcap">${it.kcap}</span>` : ''}${it.mt ? `<span class="mt">${it.mt}</span>` : ''}`;

      return `<button class="lr stg${sel ? ' sel' : ''}${compact ? ' compact' : ''}" data-lc-idx="${idx}" style="--st-i:${Math.min(idx, 4)}">
        <span class="f-blade"></span>
        <span class="ic-tile">${icon(it.ic, 16)}</span>
        <span class="txt"><span class="nm${it.isCmd ? ' mono-cmd' : ''}">${it.nmHtml}</span><span class="ds">${it.ds}</span></span>
        <span class="meta">${right}</span>
      </button>`;
    };

    let footCount = `${res.items.length} matches`;
    if (res.mode === 'calc') {
      const c = res.calc;
      if (c.error) {
        bodyEl.innerHTML = `<div class="lc-calc"><div><div class="res err">${c.error}</div><div class="sub">Try e.g. 1920 * 1080 / 4, 0xFF * 2, or sqrt(256)</div></div></div>`;
        footCount = 'Syntax check';
      } else {
        bodyEl.innerHTML = `
          <div class="lc-calc">
            <div><div class="res num">${c.grouped}</div><div class="sub">${c.expr} · Press Enter to copy</div></div>
            <div class="units num">
              <span><em>HEX</em>${c.hex}</span>
              <span><em>OCT</em>${c.oct}</span>
              <span><em>META</em>${c.ratio}</span>
            </div>
          </div>
          <div class="lc-list">${res.items.map((it, i) => rowHtml(it, i, true)).join('')}</div>`;
        footCount = 'Instant evaluator';
      }
    } else if (res.emptyPins) {
      bodyEl.innerHTML = `
        <div class="lc-sec-lb"><span>Pinned</span><span>4</span></div>
        <div class="lc-pins">
          ${res.emptyPins.map((p, i) => `<button class="lc-pin stg${i === state.lcSel ? ' sel' : ''}" data-lc-idx="${i}" style="--st-i:${i}">
            ${icon(p.app.ic, 17)}<span class="nm">${p.app.name === 'Configure SIGV' ? 'Settings' : p.app.name}</span>
          </button>`).join('')}
        </div>
        <div class="lc-sec-lb" style="padding-top:4px"><span>Recent</span><span></span></div>
        <div class="lc-list" style="padding-top:2px">
          ${res.recents.map((it, ri) => rowHtml(it, ri + 4, false)).join('')}
        </div>`;
      footCount = 'Pinned + Recent';
    } else if (!res.items.length) {
      bodyEl.innerHTML = `<div class="lc-list"><div style="padding:26px 24px;color:var(--tx3);font-size:13px">No matching items for "${state.lcQuery}"</div></div>`;
    } else {
      bodyEl.innerHTML = `<div class="lc-list">${res.items.slice(0, 6).map((it, i) => rowHtml(it, i, false)).join('')}</div>`;
    }

    footEl.innerHTML = `<span><b>↑↓</b>Select</span><span><b>↵</b>Open</span><span><b>Tab</b>Mode</span><span class="sp">${footCount} · <b>Esc</b></span>`;
  }

  function syncLauncherPivotBlade(animate) {
    const wrap = document.getElementById('lcModes');
    const blade = document.getElementById('lcPivBlade');
    if (!wrap || !blade) return;
    const activeBtn = wrap.querySelector('button.on');
    if (!activeBtn) return;

    if (!animate) blade.style.transition = 'none';
    blade.style.transform = `translate3d(${activeBtn.offsetLeft}px, 0, 0)`;
    blade.style.width = `${activeBtn.offsetWidth}px`;
    if (!animate) {
      void blade.offsetWidth;
      blade.style.transition = '';
    } else {
      idleMon.pulse('lc-pivot', scaledMs(state.motion.bladeMs), 'PIVOT-BLADE');
    }
  }

  function executeLauncherItem(idx) {
    const it = currentLauncherItems[idx];
    if (!it) return;
    closeSurface('launcher', false);

    if (it.kind === 'copy') {
      if (navigator.clipboard && navigator.clipboard.writeText) {
        navigator.clipboard.writeText(it.copyText).catch(() => {});
      }
      fireNotification('sys', { title: 'Copied to clipboard', body: `${it.copyText} · ready to paste` });
      return;
    }

    if (it.kind === 'cmd') {
      const id = it.cmd.id;
      if (id === 'ws-next') stepWorkspace(1);
      else if (id === 'ws-prev') stepWorkspace(-1);
      else if (id === 'pol-tog') { state.pol = state.pol === 'dark' ? 'light' : 'dark'; applyGlobalTheme(); }
      else if (id === 'mat-tog') { state.mat = state.mat === 'blur' ? 'matte' : 'blur'; applyGlobalTheme(); }
      else if (id === 'edge-cyc') cycleBarEdge();
      else if (id === 'lab-tog') toggleLab();
      else if (id === 'settings') {
        fireNotification('sys', { src: 'SIGV Settings (Draft)', title: 'Deferred beyond Stage 2', body: 'Use Motion Lab [`] to tune chroma, bar & curves.' });
      } else {
        applyGlobalTheme();
        fireNotification('sys', { title: 'SIGV hot-reloaded', body: 'Dynamic OKLCH chroma & layer tokens synced.' });
      }
      return;
    }

    if (it.kind === 'file') {
      if (it.file.win === 'helix') {
        state.helixTab = it.file.tab || 0;
        focusWindow('helix', true);
      } else {
        fireNotification('sys', { src: 'Files', title: it.file.name, body: it.file.desc });
      }
      return;
    }

    if (it.kind === 'app' && it.app) {
      if (it.app.act === 'settings') {
        fireNotification('sys', { src: 'SIGV Settings (Draft)', title: 'Settings window deferred', body: 'Stage 2 focuses on the 8 locked Shell surfaces; open Motion Lab [`] for live controls.' });
        return;
      }
      if (it.app.act === 'media') {
        openSurface('media');
        return;
      }
      if (it.app.win) {
        focusWindow(it.app.win, true);
        return;
      }
      fireNotification('sys', { src: it.app.name, title: `Launched ${it.app.name}`, body: it.app.desc });
    }
  }

  /* ---------------------------------------------------------------- SURFACE 04: sigv-osd */
  let osdTimer = null;
  let osdVisible = false;

  function showOsd(kind, value, labelOverride) {
    const ticks4 = '<span class="ticks"><i></i><i></i><i></i><i></i></span>';
    const map = {
      vol:  ['vol',  '',     'Speakers', `${value}`],
      peak: ['vol',  'peak', 'Overdrive', `${value}`],
      mute: ['mute', 'mute', 'Speakers', 'MUTED'],
      bri:  ['bri',  'sec',  'Display',  `${value}`],
      prof: ['perf', 'tog',  'Profile',  labelOverride || PROFILES[state.profileIdx].osd],
    };
    const effKind = (kind === 'vol' && value > 90) ? 'peak' : kind;
    const [ic, cls, lb, valTxt] = map[effKind] || map.vol;
    const pct = effKind === 'mute' ? 100 : (effKind === 'prof' ? 0 : Math.min(100, Math.max(0, value)));

    const alreadySame = osdVisible && elOsd.dataset.osdKind === effKind;
    elOsd.dataset.osdKind = effKind;
    elOsd.className = `sf osd sigv-surf ${cls}${osdVisible ? ' is-open' : ''}`;

    if (alreadySame && elOsd.querySelector('.fill')) {
      // Rapid-fire debounce: update width & numeric readout smoothly without flicker!
      elOsd.querySelector('.fill').style.width = `${pct}%`;
      elOsd.querySelector('.val').textContent = valTxt;
      idleMon.pulse('osd-trk', scaledMs(state.motion.osdTrackMs), 'OSD-TRACK');
    } else {
      elOsd.classList.add('instant');
      elOsd.innerHTML = `
        <span class="fill" style="width:${pct}%"></span>
        ${(effKind === 'mute' || effKind === 'prof') ? '' : ticks4}
        <span class="l">${icon(ic, 17)}<span class="lb">${lb}</span></span>
        <span class="val num">${valTxt}</span>
      `;
      void elOsd.offsetWidth;
      elOsd.classList.remove('instant');
      if (!osdVisible) {
        osdVisible = true;
        elOsd.classList.add('is-open');
        idleMon.pulse('osd-in', scaledMs(state.motion.osdInMs), 'OSD-ENTER');
      } else {
        idleMon.pulse('osd-trk', scaledMs(state.motion.osdTrackMs), 'OSD-TRACK');
      }
    }

    if (osdTimer) clearTimeout(osdTimer);
    osdTimer = setTimeout(() => {
      osdVisible = false;
      elOsd.classList.remove('is-open');
      idleMon.pulse('osd-out', scaledMs(state.motion.osdOutMs), 'OSD-EXIT');
    }, scaledMs(1400));
  }

  /* ---------------------------------------------------------------- SURFACE 05: sigv-notify (Hover Pause + FLIP) */
  let activeToasts = [];
  let toastSeq = 200;
  let toastRafId = null;
  let toastLastTs = 0;

  function fireNotification(preset, override) {
    toastSeq += 1;
    const id = toastSeq;
    const wThumb = CL.WALLS[(state.wallIdx + 3) % CL.WALLS.length];
    const presets = {
      build: {
        cls: '', col: 'var(--v)', src: 'Cargo', age: 'Now',
        title: 'Release build finished', body: 'sigv 0.1.0 compiled in 41.2s · zero warnings.',
      },
      msg: {
        cls: 'sec', col: 'var(--sec)', src: 'Signal', age: 'Now',
        thumb: wThumb ? wThumb.thumb : null,
        title: 'Mira Okafor', body: 'Win8 expo deceleration on 0px blades feels razor sharp.',
      },
      alert: {
        cls: 'alert', col: 'var(--ter)', src: 'Battery Low', age: 'Now',
        title: '8% remaining', body: 'Switched to power saver. Connect charger soon.',
        action: 'Suspend now',
      },
      sys: {
        cls: '', col: 'var(--v)', src: 'SIGV Chroma', age: 'Now',
        title: `${activeWall().id} · ${activeWall().label}`,
        body: `WCAG ${activeTokens().contrast.text}:1 · OKLCH 6-color tokens active.`,
      },
    };
    const spec = Object.assign({}, presets[preset] || presets.build, override || {});

    // Always append to Inbox notification log
    state.inboxNotifs.unshift({
      id, src: spec.src, col: spec.col, time: formatClock(getEffectiveMinutes()),
      title: spec.title, body: spec.body,
    });
    if (state.inboxNotifs.length > 12) state.inboxNotifs.pop();
    syncBarStatusBitsInPlace();
    if (state.openSurf === 'inbox') renderInboxContent();

    // Respect Quiet/DND unless explicitly triggered from Lab or Alert
    if (state.quiet && preset !== 'alert' && !override?.force) {
      logEvent(`notify queued silently (${spec.src})`);
      return;
    }

    // Enforce max 3 visible cards simultaneously
    while (activeToasts.length >= 3) {
      dismissToast(activeToasts[activeToasts.length - 1].id);
    }

    const card = document.createElement('div');
    card.className = `sf ntf ${spec.cls}`;
    card.dataset.toastId = String(id);
    card.innerHTML = `
      <div class="nh">
        <span class="reg sm" style="--rc:${spec.col}"></span>
        <span class="src">${spec.src}</span>
        <span>· ${spec.age}</span>
        <button class="x" data-toast-x="${id}" title="Dismiss">${icon('close', 12)}</button>
      </div>
      <div class="nb">
        ${spec.thumb ? `<div class="th" style="background-image:url('${spec.thumb}')"></div>` : ''}
        <div style="min-width:0">
          <div class="tt ell">${spec.title}</div>
          <div class="bd">${spec.body}</div>
          ${spec.action ? `<button class="inline-act" data-toast-act="${id}">${spec.action} ${icon('arrow', 12)}</button>` : ''}
        </div>
      </div>
      <div class="cd"><b style="transform:scaleX(1)"></b></div>
    `;

    const rec = { id, el: card, totalMs: 5000, remMs: 5000, hovered: false };
    card.addEventListener('mouseenter', () => { rec.hovered = true; syncToastTicker(); });
    card.addEventListener('mouseleave', () => { rec.hovered = false; syncToastTicker(); });

    // Capture existing card rects for FLIP reflow
    const prevTops = new Map();
    for (const t of activeToasts) prevTops.set(t.id, t.el.getBoundingClientRect().top);

    elNotify.prepend(card);
    activeToasts.unshift(rec);

    // Apply FLIP shift on displaced cards
    for (const t of activeToasts) {
      if (t.id === id) continue;
      const oldTop = prevTops.get(t.id);
      if (oldTop == null) continue;
      const dy = oldTop - t.el.getBoundingClientRect().top;
      if (Math.abs(dy) > 0.5) {
        t.el.style.transition = 'none';
        t.el.style.transform = `translate3d(0, ${dy}px, 0)`;
        void t.el.offsetWidth;
        t.el.style.transition = '';
        t.el.style.transform = 'translate3d(0, 0, 0)';
      }
    }

    requestAnimationFrame(() => {
      card.classList.add('in');
    });
    idleMon.pulse(`ntf-in-${id}`, scaledMs(state.motion.enterMs), 'NOTIFY-IN');
    syncToastTicker();
    logEvent(`sigv-notify +1 (${spec.src})`);
  }

  function dismissToast(id) {
    const idx = activeToasts.findIndex(t => t.id === id);
    if (idx < 0) return;
    const [rec] = activeToasts.splice(idx, 1);
    rec.el.classList.remove('in');
    rec.el.classList.add('out');
    const dur = scaledMs(state.motion.exitMs);
    idleMon.pulse(`ntf-out-${id}`, dur, 'NOTIFY-OUT');
    syncToastTicker();

    setTimeout(() => {
      const prevTops = new Map();
      for (const t of activeToasts) prevTops.set(t.id, t.el.getBoundingClientRect().top);
      rec.el.remove();
      for (const t of activeToasts) {
        const oldTop = prevTops.get(t.id);
        if (oldTop == null) continue;
        const dy = oldTop - t.el.getBoundingClientRect().top;
        if (Math.abs(dy) > 0.5) {
          t.el.style.transition = 'none';
          t.el.style.transform = `translate3d(0, ${dy}px, 0)`;
          void t.el.offsetWidth;
          t.el.style.transition = '';
          t.el.style.transform = 'translate3d(0, 0, 0)';
        }
      }
    }, dur + 16);
  }

  function syncToastTicker() {
    const anyCounting = activeToasts.some(t => !t.hovered);
    if (!anyCounting) {
      if (toastRafId != null) {
        cancelAnimationFrame(toastRafId);
        toastRafId = null;
      }
      toastLastTs = 0;
      idleMon.setActive('notify', null);
      return;
    }
    if (toastRafId != null) return;
    idleMon.setActive('notify', { hz: 60, wakeups: 60, gpu: 0.6, label: 'NOTIFY-CD' });
    toastLastTs = performance.now();

    function tick(now) {
      const dt = Math.min(80, Math.max(0, now - toastLastTs));
      toastLastTs = now;
      const expired = [];
      let stillActive = false;

      for (const t of activeToasts) {
        if (t.hovered) continue;
        stillActive = true;
        t.remMs -= dt / state.motion.slowScale;
        const frac = Math.max(0, t.remMs / t.totalMs);
        const bar = t.el.querySelector('.cd b');
        if (bar) bar.style.transform = `scaleX(${frac.toFixed(4)})`;
        if (t.remMs <= 0) expired.push(t.id);
      }

      for (const eid of expired) dismissToast(eid);

      if (stillActive && activeToasts.some(t => !t.hovered)) {
        toastRafId = requestAnimationFrame(tick);
      } else {
        toastRafId = null;
        idleMon.setActive('notify', null);
      }
    }
    toastRafId = requestAnimationFrame(tick);
  }

  /* ---------------------------------------------------------------- Mock Application Windows */
  const HELIX_FILES = [
    {
      name: 'quad.rs',
      status: 'rust · 15:9',
      lines: [
        '<span class="cm">//! sigv-render :: axis-aligned Quad pipeline.</span>',
        '<span class="cm">//! Zero border-radius. Zero idle GPU wakeups.</span>',
        '',
        '<span class="k">use</span> <span class="t">bytemuck</span>::{<span class="t">Pod</span>, <span class="t">Zeroable</span>};',
        '<span class="k">use</span> <span class="k">crate</span>::chroma::<span class="t">Palette</span>;',
        '',
        '<span class="p">#[repr(C)] #[derive(Clone, Copy, Pod, Zeroable)]</span>',
        '<span class="k">pub struct</span> <span class="t">Quad</span> {',
        '    <span class="k">pub</span> rect: [<span class="t">f32</span>; <span class="n">4</span>], <span class="cm">// physical px</span>',
        '    <span class="k">pub</span> fill: [<span class="t">f32</span>; <span class="n">4</span>], <span class="cm">// premultiplied linear RGBA</span>',
        '}',
        '',
        '<span class="k">impl</span> <span class="t">Quad</span> {',
        '    <span class="cm">/// 2px vertical signal blade — W4 / C2 / OSD.</span>',
        '<span class="hl">    <span class="k">pub fn</span> <span class="fn">blade</span>(x: <span class="t">f32</span>, y: <span class="t">f32</span>, h: <span class="t">f32</span>, p: &amp;<span class="t">Palette</span>) -&gt; <span class="t">Self</span> {</span>',
        '        <span class="t">Self</span> { rect: [x.round(), y.round(), <span class="n">2.0</span>, h], fill: p.vivid }',
        '    }',
        '',
        '    <span class="k">pub fn</span> <span class="fn">reg_mark</span>(x: <span class="t">f32</span>, y: <span class="t">f32</span>, p: &amp;<span class="t">Palette</span>) -&gt; <span class="t">Self</span> {',
        '        <span class="t">Self</span> { rect: [x, y, <span class="n">5.0</span>, <span class="n">5.0</span>], fill: p.vivid }',
        '    }',
        '}',
      ],
    },
    {
      name: 'bezier.rs',
      status: 'rust · 11:4',
      lines: [
        '<span class="cm">//! sigv-motion :: Win8-inspired non-linear velocity curves.</span>',
        '<span class="cm">//! Guaranteed zero overshoot: y1, y2 strictly clamped in [0, 1].</span>',
        '',
        '<span class="k">pub struct</span> <span class="t">CubicBezier</span> { <span class="k">pub</span> p: [<span class="t">f32</span>; <span class="n">4</span>] }',
        '',
        '<span class="k">pub const</span> <span class="t">SIGV_EXPO_ENTER</span>: <span class="t">CubicBezier</span> = <span class="t">CubicBezier</span> {',
        '    p: [<span class="n">0.08</span>, <span class="n">0.92</span>, <span class="n">0.18</span>, <span class="n">1.00</span>], <span class="cm">// caliper stop</span>',
        '};',
        '<span class="k">pub const</span> <span class="t">SIGV_EXPO_EXIT</span>: <span class="t">CubicBezier</span> = <span class="t">CubicBezier</span> {',
        '    p: [<span class="n">0.40</span>, <span class="n">0.00</span>, <span class="n">0.90</span>, <span class="n">0.20</span>], <span class="cm">// crisp shutter</span>',
        '};',
        '',
        '<span class="hl"><span class="k">pub fn</span> <span class="fn">sample_clamped</span>(c: &amp;<span class="t">CubicBezier</span>, t: <span class="t">f32</span>) -&gt; <span class="t">f32</span> {</span>',
        '    <span class="k">let</span> u = t.clamp(<span class="n">0.0</span>, <span class="n">1.0</span>);',
        '    solve_newton_raphson(c.p, u).clamp(<span class="n">0.0</span>, <span class="n">1.0</span>)',
        '}',
      ],
    },
    {
      name: 'oklch.rs',
      status: 'rust · 8:12',
      lines: [
        '<span class="cm">//! sigv-chroma :: perceptual OKLCH tone-locked solver.</span>',
        '<span class="cm">//! Warm-neutral de-mudding + worst-case backdrop contrast guard.</span>',
        '',
        '<span class="k">pub fn</span> <span class="fn">neutral_chroma</span>(base_c: <span class="t">f32</span>, hue_deg: <span class="t">f32</span>) -&gt; <span class="t">f32</span> {',
        '    <span class="k">if</span> (<span class="n">10.0</span>..=<span class="n">125.0</span>).contains(&amp;hue_deg) {',
        '        base_c * <span class="n">0.42</span> <span class="cm">// keep obsidian mineral, never muddy brown</span>',
        '    } <span class="k">else if</span> (<span class="n">125.0</span>..=<span class="n">165.0</span>).contains(&amp;hue_deg) {',
        '<span class="hl">        base_c * <span class="n">0.60</span></span>',
        '    } <span class="k">else</span> {',
        '        base_c',
        '    }',
        '}',
      ],
    },
  ];

  function buildTerminalInnerHtml() {
    const w = activeWall();
    const T = activeTokens();
    const sc = CL.getScheme(w, state.schemeIdx);
    const sRow = (name, anchor, mapped) =>
      ` ${name.padEnd(14)} ${anchor.padEnd(12)} <span class="${mapped ? 'g' : 'd'}">${mapped ? 'mapped' : 'idle'}</span>`;
    const gpuStr = lastIdleSnap.idle
      ? `<span class="g">0.0%</span>  wakeups <span class="g">0/s</span>`
      : `<span class="c">${lastIdleSnap.gpu.toFixed(1)}%</span>  wakeups <span class="c">${lastIdleSnap.wakeups}/s</span>`;

    return `<span class="b">~/dev/sigv</span> <span class="m">main</span> <span class="g">❯</span> <span class="w">sigv status --watch</span>
<span class="w">sigv</span> <span class="d">0.2.0-stage2 · niri 26.04 · edge=${state.edge}</span>

 <span class="d">surface        anchor       state</span>
${sRow('sigv-bar', state.edge, true)}
${sRow('sigv-control', state.edge === 'left' ? 'left-bot' : state.edge + '-right', state.openSurf === 'control')}
${sRow('sigv-inbox', state.edge === 'left' ? 'left-bot' : state.edge + '-right', state.openSurf === 'inbox')}
${sRow('sigv-media', state.edge === 'left' ? 'left-mid' : state.edge + '-mid', state.openSurf === 'media')}
${sRow('sigv-tray', state.edge === 'left' ? 'left-tray' : state.edge + '-tray', state.openSurf === 'tray')}
${sRow('sigv-launcher', 'center', state.openSurf === 'launcher')}
${sRow('sigv-osd', state.edge + '-mid', osdVisible)}
${sRow('sigv-notify', 'top-right', activeToasts.length > 0)}

 <span class="d">chroma</span>  ${w.id} ${w.label.toLowerCase()} · ${sc.key} · ${state.pol}
 <span class="d">energy</span>  gpu ${gpuStr}  tx <span class="c">${T.contrast.text}:1</span>
 <span class="d">motion</span>  ${state.motion.preset} · ${state.motion.enterMs}ms/${state.motion.exitMs}ms · ${(1 / state.motion.slowScale).toFixed(2).replace(/\.00$/, '.0')}×

<span class="d">${state.eventLog.join('\n')}</span>
<span class="b">~/dev/sigv</span> <span class="m">main</span> <span class="g">❯</span> <span class="cur"></span>`;
  }

  function updateTerminalContent() {
    const el = document.getElementById('termBody');
    if (el) el.innerHTML = buildTerminalInnerHtml();
  }

  function renderWindows() {
    const wg = state.windows.ghostty;
    const wh = state.windows.helix;
    const ws = state.windows.spec;
    const hf = HELIX_FILES[state.helixTab] || HELIX_FILES[0];

    elWinLayer.innerHTML = `
      <div class="win${wg.visible ? '' : ' hidden'}${state.focusedWin === 'ghostty' ? ' win-focused' : ''}" data-win="ghostty"
           style="left:${wg.x}px;top:${wg.y}px;width:${wg.w}px;height:${wg.h}px;z-index:${wg.z}">
        <div class="wh" data-drag-win="ghostty">
          <span class="tab on">ghostty</span><span>~/dev/sigv</span>
          <span class="w-acts"><span class="num">fish</span><button class="w-close" data-win-hide="ghostty" title="Hide Window">×</button></span>
        </div>
        <div class="term" id="termBody">${buildTerminalInnerHtml()}</div>
      </div>

      <div class="win${wh.visible ? '' : ' hidden'}${state.focusedWin === 'helix' ? ' win-focused' : ''}" data-win="helix"
           style="left:${wh.x}px;top:${wh.y}px;width:${wh.w}px;height:${wh.h}px;z-index:${wh.z}">
        <div class="wh" data-drag-win="helix">
          ${HELIX_FILES.map((f, i) => `<button class="tab${i === state.helixTab ? ' on' : ''}" data-hx-tab="${i}">${f.name}</button>`).join('')}
          <span class="w-acts"><span>helix</span><button class="w-close" data-win-hide="helix" title="Hide Window">×</button></span>
        </div>
        <div class="code">
          <div class="gut">${hf.lines.map((_, i) => i + 1).join('\n')}</div>
          <div class="src">${hf.lines.join('\n')}</div>
        </div>
        <div class="sb"><span>NOR</span><span>${hf.name}</span><span class="r num">${hf.status}</span></div>
      </div>

      <div class="win${ws.visible ? '' : ' hidden'}${state.focusedWin === 'spec' ? ' win-focused' : ''} ${state.specPaper ? 'force-paper' : 'force-ink'}" data-win="spec"
           style="left:${ws.x}px;top:${ws.y}px;width:${ws.w}px;height:${ws.h}px;z-index:${ws.z}">
        <div class="wh" data-drag-win="spec">
          <span class="tab on">SIGV Whitepaper</span><span>Backdrop &amp; 1px Outline Test</span>
          <span class="w-acts">
            <button class="w-pill" data-spec-toggle="1">${state.specPaper ? 'White Paper' : 'Dark Ink'}</button>
            <button class="w-close" data-win-hide="spec" title="Hide Window">×</button>
          </span>
        </div>
        <div class="doc-body">
          <span class="dk">SIGNAL · VECTOR · VELOCITY</span>
          <h2>High-Contrast Edge &amp; Blur Verification Sheet</h2>
          <p>Drag this high-luminance document window directly behind <b>sigv-control</b>, <b>sigv-inbox</b>, <b>sigv-media</b>, or <b>sigv-launcher</b> to verify compositor backdrop-blur diffusion and 1px polarity-matched <code>--outline</code> crispness across bright/dark boundaries.</p>
          <div class="doc-grid">
            <div class="doc-card"><em>Geometry</em><b class="num">0px</b></div>
            <div class="doc-card"><em>Overshoot</em><b class="num">0.0%</b></div>
            <div class="doc-card"><em>Idle GPU</em><b class="num">0.0%</b></div>
          </div>
          <p style="font-family:var(--f-mono);font-size:11px">SURFACE CONTRACT: wlr-layer-shell · 90° clip-path curtain · tabular-nums · OKLCH worst-case blur WCAG AAA.</p>
        </div>
        <div class="sb"><span>ZEN READER</span><span>${state.specPaper ? 'LUM 0.96' : 'LUM 0.02'}</span><span class="r">100%</span></div>
      </div>
    `;
  }

  function focusWindow(id, forceShow) {
    const w = state.windows[id];
    if (!w) return;
    if (forceShow) w.visible = true;
    state.winZ += 1;
    w.z = state.winZ;
    state.focusedWin = id;
    renderWindows();
    renderBar();
    syncSandboxWinButtons();
  }

  /* ---------------------------------------------------------------- Motion & Sandbox Lab Rendering */
  function toggleLab(force) {
    state.labOpen = force != null ? !!force : !state.labOpen;
    elLabDrawer.classList.toggle('open', state.labOpen);
    elLabPill.classList.toggle('active', state.labOpen);
    elLabPill.classList.toggle('hidden-zen', state.zenPill && !state.labOpen);
    if (state.labOpen) {
      syncLabMotionControls();
      renderLabChromaSection();
      updateExportPreview();
    }
  }

  function renderPresetCards() {
    const grid = document.getElementById('presetGrid');
    grid.innerHTML = Object.values(ME.PRESETS).map(p => `
      <button class="preset-card${state.motion.preset === p.id ? ' on' : ''}" data-preset="${p.id}">
        <span class="pn">${p.name}</span>
        <span class="pd">${p.sub}</span>
      </button>
    `).join('');
  }

  function syncLabMotionControls() {
    const m = state.motion;
    renderPresetCards();
    const curve = state.editCurve === 'exit' ? m.exitBezier : m.enterBezier;

    document.getElementById('slowLabel').textContent = m.slowScale === 1 ? '1.0× REALTIME' : (m.slowScale === 2 ? '0.5× HALF-SPEED' : '0.25× FRAME INSPECT');
    document.querySelectorAll('#slowSeg button').forEach(b => b.classList.toggle('on', +b.dataset.slow === m.slowScale));
    document.querySelectorAll('#curveEditSeg button').forEach(b => b.classList.toggle('on', b.dataset.curve === state.editCurve));
    document.querySelectorAll('#revealSeg button').forEach(b => b.classList.toggle('on', b.dataset.reveal === m.reveal));

    document.getElementById('curveLockTag').textContent = `${state.editCurve.toUpperCase()} · NO OVERSHOOT`;
    document.getElementById('bezEnterOut').innerHTML = `<em>Enter Curve</em>${m.enterBezier.map(v => v.toFixed(2)).join(', ')}`;
    document.getElementById('bezExitOut').innerHTML = `<em>Exit Curve</em>${m.exitBezier.map(v => v.toFixed(2)).join(', ')}`;

    document.getElementById('slX1').value = curve[0];
    document.getElementById('slY1').value = curve[1];
    document.getElementById('slX2').value = curve[2];
    document.getElementById('slY2').value = curve[3];
    document.getElementById('valX1').textContent = curve[0].toFixed(2);
    document.getElementById('valY1').textContent = curve[1].toFixed(2);
    document.getElementById('valX2').textContent = curve[2].toFixed(2);
    document.getElementById('valY2').textContent = curve[3].toFixed(2);

    document.getElementById('slEnterMs').value = m.enterMs;
    document.getElementById('slExitMs').value = m.exitMs;
    document.getElementById('slShiftPx').value = m.shiftPx;
    document.getElementById('slStaggerMs').value = m.staggerMs;
    document.getElementById('valEnterMs').textContent = `${m.enterMs}ms`;
    document.getElementById('valExitMs').textContent = `${m.exitMs}ms`;
    document.getElementById('valShiftPx').textContent = `${m.shiftPx}px`;
    document.getElementById('valStaggerMs').textContent = `${m.staggerMs}ms`;

    ME.renderBezierSvg(document.getElementById('bezSvg'), m.enterBezier, m.exitBezier, state.editCurve);
  }

  function renderLabChromaSection() {
    const w = activeWall();
    const T = activeTokens();
    const sc = CL.getScheme(w, state.schemeIdx);

    document.getElementById('wallCountBadge').textContent = `${CL.WALLS.length} WALLS`;
    document.getElementById('schemeNameBadge').textContent = sc.name;
    const alpha = state.mat === 'blur' ? T['alpha-blur'] : T['alpha-matte'];
    document.getElementById('alphaBadge').textContent = `α${alpha.toFixed(2)}`;

    // 6 Baseline thumbnails (plus custom latest if present)
    const base6 = CL.WALLS.filter(x => x.baseline);
    document.getElementById('baselineGrid').innerHTML = base6.map(bw => {
      const idx = CL.WALLS.indexOf(bw);
      return `<button class="wall-th${idx === state.wallIdx ? ' on' : ''}" data-pick-wall="${idx}" style="background-image:url('${bw.thumb}')" title="${bw.id} ${bw.label}"><span>${bw.id}</span></button>`;
    }).join('');

    // Full 29+ wallpaper dropdown
    const sel = document.getElementById('wallSelect');
    sel.innerHTML = CL.WALLS.map((item, idx) =>
      `<option value="${idx}" ${idx === state.wallIdx ? 'selected' : ''}>${item.id} ${item.custom ? '◆ LIVE ' : (item.baseline ? '★ ' : '· ')}${item.label} (${item.mood})</option>`
    ).join('');

    // 5-Scheme One UI cards
    document.getElementById('palGrid').innerHTML = CL.SCHEME_NAMES.map((nm, i) => {
      const tk = CL.getTokens(w, i, state.pol);
      return `<button class="pal-btn${i === state.schemeIdx ? ' on' : ''}" data-pick-scheme="${i}">
        <span>${nm.slice(0, 3)}</span>
        <span class="sw">${['sig-vivid', 'sig-soft', 'sig-secondary', 'sig-tertiary'].map(k => `<i style="background:${tk[k]}"></i>`).join('')}</span>
      </button>`;
    }).join('');

    document.querySelectorAll('#polSeg button').forEach(b => b.classList.toggle('on', b.dataset.pol === state.pol));
    document.querySelectorAll('#matSeg button').forEach(b => b.classList.toggle('on', b.dataset.mat === state.mat));
    document.querySelectorAll('#strokeSeg button').forEach(b => b.classList.toggle('on', b.dataset.stroke === state.stroke));

    // Active 6-color swatches + WCAG audit
    const tokKeys = [['VIV', 'sig-vivid'], ['SFT', 'sig-soft'], ['SEC', 'sig-secondary'], ['TER', 'sig-tertiary'], ['BAS', 'surface-base'], ['ELV', 'surface-elevated']];
    document.getElementById('tok6Grid').innerHTML = tokKeys.map(([lb, k]) =>
      `<div class="tc"><i style="background:${T[k]}"></i><span>${lb}</span><b class="num">${T[k].slice(1)}</b></div>`
    ).join('');

    document.getElementById('wcagBar').innerHTML = `
      <div class="wcag-cell"><em>TEXT</em><b class="num">${T.contrast.text}:1</b></div>
      <div class="wcag-cell"><em>VIVID</em><b class="num">${T.contrast.vivid}:1</b></div>
      <div class="wcag-cell"><em>MUTED</em><b class="num">${T.contrast.muted}:1</b></div>
      <div class="wcag-cell"><em>ON-VIV</em><b class="num">${T.contrast.onVivid}:1</b></div>
    `;
  }

  function syncSandboxControls() {
    document.getElementById('edgeBadge').textContent = state.edge === 'left' ? 'LEFT 48PX' : `${state.edge.toUpperCase()} 38PX`;
    document.querySelectorAll('#edgeSeg button').forEach(b => b.classList.toggle('on', b.dataset.edge === state.edge));
    const wsBadge = document.getElementById('wsCountBadge');
    if (wsBadge) wsBadge.textContent = state.wsCount > VISIBLE_WS_SLOTS ? `${state.wsCount} WS · SCROLL APERTURE` : `${state.wsCount} WS · FIT`;
    document.querySelectorAll('#wsCountSeg button').forEach(b => b.classList.toggle('on', +b.dataset.wsCount === state.wsCount));
    document.querySelectorAll('#distroSeg button').forEach(b => b.classList.toggle('on', b.dataset.distro === state.distro));
    document.querySelectorAll('#startStyleSeg button').forEach(b => b.classList.toggle('on', b.dataset.startStyle === state.startStyle));

    const mins = getEffectiveMinutes();
    document.getElementById('clockModeBadge').textContent = state.liveClock ? 'LIVE SYNC' : `MANUAL · ${formatClock(mins)}`;
    document.getElementById('btnLiveClock').classList.toggle('on', state.liveClock);
    document.getElementById('slClock').value = String(mins);
    document.getElementById('valClockScrub').textContent = formatClock(mins);
    syncSandboxWinButtons();
  }

  function syncSandboxWinButtons() {
    document.getElementById('btnWinGhostty').classList.toggle('on', state.windows.ghostty.visible);
    document.getElementById('btnWinHelix').classList.toggle('on', state.windows.helix.visible);
    document.getElementById('btnWinSpec').classList.toggle('on', state.windows.spec.visible);
    document.getElementById('btnViewportMode').textContent = state.viewport16x9 ? 'Stage: 16:9 Fit' : 'Stage: Full Viewport';
    document.getElementById('btnGridOverlay').textContent = `4px Pixel Grid: ${state.grid ? 'On' : 'Off'}`;
    document.getElementById('btnGridOverlay').classList.toggle('on', state.grid);
  }

  function getActiveExportJson() {
    const obj = state.exportKind === 'chroma'
      ? CL.buildChromaTokensExport(activeWall(), state.schemeIdx, state.pol, state.mat)
      : ME.buildMotionTokensExport(state.motion, state.edge);
    return JSON.stringify(obj, null, 2);
  }

  function updateExportPreview() {
    const pre = document.getElementById('jsonPreview');
    if (pre) pre.textContent = getActiveExportJson();
    document.querySelectorAll('#exportKindSeg button').forEach(b => b.classList.toggle('on', b.dataset.exp === state.exportKind));
  }

  function cycleBarEdge(target) {
    const order = ['bottom', 'top', 'left'];
    state.edge = target || order[(order.indexOf(state.edge) + 1) % order.length];
    applyGlobalTheme();
    syncSandboxControls();
    if (state.openSurf === 'tray') positionTrayPopover();
    logEvent(`bar-edge -> ${state.edge}`);
  }

  /* ---------------------------------------------------------------- Wallpaper Drag & Drop / Upload */
  async function handleWallpaperFile(file) {
    try {
      const entry = await CL.extractFromFile(file);
      CL.WALLS.unshift(entry);
      state.wallIdx = 0;
      if (state.schemeIdx > 2) state.schemeIdx = 0;
      applyGlobalTheme();
      fireNotification('sys', {
        force: true,
        src: 'Live OKLCH Engine',
        title: `${entry.id} · ${entry.label}`,
        body: `Extracted 6-color OKLCH in ${entry.extractMs}ms · Text ${activeTokens().contrast.text}:1 WCAG AAA.`,
      });
      logEvent(`live-chroma ${entry.label} (${entry.extractMs}ms)`);
    } catch (err) {
      fireNotification('alert', {
        force: true,
        src: 'Chroma Engine',
        title: 'Image extraction failed',
        body: err.message || 'Unsupported image format.',
        action: null,
      });
    }
  }

  /* ---------------------------------------------------------------- Event Wiring */
  function bindEvents() {
    // 0) Global tactile button press impulse (guarantees crisp detent even on fast taps; 0ms idle cost)
    const PRESS_SEL = [
      '.b-start', '.b-ctrl', '.b-clk', '.b-media', '.tray', '.bar .tray .ime', '.ws-ov.active',
      '.bento-hero', '.bento-sec', '.bento-sq', '.cp-pw button', '.ic-btn', '.txt-sw button',
      '.mp-trans button', '.mp-vol-mini button', '.mp-qrow', '.ts-btn',
      '.cal-d', '.wd', '.cal-tog', '.cal-nav', '.cal-add', '.in-nh .clr', '.in-item .ih .ix',
      '.lc-pin', '.lr', '.ntf .nh .x', '.ntf .inline-act',
      '.win .wh .w-pill', '.win .wh .w-close',
      '.lbtn', '.lseg button', '.preset-card', '.pal-btn', '.wall-th', '.drop-box', '.lab-close', '.lab-pill',
    ].join(',');
    document.addEventListener('pointerdown', e => {
      if (state.motion.bladeMs === 0) return;
      const btn = e.target.closest(PRESS_SEL);
      if (!btn || btn.disabled) return;
      btn.classList.add('sigv-press');
      const holdMs = Math.max(70, Math.round(75 * state.motion.slowScale));
      const release = () => {
        setTimeout(() => { btn.classList.remove('sigv-press'); }, holdMs);
      };
      window.addEventListener('pointerup', release, { once: true });
      window.addEventListener('pointercancel', release, { once: true });
      idleMon.pulse('btn-press', scaledMs(state.motion.bladeMs), 'CLICK');
    });

    // 1) sigv-bar clicks & smooth workspace wheel scroll
    elBar.addEventListener('click', e => {
      const imeBtn = e.target.closest('#barImeBtn');
      if (imeBtn) {
        e.stopPropagation();
        state.ime = state.ime === '拼' ? 'EN' : '拼';
        imeBtn.textContent = state.ime;
        return;
      }
      const stepBtn = e.target.closest('[data-ws-step]');
      if (stepBtn) { stepWorkspace(+stepBtn.dataset.wsStep); return; }
      const wsItem = e.target.closest('[data-ws-num]');
      if (wsItem) { switchWorkspace(+wsItem.dataset.wsNum); return; }
      if (e.target.closest('#barStartBtn')) { openSurface('launcher'); return; }
      if (e.target.closest('#barMediaBtn')) { openSurface('media'); return; }
      if (e.target.closest('#barTrayBtn'))  { openSurface('tray'); return; }
      if (e.target.closest('#barCtrlBtn'))  { openSurface('control'); return; }
      if (e.target.closest('#barClkBtn'))   { openSurface('inbox'); return; }
    });

    // Dual-input mouse wheel & precision touchpad workspace switcher on bar workspace aperture
    let wsWheelAcc = 0;
    let wsWheelResetTid = null;
    let wsWheelLastStepTs = 0;
    elBar.addEventListener('wheel', e => {
      if (!e.target.closest('#barWsWrap')) return;
      e.preventDefault();
      const raw = Math.abs(e.deltaY) >= Math.abs(e.deltaX) ? e.deltaY : e.deltaX;
      if (raw === 0) return;
      const unit = e.deltaMode === 1 ? 32 : (e.deltaMode === 2 ? 120 : 1);
      const delta = raw * unit;

      if ((wsWheelAcc > 0 && delta < 0) || (wsWheelAcc < 0 && delta > 0)) wsWheelAcc = 0;
      wsWheelAcc += delta;
      if (wsWheelResetTid) clearTimeout(wsWheelResetTid);
      wsWheelResetTid = setTimeout(() => { wsWheelAcc = 0; }, 160);

      const threshold = 42;
      const now = performance.now();
      const minInterval = Math.max(48, Math.min(140, 55 * state.motion.slowScale));
      if (Math.abs(wsWheelAcc) >= threshold && (now - wsWheelLastStepTs) >= minInterval) {
        const dir = wsWheelAcc > 0 ? 1 : -1;
        wsWheelAcc = 0;
        wsWheelLastStepTs = now;
        stepWorkspace(dir);
      }
    }, { passive: false });

    // Click empty wallpaper dismisses open anchored surfaces
    elWallImg.addEventListener('pointerdown', () => {
      if (state.openSurf) closeAllSurfaces();
    });

    // 2) sigv-control interactions (In-place Bento toggles + Draggable/Wheel 42px Meter Faders + Footer)
    elControl.addEventListener('click', e => {
      const pw = e.target.closest('[data-pw]');
      if (pw) {
        fireNotification('sys', { force: true, src: 'Session', title: `${pw.dataset.pw} requested`, body: 'Simulated Wayland logind power action.' });
        return;
      }
      if (e.target.closest('[data-mute-toggle]')) {
        e.stopPropagation();
        state.muted = !state.muted;
        updateControlTogglesInPlace();
        syncBarStatusBitsInPlace();
        idleMon.pulse('ctrl-mute', scaledMs(state.motion.bladeMs), 'TOGGLE');
        return;
      }
      const ct = e.target.closest('[data-ctog]');
      if (ct) {
        const k = ct.dataset.ctog;
        if (k === 'wifi') state.wifi = !state.wifi;
        else if (k === 'bt') state.bt = !state.bt;
        else if (k === 'profile') state.profileIdx = (state.profileIdx + 1) % PROFILES.length;
        else if (k === 'night') {
          state.nightLight = !state.nightLight;
          elNightMask.classList.toggle('on', state.nightLight);
        } else if (k === 'quiet') state.quiet = !state.quiet;
        else if (k === 'mic') state.micMuted = !state.micMuted;
        updateControlTogglesInPlace();
        syncBarStatusBitsInPlace();
        idleMon.pulse('ctrl-tog', scaledMs(state.motion.bladeMs), 'TOGGLE');
        if (state.openSurf === 'inbox') renderInboxContent();
        return;
      }
      const cf = e.target.closest('[data-cfoot]');
      if (cf) {
        if (cf.dataset.cfoot === 'pol') state.pol = state.pol === 'dark' ? 'light' : 'dark';
        else state.mat = state.mat === 'blur' ? 'matte' : 'blur';
        applyGlobalTheme();
      }
    });

    // Fader pointer drag (0ms instant during drag; smooth glide on wheel/mute)
    let dragFader = null;
    elControl.addEventListener('pointerdown', e => {
      if (e.target.closest('[data-mute-toggle]')) return;
      const mf = e.target.closest('[data-fader]');
      if (!mf) return;
      dragFader = { el: mf, kind: mf.dataset.fader };
      mf.classList.add('dragging');
      mf.setPointerCapture(e.pointerId);
      const r = mf.getBoundingClientRect();
      updateFaderLive(dragFader.kind, ((e.clientX - r.left) / r.width) * 100);
    });
    elControl.addEventListener('pointermove', e => {
      if (!dragFader) return;
      const r = dragFader.el.getBoundingClientRect();
      updateFaderLive(dragFader.kind, ((e.clientX - r.left) / r.width) * 100);
    });
    elControl.addEventListener('pointerup', e => {
      if (!dragFader) return;
      dragFader.el.classList.remove('dragging');
      try { dragFader.el.releasePointerCapture(e.pointerId); } catch (_) {}
      dragFader = null;
    });
    elControl.addEventListener('wheel', e => {
      const mf = e.target.closest('[data-fader]');
      if (!mf) return;
      e.preventDefault();
      const step = e.deltaY < 0 ? 4 : -4;
      const kind = mf.dataset.fader;
      updateFaderLive(kind, (kind === 'vol' ? state.vol : state.bri) + step);
    }, { passive: false });

    // 3) sigv-inbox interactions (Expandable Calendar + Date Selection + Notification Dismiss)
    elInbox.addEventListener('click', e => {
      if (e.target.closest('[data-cal-toggle]')) {
        toggleCalendarWithMotion();
        return;
      }
      const nav = e.target.closest('[data-cal-nav]');
      if (nav) {
        const d = +nav.dataset.calNav;
        if (d === 0) {
          const td = new Date();
          state.calYear = td.getFullYear();
          state.calMonth = td.getMonth();
          state.calSelectedDay = td.getDate();
        } else {
          state.calMonth += d;
          if (state.calMonth < 0) { state.calMonth = 11; state.calYear -= 1; }
          if (state.calMonth > 11) { state.calMonth = 0; state.calYear += 1; }
          state.calSelectedDay = 1;
        }
        renderInboxContent();
        return;
      }
      const dayBtn = e.target.closest('[data-cal-day]');
      if (dayBtn) {
        state.calSelectedDay = +dayBtn.dataset.calDay;
        elInbox.querySelectorAll('[data-cal-day]').forEach(el => {
          el.classList.toggle('sel', +el.dataset.calDay === state.calSelectedDay);
        });
        const slot = document.getElementById('calSlot');
        if (slot) slot.innerHTML = buildCalAgendaSlotHtml();
        return;
      }
      if (e.target.closest('[data-cal-add]')) {
        fireNotification('sys', { force: true, src: 'Calendar Slot', title: `${MONTH_NAMES[state.calMonth].slice(0, 3)} ${state.calSelectedDay} Reminder`, body: 'Extensible CalDAV / Pomodoro slot ready (SURFACES.md §3).' });
        return;
      }
      const dis = e.target.closest('[data-in-dismiss]');
      if (dis) {
        const id = +dis.dataset.inDismiss;
        const row = elInbox.querySelector(`.in-item[data-in-id="${id}"]`);
        if (row) row.classList.add('removing');
        const dur = scaledMs(state.motion.exitMs);
        idleMon.pulse('in-dismiss', dur, 'INBOX-ITEM');
        setTimeout(() => {
          state.inboxNotifs = state.inboxNotifs.filter(x => x.id !== id);
          renderInboxContent();
          syncBarStatusBitsInPlace();
        }, dur);
        return;
      }
      if (e.target.closest('[data-in-clear]')) {
        state.inboxNotifs = [];
        renderInboxContent();
        syncBarStatusBitsInPlace();
      }
    });

    // 4) sigv-media interactions (Transport + Seekbar Drag + Queue)
    elMedia.addEventListener('click', e => {
      const act = e.target.closest('[data-media-act]');
      if (act) {
        const k = act.dataset.mediaAct;
        if (k === 'prev') switchTrack(-1, false);
        else if (k === 'next') switchTrack(1, false);
        else if (k === 'play') togglePlay();
        else if (k === 'shuffle') {
          state.shuffle = !state.shuffle;
          act.classList.toggle('on', state.shuffle);
        }
        else if (k === 'queue') { state.showQueue = !state.showQueue; renderMediaContent(); if (state.playing) startMediaFft(); }
        return;
      }
      const pick = e.target.closest('[data-media-pick]');
      if (pick) switchTrack(+pick.dataset.mediaPick, true);
    });

    let seeking = false;
    function seekAtClientX(clientX) {
      const hit = document.getElementById('mediaSeekHit');
      if (!hit) return;
      const r = hit.getBoundingClientRect();
      const frac = Math.max(0, Math.min(1, (clientX - r.left) / r.width));
      const trk = TRACKS[state.trackIdx];
      trk.posSec = frac * trk.durSec;
      syncSeekDom();
    }
    elMedia.addEventListener('pointerdown', e => {
      const hit = e.target.closest('#mediaSeekHit');
      if (!hit) return;
      seeking = true;
      hit.setPointerCapture(e.pointerId);
      seekAtClientX(e.clientX);
    });
    elMedia.addEventListener('pointermove', e => {
      if (seeking) seekAtClientX(e.clientX);
    });
    elMedia.addEventListener('pointerup', e => {
      if (!seeking) return;
      seeking = false;
      const hit = document.getElementById('mediaSeekHit');
      if (hit) try { hit.releasePointerCapture(e.pointerId); } catch (_) {}
    });

    // 5) sigv-tray interactions (in-place .active toggle so 4x2px signal bar animates cleanly)
    elTray.addEventListener('click', e => {
      const btn = e.target.closest('[data-tray-id]');
      if (!btn) return;
      const app = TRAY_APPS.find(x => x.id === btn.dataset.trayId);
      if (!app) return;
      if (app.id === 'fcitx') {
        state.ime = state.ime === '拼' ? 'EN' : '拼';
        const imeEl = document.getElementById('barImeBtn');
        if (imeEl) imeEl.textContent = state.ime;
      } else {
        app.active = !app.active;
        btn.classList.toggle('active', app.active);
      }
      fireNotification('sys', { force: true, src: 'SNI Tray', title: app.name, body: app.active ? 'Service active in background.' : 'Service toggled quiet.' });
    });

    // 6) sigv-launcher interactions (Typing, Tab pivot glide, Up/Down, Enter)
    elLauncher.addEventListener('click', e => {
      const mb = e.target.closest('[data-lc-mode]');
      if (mb) {
        state.lcMode = mb.dataset.lcMode;
        if (state.lcQuery.startsWith('>') || state.lcQuery.startsWith('=')) state.lcQuery = state.lcQuery.slice(1).trim();
        state.lcSel = 0;
        elLauncher.classList.add('no-stagger');
        renderLauncherContent(false);
        const inp = document.getElementById('lcInput');
        if (inp) { inp.value = state.lcQuery; inp.focus(); }
        syncLauncherPivotBlade(true);
        return;
      }
      const row = e.target.closest('[data-lc-idx]');
      if (row) executeLauncherItem(+row.dataset.lcIdx);
    });

    elLauncher.addEventListener('input', e => {
      if (e.target.id !== 'lcInput') return;
      state.lcQuery = e.target.value;
      state.lcSel = 0;
      elLauncher.classList.add('no-stagger');
      const prevMode = state.lcMode;
      if (state.lcQuery.startsWith('>')) state.lcMode = 'cmd';
      else if (state.lcQuery.startsWith('=')) state.lcMode = 'calc';
      renderLauncherContent(false);
      if (state.lcMode !== prevMode) syncLauncherPivotBlade(true);
    });

    elLauncher.addEventListener('keydown', e => {
      if (e.key === 'Tab') {
        e.preventDefault();
        const order = ['apps', 'cmd', 'calc', 'files'];
        state.lcMode = order[(order.indexOf(state.lcMode) + (e.shiftKey ? 3 : 1)) % 4];
        if (state.lcQuery.startsWith('>') || state.lcQuery.startsWith('=')) state.lcQuery = state.lcQuery.slice(1).trim();
        state.lcSel = 0;
        elLauncher.classList.add('no-stagger');
        renderLauncherContent(false);
        const inp = document.getElementById('lcInput');
        if (inp) { inp.value = state.lcQuery; inp.focus(); }
        syncLauncherPivotBlade(true);
      } else if (e.key === 'ArrowDown') {
        e.preventDefault();
        if (currentLauncherItems.length) {
          state.lcSel = (state.lcSel + 1) % currentLauncherItems.length;
          renderLauncherBody(computeLauncherResults());
        }
      } else if (e.key === 'ArrowUp') {
        e.preventDefault();
        if (currentLauncherItems.length) {
          state.lcSel = (state.lcSel - 1 + currentLauncherItems.length) % currentLauncherItems.length;
          renderLauncherBody(computeLauncherResults());
        }
      } else if (e.key === 'Enter') {
        e.preventDefault();
        executeLauncherItem(state.lcSel);
      } else if (e.key === 'Escape') {
        e.preventDefault();
        closeSurface('launcher', false);
      }
    });

    // 7) sigv-notify dismiss & inline actions
    elNotify.addEventListener('click', e => {
      const x = e.target.closest('[data-toast-x]');
      if (x) { dismissToast(+x.dataset.toastX); return; }
      const act = e.target.closest('[data-toast-act]');
      if (act) {
        dismissToast(+act.dataset.toastAct);
        state.profileIdx = 2; // PowerSave
        showOsd('prof', 0, 'POWER SAVE');
        renderControlContent();
      }
    });

    // 8) Mock Windows Dragging, Focusing, Tab switching & Paper/Ink toggle
    let dragWin = null;
    elWinLayer.addEventListener('pointerdown', e => {
      const winEl = e.target.closest('[data-win]');
      if (!winEl) return;
      const id = winEl.dataset.win;

      if (e.target.closest('[data-win-hide]')) {
        state.windows[id].visible = false;
        renderWindows();
        renderBar();
        syncSandboxWinButtons();
        return;
      }
      if (e.target.closest('[data-spec-toggle]')) {
        state.specPaper = !state.specPaper;
        renderWindows();
        return;
      }
      const hxTab = e.target.closest('[data-hx-tab]');
      if (hxTab) {
        state.helixTab = +hxTab.dataset.hxTab;
        state.windows.helix.title = HELIX_FILES[state.helixTab].name;
        focusWindow('helix', false);
        return;
      }

      // Close open shell popups when focusing an application window
      if (state.openSurf) closeAllSurfaces();
      focusWindow(id, false);

      const handle = e.target.closest('[data-drag-win]');
      if (handle) {
        const wObj = state.windows[id];
        const deskR = elDesk.getBoundingClientRect();
        const scale = deskR.width / elDesk.offsetWidth || 1;
        dragWin = { id, startX: e.clientX, startY: e.clientY, origX: wObj.x, origY: wObj.y, scale };
        handle.setPointerCapture(e.pointerId);
      }
    });
    elWinLayer.addEventListener('pointermove', e => {
      if (!dragWin) return;
      const wObj = state.windows[dragWin.id];
      wObj.x = Math.round(dragWin.origX + (e.clientX - dragWin.startX) / dragWin.scale);
      wObj.y = Math.round(dragWin.origY + (e.clientY - dragWin.startY) / dragWin.scale);
      const el = elWinLayer.querySelector(`[data-win="${dragWin.id}"]`);
      if (el) {
        el.style.left = `${wObj.x}px`;
        el.style.top = `${wObj.y}px`;
      }
    });
    elWinLayer.addEventListener('pointerup', () => { dragWin = null; });

    // 9) Motion & Sandbox Lab Controls
    elLabPill.addEventListener('click', () => toggleLab());
    document.getElementById('labClose').addEventListener('click', () => toggleLab(false));

    document.getElementById('labTabs').addEventListener('click', e => {
      const b = e.target.closest('[data-tab]');
      if (!b) return;
      state.labTab = b.dataset.tab;
      document.querySelectorAll('#labTabs button').forEach(x => x.classList.toggle('on', x.dataset.tab === state.labTab));
      document.querySelectorAll('.lab-pane').forEach(p => p.classList.toggle('on', p.dataset.pane === state.labTab));
      if (state.labTab === 'export') updateExportPreview();
    });

    // Motion tab controls
    document.getElementById('slowSeg').addEventListener('click', e => {
      const b = e.target.closest('[data-slow]');
      if (!b) return;
      state.motion.slowScale = +b.dataset.slow;
      ME.applyMotionVars(elDesk, state.motion);
      syncLabMotionControls();
      updateTerminalContent();
    });

    document.getElementById('presetGrid').addEventListener('click', e => {
      const b = e.target.closest('[data-preset]');
      if (!b) return;
      const p = ME.PRESETS[b.dataset.preset];
      if (!p) return;
      Object.assign(state.motion, {
        preset: p.id,
        enterBezier: p.enterBezier.slice(),
        exitBezier: p.exitBezier.slice(),
        enterMs: p.enterMs,
        exitMs: p.exitMs,
        shiftPx: p.shiftPx,
        staggerMs: p.staggerMs,
        reveal: p.reveal,
        bladeMs: p.bladeMs,
        osdInMs: p.osdInMs,
        osdOutMs: p.osdOutMs,
        osdTrackMs: p.osdTrackMs,
      });
      ME.applyMotionVars(elDesk, state.motion);
      syncLabMotionControls();
      updateExportPreview();
      updateTerminalContent();
    });

    document.getElementById('curveEditSeg').addEventListener('click', e => {
      const b = e.target.closest('[data-curve]');
      if (!b) return;
      state.editCurve = b.dataset.curve;
      syncLabMotionControls();
    });

    ME.bindBezierSvgDrag(
      document.getElementById('bezSvg'),
      () => (state.editCurve === 'exit' ? state.motion.exitBezier : state.motion.enterBezier),
      () => {
        state.motion.preset = 'custom';
        ME.applyMotionVars(elDesk, state.motion);
        syncLabMotionControls();
        updateExportPreview();
      }
    );

    ['slX1', 'slY1', 'slX2', 'slY2'].forEach((id, idx) => {
      document.getElementById(id).addEventListener('input', e => {
        const b = state.editCurve === 'exit' ? state.motion.exitBezier : state.motion.enterBezier;
        b[idx] = +e.target.value;
        state.motion.preset = 'custom';
        ME.applyMotionVars(elDesk, state.motion);
        syncLabMotionControls();
        updateExportPreview();
      });
    });

    document.getElementById('slEnterMs').addEventListener('input', e => {
      state.motion.enterMs = +e.target.value;
      state.motion.preset = 'custom';
      ME.applyMotionVars(elDesk, state.motion);
      syncLabMotionControls();
      updateExportPreview();
    });
    document.getElementById('slExitMs').addEventListener('input', e => {
      state.motion.exitMs = +e.target.value;
      state.motion.preset = 'custom';
      ME.applyMotionVars(elDesk, state.motion);
      syncLabMotionControls();
      updateExportPreview();
    });
    document.getElementById('slShiftPx').addEventListener('input', e => {
      state.motion.shiftPx = +e.target.value;
      state.motion.preset = 'custom';
      ME.applyMotionVars(elDesk, state.motion);
      syncLabMotionControls();
      updateExportPreview();
    });
    document.getElementById('slStaggerMs').addEventListener('input', e => {
      state.motion.staggerMs = +e.target.value;
      state.motion.preset = 'custom';
      ME.applyMotionVars(elDesk, state.motion);
      syncLabMotionControls();
      updateExportPreview();
    });

    document.getElementById('revealSeg').addEventListener('click', e => {
      const b = e.target.closest('[data-reveal]');
      if (!b) return;
      state.motion.reveal = b.dataset.reveal;
      ME.applyMotionVars(elDesk, state.motion);
      syncLabMotionControls();
      updateExportPreview();
    });

    document.getElementById('triggerGrid').addEventListener('click', e => {
      const b = e.target.closest('[data-trig]');
      if (!b) return;
      const t = b.dataset.trig;
      if (t === 'closeAll') closeAllSurfaces();
      else if (t === 'osdVol') showOsd('vol', state.vol);
      else if (t === 'osdBri') showOsd('bri', state.bri);
      else if (t === 'osdPeak') { state.vol = 96; state.muted = false; renderBar(); showOsd('vol', 96); }
      else openSurface(t);
    });

    // Chroma tab controls
    const fileInput = document.getElementById('wallFileInput');
    document.getElementById('uploadWallBtn').addEventListener('click', () => fileInput.click());
    fileInput.addEventListener('change', e => {
      if (e.target.files && e.target.files[0]) handleWallpaperFile(e.target.files[0]);
      fileInput.value = '';
    });

    document.getElementById('baselineGrid').addEventListener('click', e => {
      const b = e.target.closest('[data-pick-wall]');
      if (!b) return;
      state.wallIdx = +b.dataset.pickWall;
      applyGlobalTheme();
    });
    document.getElementById('wallSelect').addEventListener('change', e => {
      state.wallIdx = +e.target.value;
      applyGlobalTheme();
    });
    document.getElementById('palGrid').addEventListener('click', e => {
      const b = e.target.closest('[data-pick-scheme]');
      if (!b) return;
      state.schemeIdx = +b.dataset.pickScheme;
      applyGlobalTheme();
    });
    document.getElementById('polSeg').addEventListener('click', e => {
      const b = e.target.closest('[data-pol]');
      if (!b) return;
      state.pol = b.dataset.pol;
      applyGlobalTheme();
    });
    document.getElementById('matSeg').addEventListener('click', e => {
      const b = e.target.closest('[data-mat]');
      if (!b) return;
      state.mat = b.dataset.mat;
      applyGlobalTheme();
    });
    document.getElementById('strokeSeg').addEventListener('click', e => {
      const b = e.target.closest('[data-stroke]');
      if (!b) return;
      state.stroke = b.dataset.stroke;
      applyGlobalTheme();
    });

    // Sandbox tab controls
    document.getElementById('edgeSeg').addEventListener('click', e => {
      const b = e.target.closest('[data-edge]');
      if (b) cycleBarEdge(b.dataset.edge);
    });
    document.getElementById('wsCountSeg').addEventListener('click', e => {
      const b = e.target.closest('[data-ws-count]');
      if (b) setWorkspaceCount(+b.dataset.wsCount);
    });
    document.getElementById('distroSeg').addEventListener('click', e => {
      const b = e.target.closest('[data-distro]');
      if (!b) return;
      state.distro = b.dataset.distro;
      renderBar();
      syncSandboxControls();
    });
    document.getElementById('startStyleSeg').addEventListener('click', e => {
      const b = e.target.closest('[data-start-style]');
      if (!b) return;
      state.startStyle = b.dataset.startStyle;
      elDesk.dataset.startStyle = state.startStyle;
      syncSandboxControls();
    });
    document.getElementById('btnLiveClock').addEventListener('click', () => {
      state.liveClock = true;
      syncSandboxControls();
      renderBar();
      renderInboxContent();
    });
    document.querySelectorAll('[data-set-time]').forEach(btn => {
      btn.addEventListener('click', () => {
        state.liveClock = false;
        state.clockMinutes = +btn.dataset.setTime;
        syncSandboxControls();
        renderBar();
        renderInboxContent();
      });
    });
    document.getElementById('slClock').addEventListener('input', e => {
      state.liveClock = false;
      state.clockMinutes = +e.target.value;
      syncSandboxControls();
      renderBar();
      renderInboxContent();
    });

    document.getElementById('btnWinGhostty').addEventListener('click', () => {
      state.windows.ghostty.visible = !state.windows.ghostty.visible;
      if (state.windows.ghostty.visible) focusWindow('ghostty', true);
      else { renderWindows(); renderBar(); syncSandboxWinButtons(); }
    });
    document.getElementById('btnWinHelix').addEventListener('click', () => {
      state.windows.helix.visible = !state.windows.helix.visible;
      if (state.windows.helix.visible) focusWindow('helix', true);
      else { renderWindows(); renderBar(); syncSandboxWinButtons(); }
    });
    document.getElementById('btnWinSpec').addEventListener('click', () => {
      state.windows.spec.visible = !state.windows.spec.visible;
      if (state.windows.spec.visible) focusWindow('spec', true);
      else { renderWindows(); renderBar(); syncSandboxWinButtons(); }
    });
    document.getElementById('btnSpecTheme').addEventListener('click', () => {
      state.specPaper = !state.specPaper;
      if (!state.windows.spec.visible) state.windows.spec.visible = true;
      focusWindow('spec', true);
    });
    document.getElementById('btnWinReset').addEventListener('click', () => {
      Object.assign(state.windows.ghostty, { x: 56, y: 58, visible: true });
      Object.assign(state.windows.helix, { x: 656, y: 58, visible: true });
      Object.assign(state.windows.spec, { x: 240, y: 92, visible: false });
      renderWindows();
      syncSandboxWinButtons();
    });
    document.getElementById('btnViewportMode').addEventListener('click', () => {
      state.viewport16x9 = !state.viewport16x9;
      fitViewport();
      syncSandboxWinButtons();
    });
    document.getElementById('btnGridOverlay').addEventListener('click', () => {
      state.grid = !state.grid;
      elDesk.classList.toggle('grid-on', state.grid);
      syncSandboxWinButtons();
    });
    document.getElementById('notifyBtnGrid').addEventListener('click', e => {
      const b = e.target.closest('[data-fire-ntf]');
      if (b) fireNotification(b.dataset.fireNtf, { force: true });
    });

    // Export tab controls
    document.getElementById('exportKindSeg').addEventListener('click', e => {
      const b = e.target.closest('[data-exp]');
      if (!b) return;
      state.exportKind = b.dataset.exp;
      updateExportPreview();
    });
    document.getElementById('btnCopyJson').addEventListener('click', () => {
      const txt = getActiveExportJson();
      if (navigator.clipboard && navigator.clipboard.writeText) {
        navigator.clipboard.writeText(txt).catch(() => {});
      }
      fireNotification('sys', { force: true, src: 'Export', title: `${state.exportKind}-tokens.json copied`, body: `${txt.length} bytes ready for Rust sctk + wgpu.` });
    });
    document.getElementById('btnDownloadJson').addEventListener('click', () => {
      const filename = `${state.exportKind}-tokens.json`;
      const blob = new Blob([getActiveExportJson()], { type: 'application/json' });
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = filename;
      a.click();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
    });

    // 10) Global Drag-and-Drop Wallpaper Extraction
    let dragDepth = 0;
    window.addEventListener('dragenter', e => {
      if (e.dataTransfer && Array.from(e.dataTransfer.types || []).includes('Files')) {
        dragDepth += 1;
        elDropOverlay.classList.add('show');
      }
    });
    window.addEventListener('dragover', e => {
      if (e.dataTransfer && Array.from(e.dataTransfer.types || []).includes('Files')) {
        e.preventDefault();
      }
    });
    window.addEventListener('dragleave', () => {
      dragDepth = Math.max(0, dragDepth - 1);
      if (dragDepth === 0) elDropOverlay.classList.remove('show');
    });
    window.addEventListener('drop', e => {
      e.preventDefault();
      dragDepth = 0;
      elDropOverlay.classList.remove('show');
      const file = e.dataTransfer && e.dataTransfer.files && e.dataTransfer.files[0];
      if (file) handleWallpaperFile(file);
    });

    // 11) Global Keyboard Shortcuts
    let ntfCycle = 0;
    const ntfTypes = ['build', 'msg', 'alert', 'sys'];

    window.addEventListener('keydown', e => {
      if (e.key === 'F1' || (e.key === '`' && e.target.tagName !== 'INPUT')) {
        e.preventDefault();
        toggleLab();
        return;
      }
      if (e.key === 'Escape') {
        if (state.openSurf) closeAllSurfaces();
        else if (state.labOpen) toggleLab(false);
        return;
      }
      // Do not hijack typing inside Launcher search or form controls
      if (e.target.tagName === 'INPUT' || e.target.tagName === 'SELECT' || e.target.tagName === 'TEXTAREA') return;

      const k = e.key.toLowerCase();
      if ('1234567890'.includes(k) && k.length === 1 && !e.ctrlKey && !e.metaKey) {
        const targetWs = k === '0' ? 10 : +k;
        if (targetWs <= state.wsCount) switchWorkspace(targetWs);
      } else if (k === '/' || (e.altKey && e.code === 'Space')) {
        e.preventDefault();
        openSurface('launcher');
      } else if (k === 'c') {
        openSurface('control');
      } else if (k === 'i') {
        openSurface('inbox');
      } else if (k === 'a') {
        openSurface('media');
      } else if (k === 't') {
        openSurface('tray');
      } else if (e.key === '-' || e.key === '_') {
        state.muted = false;
        state.vol = Math.max(0, state.vol - 5);
        renderBar();
        if (state.openSurf === 'control') renderControlContent();
        showOsd('vol', state.vol);
      } else if (e.key === '=' || e.key === '+') {
        state.muted = false;
        state.vol = Math.min(100, state.vol + 5);
        renderBar();
        if (state.openSurf === 'control') renderControlContent();
        showOsd('vol', state.vol);
      } else if (k === 'm') {
        state.muted = !state.muted;
        renderBar();
        if (state.openSurf === 'control') renderControlContent();
        showOsd(state.muted ? 'mute' : 'vol', state.vol);
      } else if (e.key === '[') {
        state.bri = Math.max(10, state.bri - 5);
        updateFaderLive('bri', state.bri);
        showOsd('bri', state.bri);
      } else if (e.key === ']') {
        state.bri = Math.min(100, state.bri + 5);
        updateFaderLive('bri', state.bri);
        showOsd('bri', state.bri);
      } else if (k === 'p') {
        state.profileIdx = (state.profileIdx + 1) % PROFILES.length;
        if (state.openSurf === 'control') renderControlContent();
        showOsd('prof', 0, PROFILES[state.profileIdx].osd);
      } else if (k === 'n') {
        fireNotification(ntfTypes[ntfCycle++ % ntfTypes.length], { force: true });
      } else if (k === 'e') {
        cycleBarEdge();
      } else if (k === 'd') {
        state.pol = state.pol === 'dark' ? 'light' : 'dark';
        applyGlobalTheme();
      } else if (k === 'b') {
        state.mat = state.mat === 'blur' ? 'matte' : 'blur';
        applyGlobalTheme();
      } else if (k === 'o') {
        state.stroke = state.stroke === 'on' ? 'off' : 'on';
        applyGlobalTheme();
      } else if (k === 's') {
        const nextMap = { 1: 2, 2: 4, 4: 1 };
        state.motion.slowScale = nextMap[state.motion.slowScale] || 1;
        ME.applyMotionVars(elDesk, state.motion);
        syncLabMotionControls();
        updateTerminalContent();
      } else if (k === 'w') {
        const delta = e.shiftKey ? -1 : 1;
        state.wallIdx = (state.wallIdx + delta + CL.WALLS.length) % CL.WALLS.length;
        applyGlobalTheme();
      } else if (k === 'g') {
        state.grid = !state.grid;
        elDesk.classList.toggle('grid-on', state.grid);
        syncSandboxWinButtons();
      } else if (k === 'h') {
        state.zenPill = !state.zenPill;
        elLabPill.classList.toggle('hidden-zen', state.zenPill && !state.labOpen);
      }
    });

    window.addEventListener('resize', fitViewport);
  }

  /* ---------------------------------------------------------------- Low-Power Minute Clock Sync */
  function startClockSync() {
    let lastMin = -1;
    setInterval(() => {
      if (!state.liveClock) return;
      const m = getEffectiveMinutes();
      if (m !== lastMin) {
        lastMin = m;
        renderBar();
        if (state.openSurf === 'inbox') renderInboxContent();
        if (state.labOpen) syncSandboxControls();
      }
    }, 15000);
  }

  /* ---------------------------------------------------------------- Public Debug Hook & Bootstrap */
  window.SIGV_SIM = {
    state,
    openSurface,
    closeAllSurfaces,
    switchWorkspace,
    stepWorkspace,
    setWorkspaceCount,
    showOsd,
    fireNotification,
    cycleBarEdge,
    toggleLab,
    togglePlay,
    switchTrack,
    handleWallpaperFile,
    getIdleSnapshot: () => idleMon.compute(),
    exportMotionJson: () => ME.buildMotionTokensExport(state.motion, state.edge),
    exportChromaJson: () => CL.buildChromaTokensExport(activeWall(), state.schemeIdx, state.pol, state.mat),
  };

  renderWindows();
  renderMediaContent();
  applyGlobalTheme();
  syncLabMotionControls();
  syncSandboxControls();
  fitViewport();
  bindEvents();
  startClockSync();
})();
