/* ==========================================================================
   SIGV // v2 Design Lab — Shared Runtime Bridge
   Directly reuses:
     - design/mockups/static/assets/chroma-data.js  (window.SIGV_CHROMA)
     - design/mockups/desktop-sim/assets/chroma-live.js (window.SIGV_CHROMA_LIVE)
     - design/mockups/desktop-sim/assets/motion-engine.js (window.SIGV_MOTION)
   Resolves wallpaper/thumb relative paths for design/v2-lab/ depth, manages
   dual polarity x dual material x 5 chroma schemes, generates the cached
   128x128 R8 mineral grain tile once at boot, and tracks honest Zero-Idle state.
   ========================================================================== */
(function () {
  'use strict';

  const CL = window.SIGV_CHROMA_LIVE;
  const ME = window.SIGV_MOTION;

  if (!CL || !ME) {
    console.error('SIGV v2 Lab requires chroma-data.js, chroma-live.js, and motion-engine.js.');
    return;
  }

  /* ---------------------------------------------------------------- Path Resolution */
  function resolveWallPath(w) {
    if (!w) return '';
    if (w.custom || (w.path && w.path.startsWith('data:'))) return w.path;
    return '../../Wallpapers/' + w.file;
  }

  function resolveThumbPath(w) {
    if (!w) return '';
    if (w.custom || (w.thumb && w.thumb.startsWith('data:'))) return w.thumb;
    const jpgName = w.file.replace(/\.[^.]+$/, '.jpg');
    return '../mockups/static/assets/thumbs/' + jpgName;
  }

  const WALLS = CL.WALLS.map(w => Object.assign({}, w, {
    v2Path: resolveWallPath(w),
    v2Thumb: resolveThumbPath(w),
  }));

  const VALID_TABS = [
    'language', 'lock-fonts', 'click-lab',
    'r2-stage', 'r2-bar', 'r2-lock',
    'r3-dashboard', 'r3-settings', 'r3-launcher', 'r3-parity',
  ];
  const TAB_TO_ROUND = {
    'language': 'r1',
    'lock-fonts': 'r1',
    'click-lab': 'r1',
    'r2-stage': 'r2',
    'r2-bar': 'r2',
    'r2-lock': 'r2',
    'r3-dashboard': 'r3',
    'r3-settings': 'r3',
    'r3-launcher': 'r3',
    'r3-parity': 'r3',
  };

  /* ---------------------------------------------------------------- Query / Hash State */
  function readUrlParams() {
    const params = new URLSearchParams(window.location.search);
    const hash = (window.location.hash || '').replace('#', '').trim();
    return {
      tab: params.get('tab') || hash || 'r3-launcher',
      pol: params.get('pol') || 'dark',
      mat: params.get('mat') || 'blur',
      backdrop: params.get('backdrop') || 'gallery',
      wallId: params.get('wall') || 'W03',
      scheme: Number(params.get('scheme') ?? 0),
      slow: Number(params.get('slow') ?? 1),
      grid: params.get('grid') || 'off',
      rupture: params.get('rupture') || 'on',
      font: params.get('font') || 'editorial-serif',
      barForm: params.get('barForm') || 'A',
      barEdge: params.get('barEdge') || 'bottom',
      lockStage: params.get('lockStage') || '1',
      settingsDomain: params.get('domain') || 'appearance',
      inspector: params.get('inspector') || 'closed',
      lcMode: params.get('lcMode') || 'apps',
      lcQuery: params.get('lcQuery') || '',
    };
  }

  const init = readUrlParams();
  const initialWallIdx = Math.max(0, WALLS.findIndex(w => w.id === init.wallId));
  const initialTab = VALID_TABS.includes(init.tab) ? init.tab : 'r3-launcher';

  const state = {
    tab: initialTab,
    round: TAB_TO_ROUND[initialTab] || 'r3',
    pol: init.pol === 'light' ? 'light' : 'dark',
    mat: init.mat === 'matte' ? 'matte' : 'blur',
    backdrop: init.backdrop === 'wallpaper' ? 'wallpaper' : 'gallery',
    wallIdx: initialWallIdx >= 0 ? initialWallIdx : 2,
    schemeIdx: Number.isFinite(init.scheme) ? Math.max(0, Math.min(4, init.scheme)) : 0,
    slowScale: [1, 2, 4].includes(init.slow) ? init.slow : 1,
    motionPreset: 'expo',
    grid: init.grid === 'on' ? 'on' : 'off',
    rupture: init.rupture === 'minimal' ? 'minimal' : 'on',
    grainLevel: 0.032,
    lockFont: init.font,
    initParams: init,
  };

  const listeners = new Set();

  function emit(reason) {
    for (const fn of listeners) {
      try { fn(state, reason); } catch (err) { console.error(err); }
    }
  }

  function subscribe(fn) {
    listeners.add(fn);
    return () => listeners.delete(fn);
  }

  /* ---------------------------------------------------------------- Cached R8 Mineral Grain Tile */
  function generateGrainTileDataUrl() {
    const size = 128;
    const canvas = document.createElement('canvas');
    canvas.width = size;
    canvas.height = size;
    const ctx = canvas.getContext('2d');
    const img = ctx.createImageData(size, size);
    const d = img.data;
    // Deterministic xorshift32 PRNG for repeatable fine mineral paper grain
    let seed = 0x51672026;
    for (let i = 0; i < d.length; i += 4) {
      seed ^= seed << 13;
      seed ^= seed >>> 17;
      seed ^= seed << 5;
      const v = (seed >>> 24) & 0xff;
      d[i] = v;
      d[i + 1] = v;
      d[i + 2] = v;
      d[i + 3] = 255;
    }
    ctx.putImageData(img, 0, 0);
    return canvas.toDataURL('image/png');
  }

  /* ---------------------------------------------------------------- Zero-Idle Monitor */
  const idleMonitor = ME.createIdleMonitor(status => {
    const chip = document.getElementById('idleChip');
    const txt = document.getElementById('idleText');
    if (!chip || !txt) return;
    chip.classList.toggle('active', !status.idle);
    if (status.idle) {
      txt.innerHTML = 'IDLE · 0.0% GPU<span class="idle-extra"> · 0 WAKE/S</span>';
    } else {
      txt.innerHTML = `ACTIVE · ${status.gpu.toFixed(1)}% GPU<span class="idle-extra"> · ${status.hz}HZ</span>`;
    }
  });

  function pulseMotion(key, durationMs, label) {
    idleMonitor.pulse(key, durationMs, label);
  }

  /* ---------------------------------------------------------------- Apply OKLCH + Motion Tokens */
  function currentWall() {
    return WALLS[state.wallIdx] || WALLS[0];
  }

  function currentScheme() {
    return CL.getScheme(currentWall(), state.schemeIdx);
  }

  function currentTokens() {
    return CL.getTokens(currentWall(), state.schemeIdx, state.pol);
  }

  function applyTheme(reason) {
    const app = document.getElementById('v2App');
    const wallLayer = document.getElementById('v2WallLayer');
    const wall = currentWall();
    const T = currentTokens();

    CL.applyTokensToElement(document.documentElement, T, state.pol, state.mat);

    // Derived v2 translucent accent & ink helpers for wireframes, grids, and pixel clusters
    const r = document.documentElement.style;
    r.setProperty('--v-12', CL.rgba(T['sig-vivid'], 0.12));
    r.setProperty('--v-28', CL.rgba(T['sig-vivid'], 0.28));
    r.setProperty('--v-48', CL.rgba(T['sig-vivid'], 0.48));
    r.setProperty('--tx-08', CL.rgba(T['text-primary'], 0.08));
    r.setProperty('--tx-18', CL.rgba(T['text-primary'], 0.18));
    r.setProperty('--grain-opacity', String(state.pol === 'dark' ? +(state.grainLevel * 0.85).toFixed(4) : state.grainLevel));

    if (app) {
      app.dataset.pol = state.pol;
      app.dataset.mat = state.mat;
      app.dataset.backdrop = state.backdrop;
      app.dataset.grid = state.grid;
      app.dataset.rupture = state.rupture;
    }

    if (wallLayer) {
      wallLayer.style.backgroundImage = `url("${wall.v2Path}")`;
    }

    // Apply motion preset + slow-motion multiplier
    const preset = ME.PRESETS[state.motionPreset] || ME.PRESETS.expo;
    ME.applyMotionVars(app, Object.assign({}, preset, { slowScale: state.slowScale }));

    syncShellControls();
    emit(reason || 'theme');
  }

  /* ---------------------------------------------------------------- Shell UI Sync */
  function syncShellControls() {
    const wall = currentWall();
    const sc = currentScheme();
    const T = currentTokens();

    // Rounds & Tabs
    state.round = TAB_TO_ROUND[state.tab] || 'r2';
    document.querySelectorAll('.tb-round-btn').forEach(btn => {
      btn.classList.toggle('active', btn.dataset.round === state.round);
    });
    document.querySelectorAll('.tb-tab-group').forEach(grp => {
      grp.classList.toggle('active', grp.dataset.roundGroup === state.round);
    });
    document.querySelectorAll('.tb-tab').forEach(btn => {
      const on = btn.dataset.tab === state.tab;
      btn.classList.toggle('active', on);
      btn.setAttribute('aria-selected', on ? 'true' : 'false');
    });
    document.querySelectorAll('.v2-pane').forEach(pane => {
      pane.classList.toggle('active', pane.dataset.pane === state.tab);
    });

    // Polarity & Material toggles
    document.querySelectorAll('[data-set-pol]').forEach(btn => {
      btn.classList.toggle('active', btn.dataset.setPol === state.pol);
    });
    document.querySelectorAll('[data-set-mat]').forEach(btn => {
      btn.classList.toggle('active', btn.dataset.setMat === state.mat);
    });

    // Wallpaper trigger summary
    const wtName = document.getElementById('wallTriggerLabel');
    const wtSwatch = document.getElementById('wallTriggerSwatch');
    if (wtName) wtName.textContent = `${wall.id} · ${sc.name.slice(0, 5)}`;
    if (wtSwatch) wtSwatch.style.background = T['sig-vivid'];

    // Popover scheme buttons
    document.querySelectorAll('[data-set-scheme]').forEach(btn => {
      btn.classList.toggle('active', Number(btn.dataset.setScheme) === state.schemeIdx);
    });

    // Popover 6-color live swatches
    const swHost = document.getElementById('cpSwatches');
    if (swHost) {
      const pairs = [
        ['vivid', T['sig-vivid']],
        ['soft', T['sig-soft']],
        ['sec', T['sig-secondary']],
        ['ter', T['sig-tertiary']],
        ['base', T['surface-base']],
        ['elev', T['surface-elevated']],
      ];
      swHost.innerHTML = pairs.map(([k, hex]) => `
        <div class="cp-swatch" title="${k}: ${hex}">
          <div class="cp-swatch-chip" style="background:${hex}"></div>
          <div class="cp-swatch-name">${k}</div>
        </div>
      `).join('');
    }

    // Active wallpaper highlight in grid
    document.querySelectorAll('.cp-wall-item').forEach(el => {
      el.classList.toggle('active', Number(el.dataset.wallIdx) === state.wallIdx);
    });
  }

  function renderWallpaperGrid() {
    const grid = document.getElementById('cpWallGrid');
    if (!grid) return;
    grid.innerHTML = WALLS.map((w, idx) => {
      const vivid = (w.schemes && w.schemes[0] && w.schemes[0][state.pol])
        ? w.schemes[0][state.pol]['sig-vivid']
        : '#5c95ed';
      const badge = w.custom
        ? '<span class="cp-wall-base-tag">CUSTOM</span>'
        : (w.baseline ? '<span class="cp-wall-base-tag">BASE</span>' : '');
      return `
        <button class="cp-wall-item ${idx === state.wallIdx ? 'active' : ''}" data-wall-idx="${idx}" title="${w.id} · ${w.label} (${w.mood || ''})">
          <div class="cp-wall-thumb" style="background-image:url('${w.v2Thumb}')">${badge}</div>
          <div class="cp-wall-meta">
            <span class="cp-wall-name">${w.id} ${w.label}</span>
            <span class="cp-wall-dot" style="background:${vivid}"></span>
          </div>
        </button>
      `;
    }).join('');
  }

  /* ---------------------------------------------------------------- State Mutators */
  function setTab(tab) {
    if (!VALID_TABS.includes(tab)) return;
    if (state.tab === tab) return;
    state.tab = tab;
    state.round = TAB_TO_ROUND[tab] || 'r2';
    history.replaceState(null, '', '#' + tab);
    pulseMotion('tab-switch', Math.round(160 * state.slowScale), 'TAB');
    syncShellControls();
    emit('tab');
    window.scrollTo({ top: 0, behavior: 'instant' });
  }

  function setRound(round) {
    if (round === 'r1') setTab('language');
    else if (round === 'r2') setTab('r2-stage');
    else if (round === 'r3') setTab('r3-dashboard');
  }

  function setPolarity(pol) {
    state.pol = pol === 'dark' ? 'dark' : 'light';
    pulseMotion('pol', Math.round(180 * state.slowScale), 'CHROMA');
    renderWallpaperGrid();
    applyTheme('polarity');
  }

  function setMaterial(mat) {
    state.mat = mat === 'matte' ? 'matte' : 'blur';
    pulseMotion('mat', Math.round(160 * state.slowScale), 'MATERIAL');
    applyTheme('material');
  }

  function setBackdrop(backdrop) {
    state.backdrop = backdrop === 'wallpaper' ? 'wallpaper' : 'gallery';
    pulseMotion('backdrop', Math.round(200 * state.slowScale), 'BACKDROP');
    applyTheme('backdrop');
  }

  function setWallByIndex(idx) {
    if (idx < 0 || idx >= WALLS.length) return;
    state.wallIdx = idx;
    pulseMotion('wall', Math.round(200 * state.slowScale), 'WALLPAPER');
    applyTheme('wallpaper');
  }

  function setWallById(id) {
    const idx = WALLS.findIndex(w => w.id === id);
    if (idx >= 0) setWallByIndex(idx);
  }

  function setScheme(idx) {
    state.schemeIdx = Math.max(0, Math.min(4, idx));
    pulseMotion('scheme', Math.round(180 * state.slowScale), 'SCHEME');
    applyTheme('scheme');
  }

  function setSlowScale(scale) {
    state.slowScale = [1, 2, 4].includes(scale) ? scale : 1;
    applyTheme('slow');
  }

  function setMotionPreset(presetId) {
    if (!ME.PRESETS[presetId]) return;
    state.motionPreset = presetId;
    applyTheme('motion');
  }

  function setGrid(on) {
    state.grid = on ? 'on' : 'off';
    applyTheme('grid');
  }

  function setRupture(mode) {
    state.rupture = mode === 'minimal' ? 'minimal' : 'on';
    applyTheme('rupture');
  }

  function setGrainLevel(val) {
    state.grainLevel = Math.max(0, Math.min(0.08, Number(val) || 0));
    applyTheme('grain');
  }

  /* ---------------------------------------------------------------- Popover & Events */
  function bindShellEvents() {
    // Grain layer initialization (single static bitmap, zero idle cost)
    const grainEl = document.getElementById('v2GrainLayer');
    if (grainEl) {
      grainEl.style.backgroundImage = `url("${generateGrainTileDataUrl()}")`;
    }

    // Round & Tab navigation
    document.querySelectorAll('.tb-round-btn').forEach(btn => {
      btn.addEventListener('click', () => setRound(btn.dataset.round));
    });
    document.querySelectorAll('.tb-tab').forEach(btn => {
      btn.addEventListener('click', () => setTab(btn.dataset.tab));
    });

    // Polarity & material switches
    document.querySelectorAll('[data-set-pol]').forEach(btn => {
      btn.addEventListener('click', () => setPolarity(btn.dataset.setPol));
    });
    document.querySelectorAll('[data-set-mat]').forEach(btn => {
      btn.addEventListener('click', () => setMaterial(btn.dataset.setMat));
    });

    // Chroma popover toggle
    const trigger = document.getElementById('wallTrigger');
    const pop = document.getElementById('chromaPopover');
    const closeBtn = document.getElementById('cpClose');

    function setPopover(open) {
      if (!pop || !trigger) return;
      pop.classList.toggle('open', open);
      trigger.classList.toggle('open', open);
      pulseMotion('popover', Math.round((open ? 200 : 155) * state.slowScale), 'CHROMA');
    }

    if (trigger) {
      trigger.addEventListener('click', e => {
        e.stopPropagation();
        setPopover(!pop.classList.contains('open'));
      });
    }
    if (closeBtn) {
      closeBtn.addEventListener('click', () => setPopover(false));
    }
    document.addEventListener('click', e => {
      if (pop && pop.classList.contains('open') && !pop.contains(e.target) && !trigger.contains(e.target)) {
        setPopover(false);
      }
    });

    // Scheme selector inside popover
    document.querySelectorAll('[data-set-scheme]').forEach(btn => {
      btn.addEventListener('click', () => setScheme(Number(btn.dataset.setScheme)));
    });

    // Wallpaper selection inside popover
    const wallGrid = document.getElementById('cpWallGrid');
    if (wallGrid) {
      wallGrid.addEventListener('click', e => {
        const item = e.target.closest('.cp-wall-item');
        if (!item) return;
        setWallByIndex(Number(item.dataset.wallIdx));
      });
    }

    // Custom wallpaper upload / drag-and-drop via chroma-live.js
    const dropZone = document.getElementById('cpDropZone');
    const fileInput = document.getElementById('cpFileInput');
    async function handleFile(file) {
      if (!file) return;
      try {
        const entry = await CL.extractFromFile(file);
        entry.v2Path = entry.path;
        entry.v2Thumb = entry.thumb;
        WALLS.unshift(entry);
        state.wallIdx = 0;
        renderWallpaperGrid();
        applyTheme('wallpaper');
      } catch (err) {
        console.error(err);
      }
    }
    if (dropZone && fileInput) {
      dropZone.addEventListener('click', () => fileInput.click());
      fileInput.addEventListener('change', () => {
        if (fileInput.files && fileInput.files[0]) handleFile(fileInput.files[0]);
      });
      dropZone.addEventListener('dragover', e => {
        e.preventDefault();
        dropZone.classList.add('drag');
      });
      dropZone.addEventListener('dragleave', () => dropZone.classList.remove('drag'));
      dropZone.addEventListener('drop', e => {
        e.preventDefault();
        dropZone.classList.remove('drag');
        if (e.dataTransfer && e.dataTransfer.files[0]) handleFile(e.dataTransfer.files[0]);
      });
    }

    // Keyboard shortcuts (1-6 switch workspaces except while inside Two-Stage Lock)
    document.addEventListener('keydown', e => {
      if (e.target && ['INPUT', 'TEXTAREA', 'SELECT'].includes(e.target.tagName)) return;
      if (e.key === 'Escape' && pop && pop.classList.contains('open')) {
        setPopover(false);
        return;
      }
      if (state.tab === 'r2-lock' && !e.altKey) return;
      const keyMap = {
        '1': 'language',
        '2': 'lock-fonts',
        '3': 'click-lab',
        '4': 'r2-stage',
        '5': 'r2-bar',
        '6': 'r2-lock',
        '7': 'r3-dashboard',
        '8': 'r3-settings',
        '9': 'r3-launcher',
        '0': 'r3-parity',
      };
      if (keyMap[e.key]) {
        setTab(keyMap[e.key]);
      }
    });

    renderWallpaperGrid();
    applyTheme('init');

    // Release boot transition lock after the hydrated frame has painted
    const app = document.getElementById('v2App');
    if (app) {
      void app.offsetHeight;
      requestAnimationFrame(() => app.classList.remove('v2-booting'));
    }
  }

  window.SIGV_V2 = {
    WALLS,
    state,
    subscribe,
    currentWall,
    currentScheme,
    currentTokens,
    setTab,
    setRound,
    setPolarity,
    setMaterial,
    setBackdrop,
    setWallByIndex,
    setWallById,
    setScheme,
    setSlowScale,
    setMotionPreset,
    setGrid,
    setRupture,
    setGrainLevel,
    pulseMotion,
    boot: bindShellEvents,
  };
})();
