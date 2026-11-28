/* ==========================================================================
   SIGV // Stage 1 — Fancy De-Microsofted Neo-Metro Runtime (v0.6)
   Locked Spine: L2 Dynamic Controls · T2 Icon Strip Tray · W3 Workspaces · M1 Media
   New Fancy Experiments:
     1) Monochrome Distro Emblem (EndeavourOS / Arch / Nix / SIGV — Zero Windows!)
     2) Per-Track Dynamic Album Chroma + 44-Bar Stepped Waveform on M1 Media
     3) Two-Tone Atmospheric Inbox: Geometric Weather + Solar Daylight Line + Scroll
     4) De-Microsofted L2 Controls: C1 Twin Vertical Braun Faders vs C2 Bento-0px
        + Stepped Oscilloscope Performance Monitor (CPU/MEM/TEMP Sparklines)
   ========================================================================== */
(function () {
  'use strict';
  const D = window.SIGV_CHROMA;
  const KEY = 'sigv.stage1.v11';
  const WALLS = D.wallpapers;
  const SCHEME_NAMES = ['VIVID', 'ADJACENT', 'INDUSTRIAL', 'OBSIDIAN', 'CHALK'];

  /* Official monochrome distro glyphs from Symbols Nerd Font (font-logos U+F300..U+F375) + preserved SIGV Vector! */
  const DISTROS = [
    { id: 'eos',    short: 'EOS',  name: 'EndeavourOS', source: 'NF U+F322', cp: '&#xF322;', topbar: true },
    { id: 'arch',   short: 'ARCH', name: 'Arch Linux',  source: 'NF U+F303', cp: '&#xF303;', topbar: true },
    { id: 'nix',    short: 'NIX',  name: 'NixOS',       source: 'NF U+F313', cp: '&#xF313;', topbar: true },
    { id: 'sigv',   short: 'SIGV', name: 'SIGV Vector', source: 'CUSTOM SVG', cp: null,      topbar: true },
    { id: 'fedora', short: 'FED',  name: 'Fedora',      source: 'NF U+F30A', cp: '&#xF30A;', topbar: false },
    { id: 'tux',    short: 'TUX',  name: 'Linux Tux',   source: 'NF U+F31A', cp: '&#xF31A;', topbar: false },
  ];
  const CTRL_MODES = [
    { id: 'c2', short: 'C2 BENTO ■',     name: 'C2 · Architectural Bento-0px + Meter Faders', desc: '锁定主案：统一 6px 间距建筑化 Bento + 42px 凹槽标尺推子 + CPU 示波 / 内存左起分配矩阵' },
    { id: 'c1', short: 'C1 VERT FADERS', name: 'C1 · Vertical Braun Faders',                  desc: '备选方案：左开关 + 右侧双竖向 Braun 推子 + 性能区' },
  ];
  const WS_MODES = [
    { id: 'w4', short: 'W4 VERNIER ■', studioShort: 'W4 VERNIER ■', name: 'W4 · Leica Vernier Ruler (Locked)', desc: '2px 垂直信号刀锋 + 游标刻度，与 C2/OSD 完全同源', studioDesc: '2px vertical signal blade + vernier ticks, unified with C2 & OSD' },
    { id: 'w3', short: 'W3 STRIP',     studioShort: 'W3 STRIP',     name: 'W3 · Swiss Bleed Strip',            desc: '24px ExtraLight 数字贴底出血 + 右上 5×5 角标', studioDesc: '24px ExtraLight bottom-bleed numeral + 5×5 corner mark' },
    { id: 'w1', short: 'W1 INDEX',     studioShort: 'W1 INDEX',     name: 'W1 · Editorial Index',              desc: '字阶反差 [■ 02]', studioDesc: 'Typographic scale contrast [■ 02]' },
    { id: 'w2', short: 'W2 SIGNAL',    studioShort: 'W2 SIGNAL',    name: 'W2 · Niri Column Signal',           desc: '零数字几何分段', studioDesc: 'Numeral-free geometric column ticks' },
  ];
  /* 4 real tracks mapped to distinct Wallpapers so M1 demonstrates TRUE Per-Track Album Chroma! */
  const TRACKS = [
    { wallIdx: 1, title: 'Crimson Signal', artist: 'Halcyon Array', album: 'Redline · 2026', cur: '01:42', tot: '04:18', pct: 40, src: 'Spotify' },
    { wallIdx: 0, title: 'Hyperion Drift', artist: 'Kaelen Voss',   album: 'Low Orbit · 2026', cur: '02:14', tot: '03:56', pct: 57, src: 'Spotify' },
    { wallIdx: 4, title: 'Chlorophyll IV', artist: 'Nora Vane',     album: 'Glasshouse · 2025', cur: '01:08', tot: '04:40', pct: 24, src: 'MPD' },
    { wallIdx: 5, title: 'Nocturne Lake',  artist: 'Aether Unit',   album: 'Deep Violet · 2026', cur: '03:05', tot: '04:12', pct: 73, src: 'Spotify' },
  ];

  function loadState() {
    let s = {
      wall: 3, scheme: 0, pol: 'dark', mat: 'blur', stroke: 'on', ws: 'w4', ctrl: 'c2', edge: 'bottom',
      distro: 'eos', track: 0, cal: false, setTab: 'appearance', scene: 'B', grid: false,
      ctrlMods: { wifi: true, bt: true, quick4: true, faders: true, perf: true, vpn: false },
    };
    try { Object.assign(s, JSON.parse(localStorage.getItem(KEY) || '{}')); } catch (e) {}
    const q = new URLSearchParams(location.search);
    if (q.has('wall')) {
      const w = q.get('wall');
      const i = WALLS.findIndex(x => x.id === w || x.file === w);
      s.wall = i >= 0 ? i : Math.max(0, Math.min(WALLS.length - 1, parseInt(w, 10) || 0));
    }
    if (q.has('scheme')) s.scheme = Math.max(0, Math.min(4, parseInt(q.get('scheme'), 10) || 0));
    if (q.has('pol')) s.pol = q.get('pol') === 'light' ? 'light' : 'dark';
    if (q.has('mat')) s.mat = q.get('mat') === 'matte' ? 'matte' : 'blur';
    if (q.has('stroke')) s.stroke = q.get('stroke') === 'on' ? 'on' : 'off';
    if (q.has('ws') && ['w1', 'w2', 'w3', 'w4'].includes(q.get('ws'))) s.ws = q.get('ws');
    if (q.has('ctrl') && ['c1', 'c2'].includes(q.get('ctrl'))) s.ctrl = q.get('ctrl');
    if (q.has('distro') && DISTROS.some(d => d.id === q.get('distro'))) s.distro = q.get('distro');
    if (q.has('track')) s.track = Math.max(0, Math.min(TRACKS.length - 1, parseInt(q.get('track'), 10) || 0));
    if (q.has('cal')) s.cal = q.get('cal') === '1' || q.get('cal') === 'open';
    if (q.has('tab') && ['controls', 'appearance', 'bar', 'inbox', 'media', 'launcher', 'system'].includes(q.get('tab'))) s.setTab = q.get('tab');
    if (q.has('scene')) s.scene = q.get('scene').toUpperCase();
    if (q.has('grid')) s.grid = q.get('grid') === '1';
    if (s.wall >= WALLS.length) s.wall = 0;
    return s;
  }
  function saveState(s) { try { localStorage.setItem(KEY, JSON.stringify(s)); } catch (e) {} }

  function hexRgb(h) { return [1, 3, 5].map(i => parseInt(h.slice(i, i + 2), 16)); }
  function rgba(h, a) { const [r, g, b] = hexRgb(h); return `rgba(${r},${g},${b},${a})`; }
  function lin(c) { c /= 255; return c <= 0.04045 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4); }
  function relLum(h) { const [r, g, b] = hexRgb(h).map(lin); return 0.2126 * r + 0.7152 * g + 0.0722 * b; }
  function contrast(a, b) { let x = relLum(a), y = relLum(b); if (x < y) [x, y] = [y, x]; return (x + 0.05) / (y + 0.05); }
  function oklch(h) {
    const [r, g, b] = hexRgb(h).map(lin);
    const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
    const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
    const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
    const L = 0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s;
    const A = 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s;
    const B = 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s;
    const C = Math.hypot(A, B); let H = Math.atan2(B, A) * 180 / Math.PI; if (H < 0) H += 360;
    return { L, C, H };
  }
  function inkOn(bg) { return contrast(bg, '#090b0d') >= contrast(bg, '#ffffff') ? '#090b0d' : '#ffffff'; }
  function scheme(wallIdx, schemeIdx) { const w = WALLS[wallIdx]; return schemeIdx >= 3 ? D.presets[schemeIdx - 3] : w.schemes[schemeIdx]; }
  function tokens(wallIdx, schemeIdx, pol) { return scheme(wallIdx, schemeIdx)[pol]; }

  function tokenVars(T, pol, mat) {
    const dark = pol === 'dark', blur = mat === 'blur';
    const a = blur ? T['alpha-blur'] : T['alpha-matte'];
    return {
      '--v': T['sig-vivid'], '--soft': T['sig-soft'], '--sec': T['sig-secondary'], '--ter': T['sig-tertiary'],
      '--base': T['surface-base'], '--elev': T['surface-elevated'],
      '--tx': T['text-primary'], '--tx2': T['text-secondary'], '--tx3': T['text-muted'],
      '--hair': T['border-hairline'],
      '--hair-soft': dark ? 'rgba(255,255,255,0.068)' : 'rgba(12,16,22,0.085)',
      '--outline': dark ? 'rgba(255,255,255,0.092)' : 'rgba(14,18,26,0.105)',
      '--edge': T['border-strong'],
      '--onv': T['on-vivid'],
      '--base-a': rgba(T['surface-base'], a),
      '--elev-a': rgba(T['surface-elevated'], blur ? (dark ? 0.68 : 0.76) : 1.0),
      '--elev-sub': dark ? 'rgba(255,255,255,0.045)' : 'rgba(12,16,24,0.045)',
      '--zone-hi': dark ? 'rgba(255,255,255,0.036)' : 'rgba(12,16,24,0.035)',
      '--zone-deep': dark ? 'rgba(0,0,0,0.28)' : 'rgba(12,16,24,0.06)',
      '--dot-grid': dark ? 'rgba(255,255,255,0.032)' : 'rgba(12,16,24,0.045)',
      '--tint': dark ? rgba(T['sig-soft'], 0.095) : rgba(T['sig-soft'], 0.66),
      '--vfill': rgba(T['sig-vivid'], dark ? 0.24 : 0.18),
      '--sfill': rgba(T['sig-secondary'], dark ? 0.22 : 0.17),
      '--ttint': rgba(T['sig-tertiary'], dark ? 0.16 : 0.12),
      '--alpha': a,
    };
  }
  function varsStyle(obj) { return Object.entries(obj).map(([k, v]) => `${k}:${v}`).join(';'); }

  function apply(el, st) {
    const T = tokens(st.wall, st.scheme, st.pol);
    const v = tokenVars(T, st.pol, st.mat);
    v['--wall'] = `url("${WALLS[st.wall].path}")`;
    for (const k in v) el.style.setProperty(k, v[k]);
    el.dataset.pol = st.pol;
    el.dataset.mat = st.mat;
    el.dataset.stroke = st.stroke || state.stroke || 'on';
    el.classList.add('sg');
    return T;
  }

  /* ---------------------------------------------------------------- Monochrome Distro Emblems (Real Nerd Font font-logos + Preserved SIGV SVG!) */
  function distroMark(kind, inv) {
    kind = kind || state.distro || 'eos';
    const fg = inv ? 'var(--onv)' : 'currentColor';
    const ac = inv ? 'var(--onv)' : 'var(--v)';
    if (kind === 'sigv') {
      return `<svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
        <path d="M2 12L9 2h4.5L6.5 12H2z" fill="${fg}"/>
        <rect x="10.5" y="10.5" width="3.5" height="3.5" fill="${ac}"/></svg>`;
    }
    const item = DISTROS.find(d => d.id === kind) || DISTROS[0];
    return `<i class="distro-glyph" style="color:${fg}" aria-hidden="true">${item.cp}</i>`;
  }

  /* ---------------------------------------------------------------- Geometric Weather Pictogram (Mathematically Centered at 13,13!) */
  function weatherGlyph(kind) {
    if (kind === 'rain') {
      return `<svg width="26" height="26" viewBox="0 0 26 26" class="ic wx-ic" aria-hidden="true">
        <path d="M4 11h18M7 7h12"/><path d="M8 15v5M13 15v7M18 15v5" stroke="var(--v)"/></svg>`;
    }
    /* Pure centered 0px architectural sun — center of mass exactly (13, 13) */
    return `<svg width="26" height="26" viewBox="0 0 26 26" class="ic wx-ic" aria-hidden="true">
      <rect x="9" y="9" width="8" height="8" stroke="var(--v)" stroke-width="1.5"/>
      <path d="M13 2.5v3.5M13 20v3.5M2.5 13h3.5M20 13h3.5M5.6 5.6l2.2 2.2M20.4 5.6l-2.2 2.2M5.6 20.4l2.2-2.2M20.4 20.4l-2.2-2.2" stroke="currentColor" stroke-width="1.4"/></svg>`;
  }

  /* ---------------------------------------------------------------- Icons */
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
    box: '<path d="M8 1.5 14 4.5v7l-6 3-6-3v-7zM2 4.5l6 3 6-3M8 7.5v7"/>',
    arrow: '<path d="M2.5 8h11M9.5 4l4 4-4 4"/>',
    chevUp: '<path d="M3.5 10.5 8 6l4.5 4.5"/>',
    chevDown: '<path d="M3.5 5.5 8 10l4.5-4.5"/>',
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
    grip: '<rect class="f" x="5" y="3" width="2" height="2"/><rect class="f" x="9" y="3" width="2" height="2"/><rect class="f" x="5" y="7" width="2" height="2"/><rect class="f" x="9" y="7" width="2" height="2"/><rect class="f" x="5" y="11" width="2" height="2"/><rect class="f" x="9" y="11" width="2" height="2"/>',
    sliders: '<path d="M2 4h12M2 8h12M2 12h12"/><rect class="f" x="4" y="2.25" width="2.5" height="3.5"/><rect class="f" x="9.5" y="6.25" width="2.5" height="3.5"/><rect class="f" x="5.5" y="10.25" width="2.5" height="3.5"/>',
    calendar: '<rect x="2" y="3" width="12" height="11"/><path d="M2 6.5h12M5.5 1.5v2.5M10.5 1.5v2.5"/><rect class="f" x="9" y="9" width="2.5" height="2.5"/>',
    layers: '<path d="M8 2 14 5.5 8 9 2 5.5zM2 8.75 8 12.25 14 8.75M2 11.75 8 15 14 11.75"/>',
    palette: '<rect x="2" y="2" width="12" height="12"/><path d="M8 2v12M2 8h12"/><rect class="f" x="3.5" y="3.5" width="3" height="3"/>',
    barIcon: '<rect x="1.75" y="2.5" width="12.5" height="11"/><path d="M1.75 10.25h12.5"/><rect class="f" x="3.5" y="11.25" width="3" height="1.25"/>',
    plus: '<path d="M8 3v10M3 8h10"/>',
  };
  function icon(name, size) { size = size || 16; return `<svg class="ic" width="${size}" height="${size}" viewBox="0 0 16 16" aria-hidden="true">${P[name] || ''}</svg>`; }
  const NOW = { t: '00:15', day: 'Fri', date: 'Nov 27' };

  /* ---------------------------------------------------------------- Workspaces */
  function workspacesHtml(mode) {
    mode = mode || state.ws || 'w4';
    const items = [{ n:'01', s:'1', cls:'occ' }, { n:'02', s:'2', cls:'cur' }, { n:'03', s:'3', cls:'occ' }, { n:'04', s:'4', cls:'emp' }, { n:'05', s:'5', cls:'emp' }];
    if (mode === 'w2') return `<div class="ws" data-ws="w2">${items.map(it => it.cls==='cur' ? `<i class="cur"><span class="seg-col"></span><span class="seg-col dim"></span></i>` : `<i class="${it.cls}"><span class="seg-col"></span></i>`).join('')}</div>`;
    if (mode === 'w1') return `<div class="ws" data-ws="w1">${items.map(it => `<i class="${it.cls} num">${it.n}</i>`).join('')}</div>`;
    if (mode === 'w4') return `<div class="ws" data-ws="w4">${items.map(it => `<i class="${it.cls} num">${it.cls==='cur'?it.n:''}</i>`).join('')}</div>`;
    return `<div class="ws" data-ws="w3">${items.map(it => `<i class="${it.cls} num">${it.s}</i>`).join('')}</div>`;
  }

  /* ---------------------------------------------------------------- SURFACE 01: sigv-bar */
  function bar(o) {
    o = Object.assign({
      edge: 'bottom', density: 'std', wsMode: null, distro: null,
      launcher: false, control: false, inbox: false, media: false, tray: false,
      unread: 3, dnd: false, cls: 'sf', vol: 68, muted: false, cpu: 14, gpu: 3, mem: 38, hotCpu: false, ime: '拼',
    }, o || {});
    const wsHtml = workspacesHtml(o.wsMode || state.ws);
    const logo = distroMark(o.distro || state.distro, o.launcher);
    const trk = TRACKS[state.track] || TRACKS[0];

    if (o.edge === 'left') {
      return `<div class="${o.cls} bar" data-edge="left">
        <div class="z z-start"><div class="b-start${o.launcher ? ' on' : ''}">${logo}</div>${wsHtml}</div>
        <div class="z z-end">
          <div class="tray${o.tray ? ' on' : ''}"><span class="ime">${o.ime}</span><span class="ti live">${icon('proxy', 14)}</span><span class="ti">${icon('vpn', 14)}</span></div>
          <div class="b-ctrl${o.control ? ' on' : ''}"><span>${icon('wifi', 15)}</span><span>${icon('vol', 15)}</span><span>${icon('bat', 15)}</span></div>
          <div class="b-clk${o.inbox ? ' on' : ''}"><span class="t num">00<br>15</span><span class="d num">27</span></div>
        </div>
      </div>`;
    }

    const focus = o.density === 'min' ? '' : `<div class="focus"><span class="app">Ghostty</span><span class="sep">·</span><span class="ttl ell">~/dev/sigv</span></div>`;
    const mPol = o.pol || state.pol;
    const mT = tokens(trk.wallIdx, 0, mPol);
    const mStyle = `--v:${mT['sig-vivid']};--tint:${rgba(mT['sig-soft'], mPol === 'dark' ? 0.13 : 0.62)};--vfill:${rgba(mT['sig-vivid'], mPol === 'dark' ? 0.24 : 0.18)}`;
    const mediaPill = (o.density === 'media' || o.media)
      ? `<div class="z z-center"><div class="b-media${o.media ? ' on' : ''}" style="${mStyle}">
          <span class="eq"><b style="height:5px"></b><b style="height:10px"></b><b style="height:7px"></b></span>
          <span class="tr ell">${trk.title} <span class="ar">— ${trk.artist}</span></span>
          <span class="pg"><b style="width:${trk.pct}%"></b></span>
        </div></div>` : '';
    const tele = (o.density === 'tele' || o.hotCpu)
      ? `<div class="b-tele"><span class="${o.hotCpu ? 'hot' : ''}"><em>CPU</em> <b class="num" style="font-weight:500">${String(o.cpu).padStart(2,'0')}%</b></span><span><em>GPU</em> <b class="num" style="font-weight:500">${String(o.gpu).padStart(2,'0')}%</b></span><span><em>MEM</em> <b class="num" style="font-weight:500">${String(o.mem).padStart(2,'0')}%</b></span></div>` : '';
    const trayHtml = `<div class="tray${o.tray ? ' on' : ''}"><span class="ime">${o.ime}</span><span class="ti live">${icon('proxy', 14)}</span><span class="ti">${icon('vpn', 14)}</span><span class="ti">${icon('note', 14)}</span><span class="more">${icon('chevUp', 11)}<span class="num">5</span></span></div>`;
    const volEl = o.muted ? `<span class="muted">${icon('mute', 15)}<span>Mute</span></span>` : `<span>${icon('vol', 15)}<span class="num">${o.vol}</span></span>`;
    const ctrlHtml = `<div class="b-ctrl${o.control ? ' on' : ''}"><span>${icon('wifi', 15)}</span>${o.density==='min'?`<span>${icon('vol', 15)}</span>`:volEl}<span>${icon('bat', 15)}<span class="num">82%</span></span></div>`;
    const clkHtml = `<div class="b-clk${o.inbox ? ' on' : ''}"><span class="t num">${NOW.t}</span><span class="d">${NOW.day} 27</span>${o.dnd?'<span class="dot dnd"></span>':(o.unread?'<span class="dot"></span>':'')}</div>`;

    return `<div class="${o.cls} bar" data-edge="${o.edge}">
      <div class="z z-start"><div class="b-start${o.launcher ? ' on' : ''}">${logo}</div>${wsHtml}${focus}</div>
      ${mediaPill}
      <div class="z z-end">${tele}${trayHtml}${ctrlHtml}${clkHtml}</div>
    </div>`;
  }

  /* ---------------------------------------------------------------- SURFACE 02A: sigv-control (L2 Dynamic · Elevated C2 Architectural Bento-0px + Meter Faders!) */
  const CPU_HIST = [12,16,14,20,28,34,24,18,14,11,13,15,44,62,70,52,30,22,17,14,13,15,12,14];
  const CPU_HOT  = [22,28,34,42,48,56,64,72,78,84,88,82,76,80,86,91,88,84,82,86,84,80,82,84];

  function sparkHtml(arr, hotAt) {
    return `<div class="spark">${arr.map((v, i) => {
      const h = Math.max(8, Math.round(v * 0.96));
      const isLive = i === arr.length - 1;
      const c = (hotAt && v >= hotAt) ? 'hot' : (isLive || v >= 48 ? 'hi' : (v >= 28 ? 'mid' : ''));
      return `<b class="${c}" style="height:${h}%"></b>`;
    }).join('')}</div>`;
  }
  /* Left-to-right stepped Memory Allocation Matrix (24 quads: Active + Page Cache + Free) */
  function memAllocHtml(usedPct, cachePct) {
    const total = 24;
    const usedN = Math.round(total * usedPct / 100);
    const cacheN = Math.round(total * cachePct / 100);
    let cells = '';
    for (let i = 0; i < total; i++) {
      const cls = i < usedN ? 'used' : (i < usedN + cacheN ? 'cache' : '');
      cells += `<b class="${cls}"></b>`;
    }
    return `<div class="alloc">${cells}</div>`;
  }

  function control(o, st) {
    o = Object.assign({ cls: 'sf', variant: 'A', mode: null, showPerf: true, respectMods: false }, o || {});
    st = st || state;
    const mode = o.mode || st.ctrl || 'c2';
    const T = tokens(st.wall, st.scheme, st.pol);
    const A = o.variant === 'A';
    const volPct = 68, briPct = A ? 45 : 30;
    const ticks4 = '<span class="ticks"><i></i><i></i><i></i><i></i></span>';
    const M = o.respectMods ? Object.assign({ wifi:true, bt:true, quick4:true, faders:true, perf:true, vpn:false }, st.ctrlMods || {}) : { wifi:true, bt:true, quick4:true, faders:true, perf:o.showPerf, vpn:false };

    const pwHtml = `<div class="cp-pw">
      <button title="Lock">${icon('lock', 14)}</button><button title="Suspend">${icon('suspend', 14)}</button>
      <button title="Reboot">${icon('reboot', 14)}</button><button class="${A ? 'warn' : 'focus'}" title="Power">${icon('power', 14)}</button>
    </div>`;

    const tiles = A ? [
      ['wifi', 'Wi-Fi', 'Atlas 5G', 1], ['bt', 'Bluetooth', '2 devices', 1],
      ['perf', 'Balanced', 'Profile', 1], ['night', 'Night', 'Off', 0],
      ['dnd', 'Quiet', 'Off', 0], ['mic', 'Mic', 'Live', 0],
    ] : [
      ['wifi', 'Wi-Fi', 'Atlas 5G', 1], ['bt', 'Bluetooth', 'Off', 0],
      ['perf', 'Saver', 'Active', 1], ['night', 'Night', '3400K', 1],
      ['dnd', 'Quiet', '08:00', 1], ['micoff', 'Mic', 'Muted', 0, 'alert'],
    ];

    let coreHtml;
    if (mode === 'c2') {
      const topRow = (M.wifi || M.bt) ? `<div class="bento-top" style="${!(M.wifi && M.bt) ? 'grid-template-columns:1fr' : ''}">
          ${M.wifi ? `<div class="bento-hero on">
            <div class="row">${icon('wifi', 17)}<span class="sig-bars"><b style="height:4px"></b><b style="height:7px"></b><b style="height:10px"></b><b style="height:12px" class="dim"></b></span></div>
            <div class="bento-bot"><div><div class="nm">Atlas 5G</div><div class="st num">866 Mbps · Wi-Fi 6</div></div><span class="bento-chev">${icon('chevRight', 12)}</span></div>
          </div>` : ''}
          ${M.bt ? `<div class="bento-sec${A ? ' on' : ''}">
            <div>${icon('bt', 17)}</div>
            <div class="bento-bot"><div><div class="nm">Bluetooth</div><div class="st">${A ? '2 devices' : 'Off'}</div></div><span class="bento-chev">${icon('chevRight', 12)}</span></div>
          </div>` : ''}
        </div>` : '';
      const vpnRow = M.vpn ? `<div class="bento-sec on" style="height:52px;margin-top:6px;flex-direction:row;align-items:center">
          <div style="display:flex;align-items:center;gap:10px">${icon('vpn', 16)}<div><div class="nm">Tailscale VPN</div><div class="st">Exit · Hong Kong</div></div></div>
          <span class="bento-chev">${icon('chevRight', 12)}</span>
        </div>` : '';
      const quickRow = M.quick4 ? `<div class="bento-row4">
          <div class="bento-sq on">${icon('perf', 16)}<span>${A ? 'Balanced' : 'Saver'}</span></div>
          <div class="bento-sq${A ? '' : ' on'}">${icon('night', 16)}<span>${A ? 'Night' : '3400K'}</span></div>
          <div class="bento-sq${A ? '' : ' on'}">${icon('dnd', 16)}<span>Quiet</span></div>
          <div class="bento-sq${A ? '' : ' alert'}">${icon(A ? 'mic' : 'micoff', 16)}<span>${A ? 'Mic' : 'Muted'}</span></div>
        </div>` : '';
      const faderRow = M.faders ? `<div class="mf-stack">
          <div class="mf${A ? '' : ' mute'}">
            <span class="fill" style="width:${A ? volPct : 0}%"></span>${ticks4}
            <span class="l">${icon(A ? 'vol' : 'mute', 16)}<span class="lb">Speakers</span></span>
            <span class="val num">${A ? volPct : 'MUTED'}</span>
          </div>
          <div class="mf sec">
            <span class="fill" style="width:${briPct}%"></span>${ticks4}
            <span class="l">${icon('bri', 16)}<span class="lb">Display</span></span>
            <span class="val num">${briPct}</span>
          </div>
        </div>` : '';
      coreHtml = `<div>${topRow}${vpnRow}${quickRow}${faderRow}</div>`;
    } else {
      const vt = '<span class="vticks"><i></i><i></i><i></i><i></i><i></i></span>';
      coreHtml = `<div class="c1-split">
        <div class="c1-tiles">${tiles.map(([ic, nm, s, on, ex]) => `
          <div class="cp-tile${on ? ' on' : ''}${ex === 'alert' ? ' alert' : ''}">
            ${icon(ic, 16)}<div><div class="nm ell">${nm}</div><div class="st ell">${s}</div></div>
          </div>`).join('')}</div>
        <div class="c1-faders">
          <div class="vf${A ? '' : ' mute'}">
            <span class="fill" style="height:${A ? volPct : 14}%"></span>${vt}
            <span class="num-top num">${A ? volPct : '—'}</span>${icon(A ? 'vol' : 'mute', 16)}
          </div>
          <div class="vf sec">
            <span class="fill" style="height:${briPct}%"></span>${vt}
            <span class="num-top num">${briPct}</span>${icon('bri', 16)}
          </div>
        </div>
      </div>`;
    }

    const perfZone = M.perf ? `<div class="perf-zone">
      <div class="perf-grid">
        <div class="pf-ch">
          <div class="pf-hd"><span class="lb">CPU</span><span class="val num">${A ? 14 : 84}<small>%</small></span></div>
          ${sparkHtml(A ? CPU_HIST : CPU_HOT, 68)}
          <div class="pf-meta num"><span>${A ? '48°C' : '82°C'}</span><span>${A ? '2.8 GHz' : '4.5 GHz'}</span></div>
        </div>
        <div class="pf-ch">
          <div class="pf-hd"><span class="lb">Memory</span><span class="val num">${A ? 38 : 64}<small>%</small></span></div>
          ${memAllocHtml(A ? 38 : 64, A ? 12 : 10)}
          <div class="pf-meta num"><span>${A ? '6.1 / 16 GB' : '10.2 / 16 GB'}</span><span>${A ? 'Cache 1.9G' : 'Cache 1.6G'}</span></div>
        </div>
      </div>
    </div>` : '';

    const swHtml = `<div class="sw-dots">${['sig-vivid','sig-soft','sig-secondary','sig-tertiary','surface-base','surface-elevated'].map(k => `<i style="background:${T[k]}"></i>`).join('')}</div>`;
    return `<div class="${o.cls} ctrl-l2">
      <div class="ctrl-top">
        <div class="ctrl-hd">
          <div class="title">Controls</div>
          <div class="right"><span class="bat-pill num">${icon('bat', 14)}82%</span><span class="hd-sep"></span>${pwHtml}</div>
        </div>
        ${coreHtml}
      </div>
      ${perfZone}
      <div class="ctrl-foot">${swHtml}<div class="txt-sw"><span class="on">${st.pol==='dark'?'Dark':'Light'}</span><span class="on">${st.mat==='blur'?'Blur':'Matte'}</span></div></div>
    </div>`;
  }

  /* ---------------------------------------------------------------- SURFACE 02B: sigv-inbox (Centered Sun + Expandable Calendar + Scrollable Feed!) */
  const NOV_2026_EVENTS = new Set([6, 12, 18, 24, 27, 29]);
  function monthGridHtml() {
    const dows = ['M','T','W','T','F','S','S'];
    const cells = [];
    for (let d = 26; d <= 31; d++) cells.push({ n: d, out: true });
    for (let d = 1; d <= 30; d++) cells.push({ n: d, out: false });
    for (let d = 1; d <= 6; d++) cells.push({ n: d, out: true });
    const grid = cells.map((c, idx) => {
      const wknd = (idx % 7) >= 5;
      const isNow = !c.out && c.n === 27;
      const hasEv = !c.out && NOV_2026_EVENTS.has(c.n);
      const cls = `cal-d num${c.out ? ' out' : ''}${wknd && !c.out ? ' wknd' : ''}${isNow ? ' now' : ''}`;
      return `<div class="${cls}">${c.n}${hasEv ? '<i class="ev"></i>' : ''}</div>`;
    }).join('');
    return `<div class="cal-dow">${dows.map(x => `<span>${x}</span>`).join('')}</div>
      <div class="cal-grid">${grid}</div>
      <div class="cal-slot">
        <div class="cal-evs ell">
          <span class="cal-ev"><span class="reg sm" style="--rc:var(--v)"></span><b class="num">14:00</b> Niri sync</span>
          <span class="cal-ev"><span class="reg sm" style="--rc:var(--sec)"></span><b class="num">19:30</b> Rust study</span>
        </div>
        <span class="cal-add" title="Future calendar actions">+</span>
      </div>`;
  }

  function inbox(o, st) {
    o = Object.assign({ cls: 'sf', variant: 'A', extraItems: false, expanded: null }, o || {});
    st = st || state;
    const A = o.variant === 'A';
    const isExp = o.expanded != null ? o.expanded : !!st.cal;
    const days = [['M','23'], ['T','24', 0, 1], ['W','25'], ['T','26'], ['F','27', 1, 1], ['S','28'], ['S','29', 0, 1]];
    const weekHtml = `<div class="week">${days.map(([d, n, cur, ev]) => `<div class="wd${cur ? ' now' : ''}"><em>${d}</em><b class="num">${n}</b>${ev ? '<i class="ev"></i>' : ''}</div>`).join('')}</div>`;
    const calZone = `<div class="cal-zone">
      <div class="cal-bar">
        <span class="cal-month">November 2026</span>
        <span class="cal-ctl">
          ${isExp ? '<span class="cal-nav">‹</span><span class="cal-nav">Today</span><span class="cal-nav">›</span>' : ''}
          <button class="cal-tog" data-toggle-cal="1">${isExp ? 'Week' : 'Month'}${icon(isExp ? 'chevUp' : 'chevDown', 11)}</button>
        </span>
      </div>
      ${isExp ? monthGridHtml() : weekHtml}
    </div>`;

    /* Sharper dynamic range for 12-hour temperature curve (10° -> 18°) */
    const wxTemps = [24, 18, 22, 38, 60, 82, 98, 86, 68, 50, 36, 26];
    const wxBars = `<div class="wx-bars">${wxTemps.map((h, i) => `<i class="${i===6?'now':(h>=60?'warm':'')}" style="height:${h}%"></i>`).join('')}</div>`;

    let feed = A ? `
      <div class="in-item" style="--ic-c:var(--v)"><div class="ih"><span class="reg sm" style="--rc:var(--v)"></span><span class="src">Cargo</span><span class="tm num">00:12</span></div><div class="it">Release build finished</div><div class="ib">sigv 0.1.0 compiled in 41.2s</div></div>
      <div class="in-item" style="--ic-c:var(--sec)"><div class="ih"><span class="reg sm" style="--rc:var(--sec)"></span><span class="src">Signal</span><span class="tm num">23:58</span></div><div class="it">Mira Okafor</div><div class="ib">Updated the Niri layout config — builds cleanly.</div></div>
      <div class="in-item" style="--ic-c:var(--ter)"><div class="ih"><span class="reg sm" style="--rc:var(--ter)"></span><span class="src">System</span><span class="tm num">23:41</span></div><div class="it">Thermal limit reached</div><div class="ib">CPU 86°C — governor clamped cleanly.</div></div>`
      : `<div style="padding:20px 0 4px;color:var(--tx3);font-size:13px">All clear · Quiet until 08:00</div>`;

    if (o.extraItems) {
      feed += `
      <div class="in-item" style="--ic-c:var(--v)"><div class="ih"><span class="reg sm" style="--rc:var(--v)"></span><span class="src">GitHub</span><span class="tm num">22:15</span></div><div class="it">niri v26.04 tagged</div><div class="ib">Native ext-background-effect blur landed.</div></div>
      <div class="in-item" style="--ic-c:var(--sec)"><div class="ih"><span class="reg sm" style="--rc:var(--sec)"></span><span class="src">Syncthing</span><span class="tm num">21:40</span></div><div class="it">Vault synced</div><div class="ib">12 notes updated from workstation.</div></div>
      <div class="in-item" style="--ic-c:var(--v)"><div class="ih"><span class="reg sm" style="--rc:var(--v)"></span><span class="src">Calendar</span><span class="tm num">20:00</span></div><div class="it">Stage 2 Motion Review</div><div class="ib">Tomorrow · 10:00</div></div>`;
    }

    return `<div class="${o.cls} inbox-sheet">
      <div class="in-atmo">
        <div class="in-row1">
          <div><div class="in-clk num">${NOW.t}</div><div class="in-date">Friday<span>Nov 27</span></div></div>
          <div class="wx">
            <div class="wx-top">${weatherGlyph('clear')}<span class="wx-temp num">14°</span></div>
            <div class="wx-sub">Clear · <span class="num">11° / 18°</span></div>
          </div>
        </div>
        <div class="wx-viz">
          ${wxBars}
          <div class="solar">
            <div class="solar-rail"><span class="day-span"></span><span class="sun-sq"></span></div>
            <div class="solar-times num"><span>07:12 ↑</span><span>Daylight 10h 36m</span><span>↓ 17:48</span></div>
          </div>
        </div>
      </div>
      ${calZone}
      <div class="in-feed-wrap">
        <div class="in-nh"><h3>Notifications</h3><span class="clr">${A ? 'Clear all' : 'Quiet'}</span></div>
        <div class="in-list">${feed}</div>
      </div>
    </div>`;
  }

  /* ---------------------------------------------------------------- SURFACE 02D: sigv-media (Per-Track Dynamic Chroma + Live PipeWire FFT Visualizer + Clean Seekbar!) */
  /* Logarithmic frequency-domain live FFT snapshots (bass -> mid -> treble), semantically distinct from seek progress */
  const FFT_SNAPS = [
    [62,88,96,78,64,82,90,72,58,76,84,66,54,68,74,56,48,60,52,40,46,38,30,36,28,22,26,18,14,16,11,8],
    [48,72,84,92,76,60,70,80,68,54,62,74,64,50,58,66,52,44,48,38,34,42,32,26,22,28,20,16,14,12,10,8],
    [54,78,66,86,94,72,62,74,82,60,48,64,70,58,46,54,62,48,38,44,36,28,32,24,20,18,22,16,12,14,10,8],
    [70,94,82,68,74,88,76,60,52,66,72,58,46,56,64,50,42,52,44,36,30,38,28,24,18,22,16,14,12,10,8,6],
  ];

  function mediaPoster(o, st) {
    o = Object.assign({ cls: 'sf', trackIdx: null, playing: true, style: '' }, o || {});
    st = st || state;
    const tIdx = o.trackIdx != null ? o.trackIdx : st.track;
    const trk = TRACKS[tIdx] || TRACKS[0];
    const coverWall = WALLS[trk.wallIdx];
    /* PER-TRACK CHROMA: extract THIS album cover's own 6-color palette locally! */
    const localT = tokens(trk.wallIdx, 0, st.pol);
    const localVars = varsStyle(tokenVars(localT, st.pol, st.mat));
    const fft = FFT_SNAPS[tIdx % FFT_SNAPS.length];
    const vizHtml = `<div class="mp-viz" aria-label="Live audio spectrum visualizer">${fft.map(h => `<b class="${h < 20 ? 'low' : ''}" style="height:${o.playing ? h : 10}%"></b>`).join('')}</div>`;
    const seekHtml = `<div class="mp-seek-wrap">
      <div class="mp-seek"><span class="fill" style="width:${trk.pct}%"></span><span class="head" style="left:calc(${trk.pct}% - 1px)"></span></div>
      <div class="wf-times num"><span>${trk.cur}</span><span>${trk.tot}</span></div>
    </div>`;
    const badgeSw = ['sig-vivid', 'sig-soft', 'sig-secondary'].map(k => `<i style="background:${localT[k]}"></i>`).join('');

    return `<div class="${o.cls} media-m1 sg" data-pol="${st.pol}" data-mat="${st.mat}" data-stroke="${st.stroke}" style="${localVars};${o.style}">
      <div class="mp-sleeve" style="background-image:url('${coverWall.path}')">
        <span class="top-tag"><span class="reg sm"></span>${trk.src}</span>
        <span class="chroma-badge" title="Per-track album chroma">${badgeSw}</span>
      </div>
      <div class="mp-body">
        <div class="mp-track ell">${trk.title}</div>
        <div class="mp-artist ell">${trk.artist}</div>
        <div class="mp-album ell">${trk.album}</div>
        <div class="mp-viz-wrap">
          ${vizHtml}
          ${seekHtml}
        </div>
        <div class="mp-actions">
          <div class="mp-trans">
            <button>${icon('prev', 16)}</button>
            <button class="play-main">${icon(o.playing ? 'pause' : 'play', 17)}</button>
            <button>${icon('next', 16)}</button>
          </div>
          <div class="mp-vol-mini">${icon('shuffle', 15)}${icon('list', 15)}</div>
        </div>
      </div>
    </div>`;
  }

  /* ---------------------------------------------------------------- SURFACE 02C: sigv-tray (LOCKED T2 Minimal Horizontal Icon Strip!) */
  function trayPopover(o) {
    o = Object.assign({ cls: 'sf', style: '' }, o || {});
    const active = [['proxy', 'Clash · Rule'], ['vpn', 'Tailscale · HK'], ['gear', 'Fcitx5 · 拼音'], ['sync', 'Syncthing']];
    const quiet = [['note', 'Obsidian'], ['game', 'Steam'], ['clip', 'CopyQ'], ['audio', 'EasyFX']];
    return `<div class="${o.cls} tray-strip" style="${o.style}">
      ${active.map(([ic, t], i) => `<div class="ts-btn active${i === 0 ? ' hover' : ''}" title="${t}">${icon(ic, 16)}</div>`).join('')}
      <span class="ts-div"></span>
      ${quiet.map(([ic, t]) => `<div class="ts-btn" title="${t}">${icon(ic, 16)}</div>`).join('')}
    </div>`;
  }

  /* ---------------------------------------------------------------- SURFACE 03: sigv-launcher (v1.0 Spacious Full-Width Architectural Command Deck!) */
  function launcher(o) {
    o = Object.assign({ mode: 'search', cls: 'sf', style: '' }, o || {});
    const modes = ['Apps', 'Commands', 'Calculator', 'Files'];
    const curM = o.mode === 'cmd' ? 1 : (o.mode === 'calc' ? 2 : (o.mode === 'files' ? 3 : 0));
    const modeHtml = `<div class="lc-modes">${modes.map((m, i) => `<span class="${i === curM ? 'on' : ''}">${m}</span>`).join('')}</div>`;
    const row = (gl, nm, ds, rightHtml, sel, extraCls) => `<div class="lr${sel ? ' sel' : ''}${extraCls ? ' ' + extraCls : ''}">
      <span class="f-dot"></span>
      <span class="ic-tile">${icon(gl, 16)}</span>
      <span class="txt"><span class="nm${extraCls === 'is-cmd' ? ' mono-cmd' : ''}">${nm}</span><span class="ds">${ds}</span></span>
      <span class="meta">${rightHtml}</span>
    </div>`;

    let qText, body, footCount = '5 matches';

    if (o.mode === 'empty') {
      qText = `<span class="caret"></span><span class="ph">Search apps, Niri actions, or = math…</span>`;
      const pins = [
        ['term', 'Ghostty', true], ['globe', 'Zen', false], ['code', 'Helix', false], ['gear', 'Settings', false],
      ];
      body = `<div class="lc-sec-lb"><span>Pinned</span><span>4</span></div>
        <div class="lc-pins">${pins.map(([ic, nm, sel]) => `<div class="lc-pin${sel ? ' sel' : ''}">${icon(ic, 17)}<span class="nm">${nm}</span></div>`).join('')}</div>
        <div class="lc-sec-lb" style="padding-top:4px"><span>Recent</span><span></span></div>
        <div class="lc-list" style="padding-top:2px">
          ${row('folder', 'Yazi', 'Terminal file manager · ~/dev/sigv', '<span class="mt">2m ago</span>', false)}
          ${row('chat', 'Signal', 'Encrypted desktop messenger', '<span class="mt">14m ago</span>', false)}
          ${row('note', 'Obsidian', 'Knowledge vault · Synced', '<span class="mt">1h ago</span>', false)}
        </div>`;
      footCount = 'Pinned + Recent';
    } else if (o.mode === 'cmd') {
      qText = `<span class="pfx">&gt;</span>niri focus<span class="caret"></span>`;
      body = `<div class="lc-list">
        ${row('cmd', 'focus-workspace-down', 'Niri IPC · switch to next workspace', '<span class="kcap">Mod+J</span><span class="act-pri">↵ Run</span>', true, 'is-cmd')}
        ${row('cmd', 'focus-column-left', 'Niri IPC · move focus to left column', '<span class="kcap">Mod+H</span>', false, 'is-cmd')}
        ${row('cmd', 'focus-monitor-next', 'Niri IPC · jump to next display output', '<span class="kcap">Mod+.</span>', false, 'is-cmd')}
        ${row('gear', 'sigv reload', 'Hot-reload dynamic chroma &amp; layer surfaces', '<span class="kcap">Shell</span>', false, 'is-cmd')}
        ${row('sliders', 'sigv settings', 'Open SIGV Studio settings window', '<span class="kcap">App</span>', false, 'is-cmd')}
      </div>`;
      footCount = '5 actions';
    } else if (o.mode === 'calc') {
      qText = `<span class="pfx">=</span><span class="num">1920 * 1080 / 4</span><span class="caret"></span>`;
      body = `<div class="lc-calc">
          <div><div class="res num">518 400</div><div class="sub">Quarter 1080p viewport · Press Enter to copy</div></div>
          <div class="units num">
            <span><em>HEX</em>0x7E900</span>
            <span><em>OCT</em>0o1764400</span>
            <span><em>RATIO</em>25.0% · 16:9</span>
          </div>
        </div>
        <div class="lc-list">
          ${row('calc', '518400', 'Copy plain integer to Wayland clipboard', '<span class="act-pri">↵ Copy</span>', true, 'compact')}
          ${row('calc', '0x7E900', 'Copy hexadecimal literal', '<span class="kcap">Ctrl+2</span>', false, 'compact')}
        </div>`;
      footCount = 'Instant evaluator';
    } else {
      qText = `fi<span class="caret"></span>`;
      body = `<div class="lc-list">
        ${row('globe', '<mark>Fi</mark>refox', 'Web browser · Running on Workspace 02', '<span class="act-sec">Ctrl+↵ Column</span><span class="act-pri">↵ Focus</span>', true)}
        ${row('folder', '<mark>Fi</mark>les', 'System file manager · /home/lain', '<span class="mt">App</span>', false)}
        ${row('term', '<mark>Fi</mark>sh', 'Interactive command shell · /usr/bin/fish', '<span class="mt">CLI</span>', false)}
        ${row('dl', '<mark>Fi</mark>le Roller', 'Archive manager · tar / zstd / zip', '<span class="mt">Utility</span>', false)}
        ${row('gear', 'Con<mark>fi</mark>gure SIGV', 'Open SIGV Studio · Chroma, Controls &amp; Bar', '<span class="mt">Shell</span>', false)}
      </div>`;
      footCount = '5 matches';
    }

    return `<div class="${o.cls} launcher" style="${o.style}">
      <div class="lc-top">
        <div class="lc-pivbar">${modeHtml}<span class="lc-tab-hint">Tab ↹</span></div>
        <div class="lc-head">${icon('search', 19)}<span class="q">${qText}</span></div>
      </div>
      ${body}
      <div class="lc-ft"><span><b>↑↓</b>Select</span><span><b>↵</b>Open</span><span><b>Ctrl+↵</b>New Column</span><span class="sp">${footCount} · <b>Esc</b></span></div>
    </div>`;
  }

  /* ---------------------------------------------------------------- SURFACE 04: sigv-osd (v0.8 Recessed Meter Prism — Exact Twin of C2!) */
  function osd(o) {
    o = Object.assign({ kind: 'vol', value: 72, cls: 'sf', style: '' }, o || {});
    const ticks4 = '<span class="ticks"><i></i><i></i><i></i><i></i></span>';
    const map = {
      vol:  ['vol',  '',     'Speakers', `${o.value}`],
      mute: ['mute', 'mute', 'Speakers', 'MUTED'],
      bri:  ['bri',  'sec',  'Display',  `${o.value}`],
      mic:  ['mic',  '',     'Mic Gain', `${o.value}`],
      peak: ['vol',  'peak', 'Overdrive', `${o.value}`],
      prof: ['perf', 'tog',  'Profile',  'HIGH'],
    };
    const [ic, k, lb, val] = map[o.kind] || map.vol;
    const pct = o.kind === 'mute' ? 100 : (o.kind === 'prof' ? 0 : Math.min(100, Math.max(0, o.value)));
    return `<div class="${o.cls} osd ${k}" style="${o.style}">
      <span class="fill" style="width:${pct}%"></span>
      ${(o.kind === 'mute' || o.kind === 'prof') ? '' : ticks4}
      <span class="l">${icon(ic, 17)}<span class="lb">${lb}</span></span>
      <span class="val num">${val}</span>
    </div>`;
  }

  /* ---------------------------------------------------------------- APPLICATION WINDOW: sigv-settings (v0.9 SIGV STUDIO — TOP PIVOT + LIVE 1:1 STAGE!) */
  const SET_TABS = [
    ['appearance', 'palette',  'Appearance', 'Dynamic 6-color chroma, polarity & material'],
    ['controls',   'sliders',  'Controls',   'Editable modular layout & live 1:1 preview'],
    ['bar',        'barIcon',  'Bar & Tray', 'Edge anchor, Nerd Font emblem, W3 & SNI tray'],
    ['inbox',      'calendar', 'Inbox',      'Weather curve, solar line & expandable calendar'],
    ['media',      'audio',    'Media',      'Per-track album chroma, waveform & meter OSD'],
    ['launcher',   'search',   'Launcher',   'Bento pins, focus inspector & Niri IPC'],
    ['system',     'layers',   'System',     'Niri 26.04 IPC socket & zero-idle telemetry'],
  ];

  function settingsWindow(o, st) {
    o = Object.assign({ cls: '', tab: null, desk: false }, o || {});
    st = st || state;
    const tab = o.tab || st.setTab || 'appearance';
    const w = WALLS[st.wall];
    const T = tokens(st.wall, st.scheme, st.pol);
    const mods = Object.assign({ wifi: true, bt: true, quick4: true, faders: true, perf: true, vpn: false }, st.ctrlMods || {});
    const ticks4 = '<span class="ticks"><i></i><i></i><i></i><i></i></span>';
    const edge = st.edge || 'bottom';

    const pivotHtml = SET_TABS.map(([id, , nm]) => `
      <button class="set-piv${tab === id ? ' on' : ''}" data-set-tab="${id}">${nm}</button>
    `).join('');

    let bodyHtml = '';

    if (tab === 'controls') {
      const modDefs = [
        ['wifi',   'wifi',  'Network · Wi-Fi',     '4-bar signal + SSID',      '2×1 HERO'],
        ['bt',     'bt',    'Bluetooth',           'Connected devices',        '1×1 TILE'],
        ['quick4', 'perf',  'Quick Toggles Row',   'Balanced · Night · Quiet', '4×1 ROW'],
        ['faders', 'vol',   'Meter Faders',        'Speakers + Display 42px',  '2×FULL'],
        ['perf',   'audio', 'Performance Monitor', 'CPU spark + MEM matrix',   '2-TONE'],
        ['vpn',    'vpn',   'Tailscale VPN',       'Exit node quick switch',   '1×1 TILE'],
      ];
      const activeKeys = modDefs.filter(([k]) => mods[k]).map(([k]) => `"${k}"`).join(', ');
      bodyHtml = `<div class="set-studio">
        <div class="set-stage" style="background-image:url('${w.path}')">
          <div style="transform:scale(0.88);transform-origin:center center">${control({ cls: 'sf inline', mode: st.ctrl, respectMods: true }, st)}</div>
          <div class="set-stage-bar">
            <span>LIVE 1:1 SURFACE · 396PX</span>
            <span class="acts">
              <button data-set-preset="default">Default</button>
              <button data-set-preset="minimal">Minimal</button>
              <button data-set-preset="all">All</button>
            </span>
          </div>
        </div>
        <div class="set-pane">
          <div class="set-sec">
            <div class="set-sec-h"><span>Modular Control Blocks (Click switches to edit live preview)</span><span>${Object.values(mods).filter(Boolean).length} / ${modDefs.length} ACTIVE</span></div>
            <div class="mod-grid">
              ${modDefs.map(([k, ic, nm, sub, sz]) => {
                const on = !!mods[k];
                return `<div class="mod-card${on ? ' on' : ' off'}">
                  <div class="r1"><span class="grip">${icon('grip', 13)}</span><span class="mic">${icon(ic, 15)}</span><span class="nm">${nm}</span><button class="sw0${on ? ' on' : ''}" data-set-mod="${k}" aria-label="Toggle ${nm}"></button></div>
                  <div class="r2"><span class="sub">${sub}</span><span class="sz">${sz}</span></div>
                </div>`;
              }).join('')}
            </div>
            <div class="mod-add-bar">${icon('plus', 13)}<span>Add Module — GPU Telemetry · Screen Record · Audio Sink · Caffeine</span></div>
          </div>

          <div class="set-sec">
            <div class="set-sec-h"><span>Architecture &amp; Zero-Idle Budget</span><span>C2 BENTO LOCKED</span></div>
            <div class="sb-grid2">
              <div class="sb-card on">
                <div class="top"><div><div class="t">Layout Grammar</div><div class="d">Architectural Bento or Vertical Faders</div></div><span class="sb-val">${st.ctrl.toUpperCase()}</span></div>
                <div class="seg0">${CTRL_MODES.map(m => `<button data-set-ctrl="${m.id}" class="${st.ctrl === m.id ? 'on' : ''}">${m.id.toUpperCase()}</button>`).join('')}</div>
              </div>
              <div class="sb-card on">
                <div class="top"><div><div class="t">Zero-Poll When Closed</div><div class="d">Halt /proc/stat immediately on unmap</div></div><span class="sw0 on"></span></div>
                <div class="d num" style="font-family:var(--f-mono);font-size:10px;color:var(--v)">IDLE: 0.0% GPU · 0 WAKEUPS/S</div>
              </div>
            </div>
          </div>

          <div class="toml-bar">
            <span><em>controls.toml</em> · <code>modules = [${activeKeys}]</code></span>
            <span style="color:var(--v)">HOT-RELOAD</span>
          </div>
        </div>
      </div>`;
    } else if (tab === 'appearance') {
      const base6 = WALLS.filter(x => x.baseline);
      const palCards = SCHEME_NAMES.map((name, i) => {
        const sc = scheme(st.wall, i), tk = sc[st.pol];
        return `<button class="set-pal${i === st.scheme ? ' on' : ''}" data-set-scheme="${i}">
          <span class="nm">${name}</span>
          <span class="sw-bar">${['sig-vivid','sig-soft','sig-secondary','sig-tertiary'].map(k => `<i style="background:${tk[k]}"></i>`).join('')}</span>
        </button>`;
      }).join('');
      const tokList = [['VIV','sig-vivid'], ['SFT','sig-soft'], ['SEC','sig-secondary'], ['TER','sig-tertiary'], ['BAS','surface-base'], ['ELV','surface-elevated']];
      bodyHtml = `<div class="set-studio">
        <div class="set-stage" style="background-image:url('${w.path}');justify-content:space-between;padding:24px 24px 52px">
          ${notify('build', { cls: 'sf inline-card', countdown: 76 })}
          ${osd({ cls: 'sf inline', kind: 'vol', value: 72 })}
          <div class="stage-tokens">
            <div class="set-sec-h"><span>${w.id} · ${w.label}</span><span class="num">TX ${T.contrast.text}:1 · OKLCH</span></div>
            <div class="stage-sw6">${tokList.map(([lb, k]) => `<div><i style="background:${T[k]}"></i><span>${lb}</span></div>`).join('')}</div>
          </div>
          <div class="set-stage-bar">
            <span>LIVE CHROMA STAGE</span>
            <span class="num">α${(st.mat==='blur'?T['alpha-blur']:T['alpha-matte']).toFixed(2)} · ${st.pol.toUpperCase()} · ${st.mat.toUpperCase()}</span>
          </div>
        </div>
        <div class="set-pane">
          <div class="set-sec">
            <div class="set-sec-h"><span>Wallpaper Source (Click to live-extract 6-color chroma)</span><span>6 BASELINE · 29 IN LIBRARY</span></div>
            <div class="set-wall-grid">
              ${base6.map(bw => {
                const idx = WALLS.indexOf(bw);
                return `<button class="set-wall${idx === st.wall ? ' on' : ''}" data-set-wall="${idx}" style="background-image:url('${bw.thumb}')"><span>${bw.id}</span></button>`;
              }).join('')}
            </div>
          </div>
          <div class="set-sec">
            <div class="set-sec-h"><span>One UI Dynamic Palette Candidates</span><span>5 SCHEMES</span></div>
            <div class="set-pal-grid">${palCards}</div>
          </div>
          <div class="set-sec">
            <div class="set-sec-h"><span>Polarity, Surface Material &amp; Geometry</span><span>0PX ABSOLUTE</span></div>
            <div class="sb-grid2">
              <div class="sb-card on">
                <div class="top"><div><div class="t">Color Polarity</div><div class="d">Obsidian dark or mineral daylight</div></div><span class="sb-val">${st.pol.toUpperCase()}</span></div>
                <div class="seg0"><button data-set-pol="dark" class="${st.pol==='dark'?'on':''}">Dark</button><button data-set-pol="light" class="${st.pol==='light'?'on':''}">Light</button></div>
              </div>
              <div class="sb-card on">
                <div class="top"><div><div class="t">Surface Material</div><div class="d">Niri 26.04 backdrop blur or zero-blur matte</div></div><span class="sb-val">${st.mat==='blur'?'FROSTED':'MATTE'}</span></div>
                <div class="seg0"><button data-set-mat="blur" class="${st.mat==='blur'?'on':''}">Frosted</button><button data-set-mat="matte" class="${st.mat==='matte'?'on':''}">Matte</button></div>
              </div>
              <div class="sb-card${st.stroke==='on'?' on':''}">
                <div class="top"><div><div class="t">Surface Outline</div><div class="d">Tone-matched 1px edge (default) or pure 0px</div></div><span class="sb-val">${st.stroke==='on'?'1PX':'0PX'}</span></div>
                <div class="seg0"><button data-set-stroke="on" class="${st.stroke==='on'?'on':''}">1px</button><button data-set-stroke="off" class="${st.stroke==='off'?'on':''}">0px</button></div>
              </div>
              <div class="sb-card">
                <div class="top"><div><div class="t">Typography Scale</div><div class="d">IBM Plex Sans + Mono tabular-nums</div></div><span class="sb-val num">100%</span></div>
                <div class="seg0"><button class="on">100%</button><button>110%</button></div>
              </div>
            </div>
            <div class="mf" style="margin-top:2px">
              <span class="fill" style="width:65%"></span>${ticks4}
              <span class="l">${icon('layers', 16)}<span class="lb">Compositor Blur Radius</span></span>
              <span class="val num">26px</span>
            </div>
          </div>
        </div>
      </div>`;
    } else if (tab === 'bar') {
      bodyHtml = `<div class="set-bar-studio">
        <div class="set-bar-stage" style="background-image:url('${w.path}')">
          <span class="st-tag">LIVE sigv-bar · ${edge.toUpperCase()} EDGE · ${st.ws.toUpperCase()} · ${st.distro.toUpperCase()}</span>
          ${trayPopover({ style: 'position:absolute;right:196px;bottom:48px' })}
          ${bar({ edge: 'bottom', density: 'media', wsMode: st.ws, distro: st.distro, pol: st.pol, unread: 3 })}
        </div>
        <div class="set-2col">
          <div class="set-sec">
            <div class="set-sec-h"><span>Start Emblem (Symbols Nerd Font + SIGV Vector)</span><span>MONOCHROME</span></div>
            <div class="set-logo-grid">
              ${DISTROS.map(d => `<button class="set-logo${st.distro === d.id ? ' on' : ''}" data-set-distro="${d.id}">${distroMark(d.id, false)}<span>${d.name}<span class="src">${d.source}</span></span></button>`).join('')}
            </div>
            <div class="set-sec-h" style="margin-top:8px"><span>Screen Edge Anchor</span><span>WLR-LAYER-SHELL</span></div>
            <div class="edge-pick">
              <button class="edge-opt${edge==='bottom'?' on':''}" data-set-edge="bottom"><div class="mini-scr bot"><b></b></div><span>Bottom (Primary)</span></button>
              <button class="edge-opt${edge==='top'?' on':''}" data-set-edge="top"><div class="mini-scr top"><b></b></div><span>Top Mirrored</span></button>
              <button class="edge-opt${edge==='left'?' on':''}" data-set-edge="left"><div class="mini-scr lft"><b></b></div><span>Left 48px Rail</span></button>
            </div>
          </div>
          <div class="set-sec">
            <div class="set-sec-h"><span>Workspace Language</span><span>W4 VERNIER LOCKED</span></div>
            <div class="sb-grid2">
              ${WS_MODES.map(m => `<button class="sb-card pick${st.ws===m.id?' on':''}" data-set-ws="${m.id}" style="text-align:left;cursor:pointer">
                <div class="t">${m.studioShort}</div>
                <div class="d">${m.studioDesc}</div>
              </button>`).join('')}
            </div>
            <div class="set-sec-h" style="margin-top:8px"><span>Wayland SNI Tray &amp; IME</span><span>T2 HORIZONTAL STRIP</span></div>
            <div class="set-row"><div class="rl"><div class="rt">Pinned Tray + Fcitx5 IME</div><div class="rd">拼 · Clash · Tailscale · Obsidian + T2 46px strip</div></div><span class="sw0 on"></span></div>
            <div class="set-row"><div class="rl"><div class="rt">Center Media Pill</div><div class="rd">Show active track in center · click opens M1 Poster</div></div><span class="sw0 on"></span></div>
          </div>
        </div>
      </div>`;
    } else if (tab === 'inbox') {
      bodyHtml = `<div class="set-studio">
        <div class="set-stage" style="background-image:url('${w.path}')">
          <div style="transform:scale(${st.cal ? 0.77 : 0.88});transform-origin:center center">${inbox({ cls: 'sf inline', variant: 'A', expanded: !!st.cal }, st)}</div>
          <div class="set-stage-bar">
            <span>LIVE sigv-inbox · ${st.cal ? 'EXPANDED MONTH' : 'COMPACT WEEK'}</span>
            <span class="acts">
              <button data-set-cal="0" class="${!st.cal?'on':''}">Week</button>
              <button data-set-cal="1" class="${st.cal?'on':''}">Month</button>
            </span>
          </div>
        </div>
        <div class="set-pane">
          <div class="set-sec">
            <div class="set-sec-h"><span>Expandable Calendar &amp; Future Extensions</span><span>CLICK WEEK / MONTH LIVE</span></div>
            <div class="sb-grid2">
              <div class="sb-card on">
                <div class="top"><div><div class="t">Default Calendar State</div><div class="d">Start compact or full month grid</div></div><span class="sb-val">${st.cal?'MONTH':'WEEK'}</span></div>
                <div class="seg0"><button data-set-cal="0" class="${!st.cal?'on':''}">Week</button><button data-set-cal="1" class="${st.cal?'on':''}">Month</button></div>
              </div>
              <div class="sb-card on"><div class="top"><div><div class="t">Agenda / CalDAV Slot</div><div class="d">Upcoming day events under grid</div></div><span class="sw0 on"></span></div></div>
              <div class="sb-card"><div class="top"><div><div class="t">Lunar &amp; Holidays</div><div class="d">Compact labels inside month cells</div></div><span class="sw0"></span></div></div>
              <div class="sb-card"><div class="top"><div><div class="t">Focus Pomodoro</div><div class="d">Optional 25m timer bar in slot</div></div><span class="sw0"></span></div></div>
            </div>
          </div>
          <div class="set-sec">
            <div class="set-sec-h"><span>Atmospheric Weather Header</span><span>OPEN-METEO · ZERO TRACKING</span></div>
            <div class="sb-grid2">
              <div class="sb-card on"><div class="top"><div><div class="t">12-Hour Temp Curve</div><div class="d">Stepped hourly bars + peak color</div></div><span class="sw0 on"></span></div></div>
              <div class="sb-card on"><div class="top"><div><div class="t">Solar Daylight Rail</div><div class="d">Sunrise/sunset + sun position mark</div></div><span class="sw0 on"></span></div></div>
              <div class="sb-card">
                <div class="top"><div><div class="t">Temperature Scale</div><div class="d">Auto geolocation · 30m cache</div></div><span class="sb-val">°C</span></div>
                <div class="seg0"><button class="on">°C Metric</button><button>°F Imperial</button></div>
              </div>
              <div class="sb-card">
                <div class="top"><div><div class="t">Quiet Hours DND</div><div class="d">23:00 — 08:00 silent stack</div></div><span class="sw0 on"></span></div>
              </div>
            </div>
            <div class="mf sec" style="margin-top:2px">
              <span class="fill" style="width:52%"></span>${ticks4}
              <span class="l">${icon('calendar', 16)}<span class="lb">Notification Toast Auto-Dismiss</span></span>
              <span class="val num">5.0s</span>
            </div>
          </div>
        </div>
      </div>`;
    } else if (tab === 'media') {
      bodyHtml = `<div class="set-studio">
        <div class="set-stage" style="background-image:url('${w.path}')">
          <div style="transform:scale(0.84);transform-origin:center center">${mediaPoster({ cls: 'sf inline', trackIdx: st.track }, st)}</div>
          <div class="set-stage-bar">
            <span>PER-TRACK ALBUM CHROMA</span>
            <span class="acts">
              ${[0,1,2].map(ti => `<button data-set-track="${ti}" class="${st.track===ti?'on':''}">T0${ti+1}</button>`).join('')}
            </span>
          </div>
        </div>
        <div class="set-pane">
          <div class="set-sec">
            <div class="set-sec-h"><span>M1 Centered Media Poster (MPRIS2)</span><span>INDEPENDENT COVER PALETTE</span></div>
            <div class="sb-grid2">
              <div class="sb-card on"><div class="top"><div><div class="t">Per-Track Album Chroma</div><div class="d">Extract 6 colors locally for M1 &amp; bar pill</div></div><span class="sw0 on"></span></div></div>
              <div class="sb-card on"><div class="top"><div><div class="t">Live PipeWire FFT Visualizer</div><div class="d">Real-time 32-band spectrum above seekbar</div></div><span class="sw0 on"></span></div></div>
            </div>
            <div class="set-row"><div class="rl"><div class="rt">MPRIS2 Source Priority</div><div class="rd">01 Spotify · 02 MPD · 03 Zen Browser</div></div><span class="set-stat">AUTO-SWITCH</span></div>
          </div>
          <div class="set-sec">
            <div class="set-sec-h"><span>Transient Hardware OSD (Unified Meter Prism)</span><span>PURE 3-QUAD</span></div>
            <div style="display:flex;gap:10px;align-items:center;padding:14px;background:var(--zone-deep)">
              ${osd({ cls: 'sf inline', kind: 'vol', value: 72 })}
              ${osd({ cls: 'sf inline', kind: 'bri', value: 45 })}
            </div>
            <div class="sb-grid2">
              <div class="sb-card on">
                <div class="top"><div><div class="t">OSD Anchor Position</div><div class="d">Floating prism above bar center</div></div><span class="sb-val">BOTTOM</span></div>
                <div class="seg0"><button class="on">Bottom</button><button>Top</button><button>Right</button></div>
              </div>
              <div class="sb-card on">
                <div class="top"><div><div class="t">Overdrive Peak Alert</div><div class="d">Switch blade to tertiary above 90%</div></div><span class="sw0 on"></span></div>
              </div>
            </div>
            <div class="mf sec">
              <span class="fill" style="width:46%"></span>${ticks4}
              <span class="l">${icon('vol', 16)}<span class="lb">OSD Auto-Dismiss Timeout</span></span>
              <span class="val num">1.4s</span>
            </div>
          </div>
        </div>
      </div>`;
    } else if (tab === 'launcher') {
      bodyHtml = `<div class="set-studio">
        <div class="set-stage" style="background-image:url('${w.path}')">
          <div style="transform:scale(0.64);transform-origin:center center">${launcher({ cls: 'sf inline', mode: 'search' })}</div>
          <div class="set-stage-bar"><span>LIVE sigv-launcher · 640PX</span><span>TWO-LINE SPACIOUS DECK</span></div>
        </div>
        <div class="set-pane">
          <div class="set-sec">
            <div class="set-sec-h"><span>Command Deck Modules</span><span>INSTANT FUZZY SEARCH</span></div>
            <div class="sb-grid2">
              <div class="sb-card on"><div class="top"><div><div class="t">Empty Bento Quick Pins</div><div class="d">4-pack app grid before typing</div></div><span class="sw0 on"></span></div></div>
              <div class="sb-card on"><div class="top"><div><div class="t">Spacious Two-Line Rows</div><div class="d">34×34 icon tiles + running state</div></div><span class="sw0 on"></span></div></div>
              <div class="sb-card on"><div class="top"><div><div class="t">Niri IPC Actions (&gt;)</div><div class="d">Direct compositor commands + keycaps</div></div><span class="sw0 on"></span></div></div>
              <div class="sb-card on"><div class="top"><div><div class="t">Graticule Calculator (=)</div><div class="d">Inline math + HEX / OCT / Ratio</div></div><span class="sw0 on"></span></div></div>
            </div>
          </div>
          <div class="toml-bar"><span><em>launcher.toml</em> · <code>pins = ["ghostty", "zen", "helix", "sigv-settings"]</code></span></div>
        </div>
      </div>`;
    } else {
      bodyHtml = `<div class="set-2col" style="padding:26px 28px">
        <div class="set-sec">
          <div class="set-sec-h"><span>Zero-Waste Hardware Telemetry</span><span>RUST + WGPU QUAD PIPELINE</span></div>
          <div class="sb-grid2">
            <div class="sb-card on"><div class="d">IDLE GPU LOAD</div><div class="big num">0.0%</div><div class="d">Event-driven damage only</div></div>
            <div class="sb-card on"><div class="d">STATIC WAKEUPS</div><div class="big num">0 / s</div><div class="d">Zero background timers</div></div>
            <div class="sb-card"><div class="d">NIRI PROTOCOL</div><div class="big num">26.04</div><div class="d">ext-background-effect</div></div>
            <div class="sb-card"><div class="d">TEXT CONTRAST</div><div class="big num">${T.contrast.text}:1</div><div class="d">WCAG AAA locked</div></div>
          </div>
        </div>
        <div class="set-sec">
          <div class="set-sec-h"><span>Configuration &amp; Hot-Reload</span><span>~/.CONFIG/SIGV/</span></div>
          <div class="set-row"><div class="rl"><div class="rt">Niri IPC Socket</div><div class="rd">/run/user/1000/niri.wayland-1.sock</div></div><span class="set-stat"><span class="reg sm"></span>CONNECTED</span></div>
          <div class="set-row"><div class="rl"><div class="rt">inotify Live Reload</div><div class="rd">Instant zero-restart config application</div></div><span class="sw0 on"></span></div>
          <div class="set-row"><div class="rl"><div class="rt">Modular Config Files</div><div class="rd">theme.toml · bar.toml · controls.toml · inbox.toml</div></div><span class="set-stat">4 FILES</span></div>
        </div>
      </div>`;
    }

    return `<div class="set-win${o.desk ? ' desk-pos' : ''} ${o.cls}">
      <header class="set-top">
        <div class="set-meta">
          <div class="set-id">${distroMark('sigv', false)}<b>SIGV STUDIO</b><span class="v num">0.1.0 · SETTINGS</span></div>
          <div class="set-top-r">
            <span class="set-stat"><span class="reg sm"></span>NIRI 26.04 · IDLE 0%</span>
            <span class="set-qsw">
              <button data-set-pol="dark" class="${st.pol==='dark'?'on':''}">D</button>
              <button data-set-pol="light" class="${st.pol==='light'?'on':''}">L</button>
            </span>
            <span class="set-qsw">
              <button data-set-mat="blur" class="${st.mat==='blur'?'on':''}">BLUR</button>
              <button data-set-mat="matte" class="${st.mat==='matte'?'on':''}">MATTE</button>
            </span>
          </div>
        </div>
        <nav class="set-pivot">${pivotHtml}</nav>
      </header>
      ${bodyHtml}
    </div>`;
  }

  function bindSettings(root, rerender) {
    root.addEventListener('click', e => {
      const t = e.target.closest('[data-set-tab]');
      if (t) { state.setTab = t.dataset.setTab; saveState(state); rerender(); return; }
      const m = e.target.closest('[data-set-mod]');
      if (m) { state.ctrlMods = Object.assign({ wifi:true, bt:true, quick4:true, faders:true, perf:true, vpn:false }, state.ctrlMods); state.ctrlMods[m.dataset.setMod] = !state.ctrlMods[m.dataset.setMod]; saveState(state); rerender(); return; }
      const pr = e.target.closest('[data-set-preset]');
      if (pr) {
        const k = pr.dataset.setPreset;
        if (k === 'minimal') state.ctrlMods = { wifi:true, bt:false, quick4:true, faders:true, perf:false, vpn:false };
        else if (k === 'all') state.ctrlMods = { wifi:true, bt:true, quick4:true, faders:true, perf:true, vpn:true };
        else state.ctrlMods = { wifi:true, bt:true, quick4:true, faders:true, perf:true, vpn:false };
        saveState(state); rerender(); return;
      }
      const c = e.target.closest('[data-set-ctrl]');
      if (c) { state.ctrl = c.dataset.setCtrl; saveState(state); rerender(); return; }
      const wl = e.target.closest('[data-set-wall]');
      if (wl) { state.wall = +wl.dataset.setWall; saveState(state); rerender(); return; }
      const sc = e.target.closest('[data-set-scheme]');
      if (sc) { state.scheme = +sc.dataset.setScheme; saveState(state); rerender(); return; }
      const p = e.target.closest('[data-set-pol]');
      if (p) { state.pol = p.dataset.setPol; saveState(state); rerender(); return; }
      const mt = e.target.closest('[data-set-mat]');
      if (mt) { state.mat = mt.dataset.setMat; saveState(state); rerender(); return; }
      const sr = e.target.closest('[data-set-stroke]');
      if (sr) { state.stroke = sr.dataset.setStroke; saveState(state); rerender(); return; }
      const dl = e.target.closest('[data-set-distro]');
      if (dl) { state.distro = dl.dataset.setDistro; saveState(state); rerender(); return; }
      const eg = e.target.closest('[data-set-edge]');
      if (eg) { state.edge = eg.dataset.setEdge; saveState(state); rerender(); return; }
      const ws = e.target.closest('[data-set-ws]');
      if (ws) { state.ws = ws.dataset.setWs; saveState(state); rerender(); return; }
      const tr = e.target.closest('[data-set-track]');
      if (tr) { state.track = +tr.dataset.setTrack; saveState(state); rerender(); return; }
      const cl = e.target.closest('[data-set-cal]');
      if (cl) { state.cal = cl.dataset.setCal === '1'; saveState(state); rerender(); }
    });
  }

  function notify(kind, o) {
    o = Object.assign({ cls: 'sf', countdown: 68 }, o || {});
    if (kind === 'build') return `<div class="${o.cls} ntf inline-card"><div class="nh"><span class="reg sm" style="--rc:var(--v)"></span><span class="src">Cargo</span><span>· Now</span><span class="x">${icon('close', 12)}</span></div><div class="nb"><div><div class="tt">Release build finished</div><div class="bd">sigv 0.1.0 compiled in 41.2s</div></div></div><div class="cd"><b style="width:${o.countdown}%"></b></div></div>`;
    if (kind === 'msg') return `<div class="${o.cls} ntf sec inline-card"><div class="nh"><span class="reg sm" style="--rc:var(--sec)"></span><span class="src">Signal</span><span>· 2m</span><span class="x">${icon('close', 12)}</span></div><div class="nb"><div class="th" style="background-image:url('${WALLS[(state.wall+3)%WALLS.length].thumb}')"></div><div style="min-width:0"><div class="tt ell">Mira Okafor</div><div class="bd">Per-track album chroma + waveform feels alive.</div></div></div><div class="cd"><b style="width:${Math.max(15,o.countdown-25)}%"></b></div></div>`;
    if (kind === 'alert') return `<div class="${o.cls} ntf alert inline-card"><div class="nh"><span class="reg sm" style="--rc:var(--ter)"></span><span class="src">Battery Low</span><span>· Now</span><span class="x">${icon('close', 12)}</span></div><div class="nb"><div><div class="tt">8% remaining</div><div class="bd">Switched to power saver. Connect charger soon.</div><div class="inline-act">Suspend now ${icon('arrow', 12)}</div></div></div><div class="cd"><b style="width:100%"></b></div></div>`;
    return `<div class="${o.cls} ntf inline-card"><div class="nh"><span class="reg sm" style="--rc:var(--v)"></span><span class="src">Zen Browser</span><span>· 1m</span><span class="x">${icon('close', 12)}</span></div><div class="nb"><div><div class="tt">Download complete</div><div class="bd">niri-26.04-x86_64.pkg.tar.zst · 14.2 MB</div></div></div><div class="cd"><b style="width:${o.countdown}%"></b></div></div>`;
  }
  function notifyStack() { return `<div class="ntf-stack">${notify('build',{countdown:72})}${notify('msg',{countdown:88})}${notify('alert')}</div>`; }

  /* ---------------------------------------------------------------- Mock Windows & Desktop */
  function terminal(x, y, w, h, st) {
    const W = WALLS[st.wall], T = tokens(st.wall, st.scheme, st.pol), sch = scheme(st.wall, st.scheme);
    return `<div class="win" style="left:${x}px;top:${y}px;width:${w}px;height:${h}px">
      <div class="wh"><span class="tab on">ghostty</span><span>~/dev/sigv</span><span style="margin-left:auto" class="num">fish</span></div>
<div class="term"><span class="b">~/dev/sigv</span> <span class="m">main</span> <span class="g">❯</span> <span class="w">sigv status</span>
<span class="w">sigv</span> <span class="d">0.1.0 · niri 26.04 · eDP-1 1920×1080</span>

 <span class="d">surface        anchor       state</span>
 sigv-bar       bottom       <span class="g">mapped</span>
 sigv-control   bottom-right <span class="${st.scene==='B'?'g':'d'}">${st.scene==='B'?'mapped':'idle'}</span>
 sigv-inbox     bottom-right <span class="${st.scene==='C'?'g':'d'}">${st.scene==='C'?'mapped':'idle'}</span>
 sigv-media     bottom-mid   <span class="${st.scene==='D'?'g':'d'}">${st.scene==='D'?'mapped':'idle'}</span>
 sigv-tray      bottom-right <span class="${st.scene==='E'?'g':'d'}">${st.scene==='E'?'mapped':'idle'}</span>
 sigv-launcher  center       <span class="${st.scene==='F'?'g':'d'}">${st.scene==='F'?'mapped':'idle'}</span>

 <span class="d">chroma</span>  ${W.id} ${W.label.toLowerCase()} · ${sch.key} · ${st.pol}
 <span class="d">idle  </span>  gpu <span class="g">0.0%</span>  wakeups <span class="g">0/s</span>  tx <span class="c">${T.contrast.text}:1</span>

<span class="b">~/dev/sigv</span> <span class="m">main</span> <span class="g">❯</span> <span class="w">cargo build --release</span>
<span class="g">   Compiling</span> sigv-chroma v0.1.0
<span class="g">   Compiling</span> sigv-render v0.1.0
<span class="g">   Compiling</span> sigv v0.1.0
<span class="g">    Finished</span> \`release\` profile in 41.27s

<span class="b">~/dev/sigv</span> <span class="m">main</span> <span class="g">❯</span> <span class="cur"></span></div></div>`;
  }
  function editor(x, y, w, h) {
    const lines = [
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
      '    <span class="cm">/// Stepped sparkline / waveform bar — 1 quad per sample.</span>',
      '<span class="hl">    <span class="k">pub fn</span> <span class="fn">bar</span>(x: <span class="t">f32</span>, y: <span class="t">f32</span>, h: <span class="t">f32</span>, p: &amp;<span class="t">Palette</span>) -&gt; <span class="t">Self</span> {</span>',
      '        <span class="t">Self</span> { rect: [x, y - h, <span class="n">3.0</span>, h], fill: p.vivid }',
      '    }',
      '',
      '    <span class="k">pub fn</span> <span class="fn">reg_mark</span>(x: <span class="t">f32</span>, y: <span class="t">f32</span>, p: &amp;<span class="t">Palette</span>) -&gt; <span class="t">Self</span> {',
      '        <span class="t">Self</span> { rect: [x, y, <span class="n">5.0</span>, <span class="n">5.0</span>], fill: p.vivid }',
      '    }',
      '}',
    ];
    return `<div class="win" style="left:${x}px;top:${y}px;width:${w}px;height:${h}px">
      <div class="wh"><span class="tab on">quad.rs</span><span class="tab">weather.rs</span><span class="tab">media.rs</span><span style="margin-left:auto">helix</span></div>
      <div class="code"><div class="gut">${lines.map((_,i)=>i+1).join('\n')}</div><div class="src">${lines.join('\n')}</div></div>
      <div class="sb"><span>NOR</span><span>quad.rs</span><span class="r num">rust · 15:9</span></div></div>`;
  }

  function desktop(scene, st) {
    const W = WALLS[st.wall];
    let html = `<div class="wallimg" style="background-image:url('${W.path}')"></div>`;
    if (scene === 'H') {
      html += terminal(48, 48, 560, 680, st);
      html += settingsWindow({ desk: true }, st);
    } else {
      html += terminal(48, 48, 596, 680, st);
      html += editor(660, 48, 740, 680);
    }
    html += bar({
      control: scene === 'B', inbox: scene === 'C', media: scene === 'D', tray: scene === 'E', launcher: scene === 'F',
      density: (scene === 'A' || scene === 'D') ? 'media' : 'std',
      wsMode: st.ws, distro: st.distro, pol: st.pol, unread: 3,
    });
    if (scene === 'B') html += control({ mode: st.ctrl }, st);
    if (scene === 'C') html += inbox({}, st);
    if (scene === 'D') html += mediaPoster({ trackIdx: st.track }, st);
    if (scene === 'E') html += trayPopover();
    if (scene === 'F') html += launcher({ mode: 'search', style: 'left:640px;top:210px' });
    if (scene === 'G') { html += osd({ kind: 'vol', value: 72, style: 'position:absolute;left:50%;transform:translateX(-50%);bottom:56px' }); html += notifyStack(); }
    return html;
  }

  /* ---------------------------------------------------------------- Review Topbar */
  const PAGES = [
    ['index.html', '00 INDEX'],
    ['06-neo-metro-lab.html', '★ LAB'],
    ['07-settings-window.html', '★ SETTINGS'],
    ['01-chroma-and-tokens.html', '01 CHROMA'],
    ['02-bar-studies.html', '02 BAR'],
    ['03-surfaces-anatomy.html', '03 SURFACES'],
    ['04-desktop-stills.html', '04 STILLS'],
  ];
  function topbar(current, extra) {
    const opts = WALLS.map((w, i) => `<option value="${i}" ${i === state.wall ? 'selected' : ''}>${w.id} ${w.baseline ? '★ ' : '· '}${w.label}</option>`).join('');
    const distBtns = DISTROS.filter(d => d.topbar).map(d => `<button data-distro="${d.id}" class="${state.distro === d.id ? 'on' : ''}">${d.short}</button>`).join('');
    const ctrlBtns = CTRL_MODES.map(m => `<button data-ctrl="${m.id}" class="${state.ctrl === m.id ? 'on' : ''}">${m.id.toUpperCase()}</button>`).join('');
    const sch = ['VIV', 'ADJ', 'IND', 'OBS', 'CHK'].map((n, i) => `<button data-scheme="${i}" class="${i === state.scheme ? 'on' : ''}">${n}</button>`).join('');
    return `<div class="rv-top">
      <div class="brand">${distroMark(state.distro, false)}SIGV</div>
      ${PAGES.map(([f, n]) => `<a href="${f}" class="${f === current ? 'on' : ''}">${n}</a>`).join('')}
      <div class="sp"></div>
      ${extra || ''}
      <div class="ctl"><label>LOGO</label><span class="btnseg">${distBtns}</span></div>
      <div class="ctl"><label>CTRL</label><span class="btnseg">${ctrlBtns}</span></div>
      <div class="ctl"><select class="rv-sel" data-ctl="wall">${opts}</select></div>
      <div class="ctl"><span class="btnseg">${sch}</span></div>
      <div class="ctl">
        <span class="btnseg"><button data-pol="dark" class="${state.pol === 'dark' ? 'on' : ''}">D</button><button data-pol="light" class="${state.pol === 'light' ? 'on' : ''}">L</button></span>
        <span class="btnseg"><button data-mat="blur" class="${state.mat === 'blur' ? 'on' : ''}">BLUR</button><button data-mat="matte" class="${state.mat === 'matte' ? 'on' : ''}">MATTE</button></span>
        <span class="btnseg"><button data-stroke="on" class="${state.stroke === 'on' ? 'on' : ''}">1PX</button><button data-stroke="off" class="${state.stroke === 'off' ? 'on' : ''}">0PX</button></span>
      </div>
    </div>`;
  }
  function bindTopbar(root, rerender) {
    root.addEventListener('click', e => {
      const b = e.target.closest('button[data-scheme],button[data-pol],button[data-mat],button[data-stroke],button[data-ws],button[data-ctrl],button[data-distro],button[data-track],button[data-grid]');
      if (!b) return;
      if (b.dataset.scheme != null) state.scheme = +b.dataset.scheme;
      if (b.dataset.pol) state.pol = b.dataset.pol;
      if (b.dataset.mat) state.mat = b.dataset.mat;
      if (b.dataset.stroke) state.stroke = b.dataset.stroke;
      if (b.dataset.ws) state.ws = b.dataset.ws;
      if (b.dataset.ctrl) state.ctrl = b.dataset.ctrl;
      if (b.dataset.distro) state.distro = b.dataset.distro;
      if (b.dataset.track != null) state.track = +b.dataset.track;
      if (b.dataset.grid) state.grid = !state.grid;
      saveState(state); rerender();
    });
    root.addEventListener('change', e => {
      if (e.target.dataset.ctl === 'wall') { state.wall = +e.target.value; saveState(state); rerender(); }
    });
  }

  const state = loadState();
  window.SIGV = {
    D, WALLS, SCHEME_NAMES, DISTROS, CTRL_MODES, WS_MODES, TRACKS, SET_TABS, state, saveState, loadState,
    apply, tokens, scheme, icon, distroMark, weatherGlyph, P, workspacesHtml,
    bar, control, inbox, mediaPoster, trayPopover, launcher, osd, notify, notifyStack,
    settingsWindow, bindSettings,
    terminal, editor, desktop, topbar, bindTopbar,
    rgba, contrast, oklch, inkOn, relLum, NOW,
  };
})();
