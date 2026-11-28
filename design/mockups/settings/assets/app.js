/* ==========================================================================
   SIGV // Stage 3 — sigv-settings Main Runtime, OKLCH Live Fine-Tuning,
   Drag Controllers, Ctrl+K Global Search Palette & Automation Hooks
   ========================================================================== */
(function () {
  'use strict';

  const S = window.SIGV_STATE;
  const CL = window.SIGV_CHROMA_LIVE;
  const ME = window.SIGV_MOTION;
  const P = window.SIGV_PAGES;
  const ST = window.SIGV_STAGE;
  const esc = S.escapeHtml;

  const $ = id => document.getElementById(id);

  /* ---------------------------------------------------------------- OKLCH Hue/Chroma Fine-Tuning Solver */
  function clamp(v, lo, hi) { return v < lo ? lo : v > hi ? hi : v; }
  function linToSrgb(c) {
    if (c <= 0) return 0;
    if (c >= 1) return 1;
    return c <= 0.0031308 ? c * 12.92 : 1.055 * Math.pow(c, 1 / 2.4) - 0.055;
  }
  function oklchToLin(L, C, h) {
    const hr = (h * Math.PI) / 180;
    const a = C * Math.cos(hr);
    const b = C * Math.sin(hr);
    const l_ = L + 0.3963377774 * a + 0.2158037573 * b;
    const m_ = L - 0.1055613458 * a - 0.0638541728 * b;
    const s_ = L - 0.0894841775 * a - 1.2914855480 * b;
    const l = l_ * l_ * l_;
    const m = m_ * m_ * m_;
    const s = s_ * s_ * s_;
    return [
      4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
      -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
      -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
    ];
  }
  function lchToHex(L, C, h) {
    let lo = 0, hi = C;
    const inG = lin => lin[0] >= -1e-4 && lin[0] <= 1.0001 && lin[1] >= -1e-4 && lin[1] <= 1.0001 && lin[2] >= -1e-4 && lin[2] <= 1.0001;
    let cUse = C;
    if (!inG(oklchToLin(L, C, h))) {
      for (let i = 0; i < 20; i++) {
        const mid = (lo + hi) * 0.5;
        if (inG(oklchToLin(L, mid, h))) lo = mid;
        else hi = mid;
      }
      cUse = lo;
    }
    const lin = oklchToLin(L, cUse, h);
    const toH = x => Math.round(clamp(linToSrgb(clamp(x, 0, 1)), 0, 1) * 255).toString(16).padStart(2, '0');
    return '#' + toH(lin[0]) + toH(lin[1]) + toH(lin[2]);
  }
  function contrastHex(h1, h2) {
    let a = CL.relLumHex(h1), b = CL.relLumHex(h2);
    if (a < b) { const t = a; a = b; b = t; }
    return (a + 0.05) / (b + 0.05);
  }

  function getCurrentTokens() {
    const ap = S.state.appearance;
    const w = CL.WALLS[ap.wallIdx] || CL.WALLS[0];
    const baseT = CL.getTokens(w, ap.schemeIdx, ap.pol);
    if (ap.hueShift === 0 && Math.abs(ap.chromaCap - 0.20) < 0.001) {
      return baseT;
    }
    const T = Object.assign({}, baseT, { contrast: Object.assign({}, baseT.contrast) });
    const tune = (hex, cScale) => {
      const lch = CL.hexToOklch(hex);
      const nh = (lch.H + ap.hueShift + 360) % 360;
      const nc = Math.min(lch.C, ap.chromaCap * cScale);
      return lchToHex(lch.L, nc, nh);
    };
    T['sig-vivid'] = tune(baseT['sig-vivid'], 1.0);
    T['sig-soft'] = tune(baseT['sig-soft'], 0.32);
    T['sig-secondary'] = tune(baseT['sig-secondary'], 0.85);
    // Keep on-vivid high contrast
    const darkInk = '#090b0d', lightInk = '#ffffff';
    T['on-vivid'] = contrastHex(darkInk, T['sig-vivid']) >= contrastHex(lightInk, T['sig-vivid']) ? darkInk : lightInk;
    T.contrast.vivid = +contrastHex(T['sig-vivid'], T['surface-base']).toFixed(2);
    T.contrast.onVivid = +contrastHex(T['on-vivid'], T['sig-vivid']).toFixed(2);
    return T;
  }

  /* ---------------------------------------------------------------- Theme, Motion & Desktop Sync */
  function applyEnvironment() {
    const stage = $('desktopStage');
    const ap = S.state.appearance;
    const sf = S.state.surfaces;
    const d = S.state.displays;
    const w = CL.WALLS[ap.wallIdx] || CL.WALLS[0];
    const T = getCurrentTokens();

    CL.applyTokensToElement(stage, T, ap.pol, ap.mat);
    document.documentElement.style.setProperty('--blur-r', `${ap.blurRadius}px`);

    // Font family option
    const fontMap = {
      ibm: "'IBM Plex Sans', 'Fira Sans', 'Noto Sans CJK SC', sans-serif",
      fira: "'Fira Sans', 'IBM Plex Sans', 'Noto Sans CJK SC', sans-serif",
      system: "system-ui, 'IBM Plex Sans', 'Noto Sans CJK SC', sans-serif",
    };
    document.documentElement.style.setProperty('--f-sans', fontMap[ap.fontFamily] || fontMap.ibm);

    stage.dataset.pol = ap.pol;
    stage.dataset.mat = ap.mat;
    stage.dataset.stroke = ap.stroke;
    stage.dataset.edge = sf.barEdge;
    stage.dataset.startStyle = sf.barStartStyle;
    stage.dataset.view = S.ui.viewMode;
    stage.dataset.density = ap.density;

    // Wallpaper + simulated display brightness & Night Light
    $('wallBackdrop').style.backgroundImage = `url('${w.path}')`;
    const dimOp = clamp((100 - d.brightness) / 145, 0, 0.52);
    $('deskBrightness').style.opacity = dimOp.toFixed(3);
    const nightEl = $('deskNight');
    nightEl.classList.toggle('on', d.nightLight);
    if (d.nightLight) {
      const warmth = clamp((6500 - d.nightTemp) / 3800, 0.15, 1);
      nightEl.style.background = `rgba(255, 146, 48, ${(warmth * 0.22).toFixed(3)})`;
    }

    // Apply Stage 2 SIGV Expo motion variables (honoring Zero Motion on PowerSave if enabled)
    const effectiveMotion = Object.assign({}, S.state.motion);
    if (S.state.power.profile === 'powersave' && S.state.power.zeroMotionPowerSave) {
      effectiveMotion.enterMs = 0;
      effectiveMotion.exitMs = 0;
      effectiveMotion.bladeMs = 0;
    }
    ME.applyMotionVars(stage, effectiveMotion);
  }

  /* ---------------------------------------------------------------- Toast Feedback */
  function toast(title, sub, warn) {
    const host = $('toastHost');
    if (!host) return;
    const el = document.createElement('div');
    el.className = 'toast-item' + (warn ? ' warn' : '');
    el.innerHTML = `<div class="toast-t">${esc(title)}</div>${sub ? `<div class="toast-s">${esc(sub)}</div>` : ''}`;
    host.appendChild(el);
    setTimeout(() => {
      el.style.opacity = '0';
      el.style.transition = 'opacity 140ms linear';
      setTimeout(() => el.remove(), 160);
    }, 2600);
  }

  /* ---------------------------------------------------------------- Left Architectural Index Rail */
  function renderRail() {
    const nav = $('railNav');
    if (!nav) return;
    nav.innerHTML = S.NAV_GROUPS.map(g => `
      <div class="rail-group">
        <div class="rail-ghead"><span>${g.code} · ${g.label}</span></div>
        ${g.items.map(it => {
          const on = S.ui.page === it.id;
          const mod = S.getPageModCount(it.id) > 0;
          const tel = S.getRailTelemetry(it.id);
          return `
            <button class="rail-item ${on ? 'on' : ''} ${mod ? 'has-mod' : ''}" type="button" data-nav-page="${it.id}">
              <span class="ri-ic">${S.icon(it.ic, 14)}</span>
              <span class="ri-name ell">${esc(it.name)}</span>
              <span class="ri-mod-dot" title="Modified settings"></span>
              <span class="ri-tel ell">${esc(tel)}</span>
            </button>`;
        }).join('')}
      </div>`).join('');

    updateRailHealth();
  }

  function updateRailTelemetryInPlace() {
    document.querySelectorAll('#railNav .rail-item').forEach(btn => {
      const pid = btn.dataset.navPage;
      const isOn = S.ui.page === pid;
      btn.classList.toggle('on', isOn);
      btn.classList.toggle('has-mod', S.getPageModCount(pid) > 0);
      const telEl = btn.querySelector('.ri-tel');
      if (telEl) telEl.textContent = S.getRailTelemetry(pid);
    });
    updateRailHealth();
  }

  function updateRailHealth() {
    const total = S.getTotalModCount();
    const sq = $('railHealthSq');
    const txt = $('railHealthText');
    const r = $('railHealthRight');
    if (sq) sq.className = 'reg sm ' + (total ? 'sec' : '');
    if (txt) txt.textContent = total ? `${total} MODIFIED · HOT-RELOAD` : 'NIRI 26.04 · 6 TOML OK';
    if (r) r.textContent = S.ui.page === 'audio' && !S.state.audio.inMuted ? '10Hz' : '0%';
  }

  /* ---------------------------------------------------------------- Center Header & Pivot Sub-Rail */
  function renderHeaderAndPivot() {
    const pid = S.ui.page;
    const meta = S.PAGE_META[pid];
    $('pageTitle').textContent = meta.title;
    $('pageSubtitle').textContent = meta.sub;

    updateModHeader();

    const rail = $('pivotRail');
    if (!meta.tabs) {
      rail.hidden = true;
      rail.innerHTML = '';
      return;
    }
    rail.hidden = false;
    const activeSub = S.ui.subTab[pid] || meta.tabs[0].id;
    rail.innerHTML = meta.tabs.map(t => `
      <button class="piv-btn ${activeSub === t.id ? 'on' : ''}" type="button" data-sub-tab="${t.id}">
        ${esc(t.label)}
      </button>`).join('') + '<span class="piv-blade" id="pivBlade"></span>';

    syncPivotBlade(false);
  }

  function syncPivotBlade(animate) {
    const rail = $('pivotRail');
    const blade = $('pivBlade');
    if (!rail || !blade || rail.hidden) return;
    const activeBtn = rail.querySelector('.piv-btn.on');
    if (!activeBtn) return;
    if (!animate) blade.style.transition = 'none';
    blade.style.width = `${activeBtn.offsetWidth}px`;
    blade.style.transform = `translate3d(${activeBtn.offsetLeft}px, 0, 0)`;
    if (!animate) {
      blade.getBoundingClientRect();
      blade.style.transition = '';
    }
  }

  function updateModHeader() {
    const cnt = S.getPageModCount(S.ui.page);
    const badge = $('modBadgeBtn');
    const txt = $('modBadgeTxt');
    const rst = $('resetPageBtn');
    if (txt) txt.textContent = `${cnt} MODIFIED`;
    if (badge) badge.classList.toggle('has-mods', cnt > 0);
    if (rst) rst.disabled = cnt === 0;
  }

  /* ---------------------------------------------------------------- Page Content Render & Post-Bind */
  function renderMainPage(animateEnter) {
    const body = $('mainBody');
    body.classList.remove('page-enter');
    body.innerHTML = P.renderPage(S.ui.page);

    if (animateEnter) {
      void body.offsetWidth;
      body.classList.add('page-enter');
    }

    // Post-render bindings for interactive SVG Bezier editor on Motion page
    if (S.ui.page === 'motion') {
      const svg = $('settingsBezSvg');
      if (svg) {
        const m = S.state.motion;
        ME.renderBezierSvg(svg, m.enterBezier, m.exitBezier, S.ui.editCurve);
        ME.bindBezierSvgDrag(svg, () => (S.ui.editCurve === 'exit' ? m.exitBezier : m.enterBezier), () => {
          m.preset = 'custom';
          ME.renderBezierSvg(svg, m.enterBezier, m.exitBezier, S.ui.editCurve);
          // Sync numeric coordinate faders in-place
          const b = S.ui.editCurve === 'exit' ? m.exitBezier : m.enterBezier;
          document.querySelectorAll('[data-bez-idx]').forEach(el => {
            const idx = Number(el.dataset.bezIdx);
            el.querySelector('.mf-fill').style.width = `${(b[idx] * 100).toFixed(0)}%`;
            el.querySelector('.mf-val').textContent = b[idx].toFixed(2);
          });
          document.querySelectorAll('.bez-readout')[0].querySelector('span').textContent = m.enterBezier.map(v => v.toFixed(2)).join(', ');
          document.querySelectorAll('.bez-readout')[1].querySelector('span').textContent = m.exitBezier.map(v => v.toFixed(2)).join(', ');
          onStateChanged({ rerenderPage: false });
        });
      }
    }

    // Bind live multi-monitor drag on Displays page
    if (S.ui.page === 'displays') {
      bindMonitorDrag();
    }

    // Bind live search input on Keybinds tab
    const kbInp = $('kbSearchInp');
    if (kbInp) {
      kbInp.addEventListener('input', () => {
        S.ui.kbSearch = kbInp.value;
        const pos = kbInp.selectionStart;
        renderMainPage(false);
        const again = $('kbSearchInp');
        if (again) { again.focus(); again.setSelectionRange(pos, pos); }
      });
    }
  }

  function onStateChanged(opts) {
    opts = opts || {};
    applyEnvironment();
    updateRailTelemetryInPlace();
    updateModHeader();
    ST.renderDeskBar();
    if (opts.rerenderPage !== false) {
      renderMainPage(false);
    }
    ST.renderInspector();
  }

  /* ---------------------------------------------------------------- Navigation */
  function navigateTo(pageId, subTab, targetId) {
    if (!S.PAGE_META[pageId]) return;
    const prevPage = S.ui.page;
    S.ui.page = pageId;
    S.ui.kbRecordingId = null;

    if (subTab && S.PAGE_META[pageId].tabs) {
      S.ui.subTab[pageId] = subTab;
    }

    // Respect user manual pin; otherwise adopt smart page default inspector state
    if (!S.ui.inspPinned) {
      S.ui.inspMode = S.PAGE_META[pageId].defaultInsp;
    }

    updateRailTelemetryInPlace();
    renderHeaderAndPivot();
    renderMainPage(prevPage !== pageId);
    ST.renderInspector();
    ST.renderDeskBar();

    const sc = $('mainScroll');
    if (sc && !targetId) sc.scrollTop = 0;

    if (targetId) {
      requestAnimationFrame(() => {
        const el = document.getElementById('t-' + targetId);
        if (el) {
          el.scrollIntoView({ behavior: 'smooth', block: 'center' });
          el.classList.remove('search-flash');
          void el.offsetWidth;
          el.classList.add('search-flash');
          setTimeout(() => el.classList.remove('search-flash'), 1700);
        }
      });
    }
  }

  /* ---------------------------------------------------------------- Multi-Monitor Drag & Snap */
  function bindMonitorDrag() {
    const stage = $('topoStage');
    if (!stage) return;
    const SCALE = Number(stage.dataset.scale);
    const OX = Number(stage.dataset.ox);
    const OY = Number(stage.dataset.oy);

    let dragState = null;

    stage.addEventListener('pointerdown', e => {
      const monEl = e.target.closest('.topo-mon');
      if (!monEl) return;
      const idx = Number(monEl.dataset.monIdx);
      const out = S.state.displays.outputs[idx];
      if (!out) return;

      S.ui.selectedDisplayId = out.id;
      dragState = {
        idx,
        monEl,
        startX: e.clientX,
        startY: e.clientY,
        origX: out.x,
        origY: out.y,
        moved: false,
      };
      monEl.setPointerCapture(e.pointerId);
    });

    stage.addEventListener('pointermove', e => {
      if (!dragState) return;
      const dx = e.clientX - dragState.startX;
      const dy = e.clientY - dragState.startY;
      if (Math.abs(dx) > 3 || Math.abs(dy) > 3) dragState.moved = true;
      const out = S.state.displays.outputs[dragState.idx];
      // Snap to 64px logical increments for crisp alignment
      const nx = Math.max(0, Math.round((dragState.origX + dx / SCALE) / 64) * 64);
      const ny = Math.max(0, Math.round((dragState.origY + dy / SCALE) / 64) * 64);
      out.x = nx;
      out.y = ny;
      dragState.monEl.style.left = `${Math.round(OX + nx * SCALE)}px`;
      dragState.monEl.style.top = `${Math.round(OY + ny * SCALE)}px`;
      const bot = dragState.monEl.querySelector('.topo-mon-bot span');
      if (bot) bot.textContent = `${nx},${ny}`;
    });

    stage.addEventListener('pointerup', e => {
      if (!dragState) return;
      try { dragState.monEl.releasePointerCapture(e.pointerId); } catch (_) {}
      dragState = null;
      onStateChanged({ rerenderPage: true });
    });
  }

  /* ---------------------------------------------------------------- Pointer-Drag & Wheel Recessed Faders */
  function bindGlobalInteractions() {
    let activeFader = null;

    function updateFaderFromClientX(el, clientX) {
      const trk = el.querySelector('.mf-track') || el;
      const rect = trk.getBoundingClientRect();
      const min = Number(el.dataset.min);
      const max = Number(el.dataset.max);
      const step = Number(el.dataset.step) || 1;
      const ratio = clamp((clientX - rect.left) / Math.max(1, rect.width), 0, 1);
      let raw = min + ratio * (max - min);
      raw = Math.round(raw / step) * step;
      raw = Number(raw.toFixed(4));
      raw = clamp(raw, min, max);
      applyFaderValue(el, raw);
    }

    function applyFaderValue(el, val) {
      const min = Number(el.dataset.min);
      const max = Number(el.dataset.max);
      const pct = clamp(((val - min) / (max - min)) * 100, 0, 100);

      // Bezier numeric fader special case
      if (el.dataset.bezIdx != null) {
        const idx = Number(el.dataset.bezIdx);
        const target = S.ui.editCurve === 'exit' ? S.state.motion.exitBezier : S.state.motion.enterBezier;
        target[idx] = +val.toFixed(2);
        S.state.motion.preset = 'custom';
        el.querySelector('.mf-fill').style.width = `${pct.toFixed(1)}%`;
        el.querySelector('.mf-val').textContent = target[idx].toFixed(2);
        const svg = $('settingsBezSvg');
        if (svg) ME.renderBezierSvg(svg, S.state.motion.enterBezier, S.state.motion.exitBezier, S.ui.editCurve);
        const ros = document.querySelectorAll('.bez-readout span');
        if (ros[0]) ros[0].textContent = S.state.motion.enterBezier.map(v => v.toFixed(2)).join(', ');
        if (ros[1]) ros[1].textContent = S.state.motion.exitBezier.map(v => v.toFixed(2)).join(', ');
        onStateChanged({ rerenderPage: false });
        return;
      }

      const key = el.dataset.faderKey;
      if (!key) return;
      S.setByPath(S.state, key, val);
      if (key.startsWith('motion.')) S.state.motion.preset = 'custom';

      el.classList.remove('muted');
      const overTh = el.dataset.over !== '' ? Number(el.dataset.over) : null;
      el.classList.toggle('over', overTh != null && val > overTh);
      el.querySelector('.mf-fill').style.width = `${pct.toFixed(1)}%`;

      const fmt = el.dataset.fmt;
      const unit = el.dataset.unit || '';
      const valText = fmt === 'float2' ? (val >= 0 && key === 'input.ptrSpeed' ? '+' : '') + val.toFixed(2)
        : fmt === 'deg' ? (val > 0 ? '+' : '') + val + '°'
        : `${val}${unit}`;
      el.querySelector('.mf-val').textContent = valText;

      // Update modification stripe in place
      const wrap = el.closest('.ctrl-item');
      if (wrap) wrap.classList.toggle('is-mod', S.isKeyMod(key));

      onStateChanged({ rerenderPage: false });
    }

    document.addEventListener('pointerdown', e => {
      // Close any open .sel0 menus when clicking outside
      if (!e.target.closest('.sel0')) {
        document.querySelectorAll('.sel0.open').forEach(x => x.classList.remove('open'));
      }
      if (e.target.closest('[data-fader-mute]')) return;
      const fader = e.target.closest('.mfader');
      if (!fader) return;
      activeFader = fader;
      fader.classList.add('dragging');
      fader.setPointerCapture(e.pointerId);
      updateFaderFromClientX(fader, e.clientX);
    });

    document.addEventListener('pointermove', e => {
      if (!activeFader) return;
      updateFaderFromClientX(activeFader, e.clientX);
    });

    document.addEventListener('pointerup', e => {
      if (!activeFader) return;
      const f = activeFader;
      activeFader = null;
      f.classList.remove('dragging');
      try { f.releasePointerCapture(e.pointerId); } catch (_) {}
      // Refresh hue/chroma swatches after drag finishes on Appearance
      if (S.ui.page === 'appearance' && (f.dataset.faderKey === 'appearance.hueShift' || f.dataset.faderKey === 'appearance.chromaCap')) {
        renderMainPage(false);
      }
    });

    document.addEventListener('wheel', e => {
      const fader = e.target.closest('.mfader');
      if (!fader) return;
      e.preventDefault();
      const min = Number(fader.dataset.min);
      const max = Number(fader.dataset.max);
      const step = Number(fader.dataset.step) || 1;
      const dir = e.deltaY < 0 ? 1 : -1;
      let cur;
      if (fader.dataset.bezIdx != null) {
        const b = S.ui.editCurve === 'exit' ? S.state.motion.exitBezier : S.state.motion.enterBezier;
        cur = b[Number(fader.dataset.bezIdx)];
      } else {
        cur = Number(S.getByPath(S.state, fader.dataset.faderKey));
      }
      const next = clamp(Number((cur + dir * step).toFixed(4)), min, max);
      applyFaderValue(fader, next);
    }, { passive: false });

    // Delegated Click Handler
    document.addEventListener('click', e => {
      const navBtn = e.target.closest('[data-nav-page]');
      if (navBtn) {
        navigateTo(navBtn.dataset.navPage);
        return;
      }

      const subBtn = e.target.closest('[data-sub-tab]');
      if (subBtn) {
        S.ui.subTab[S.ui.page] = subBtn.dataset.subTab;
        document.querySelectorAll('#pivotRail .piv-btn').forEach(b => b.classList.toggle('on', b === subBtn));
        syncPivotBlade(true);
        renderMainPage(true);
        ST.renderInspector();
        return;
      }

      // Single-item ↺ Reset
      const rstKeyBtn = e.target.closest('[data-reset-key]');
      if (rstKeyBtn) {
        const k = rstKeyBtn.dataset.resetKey;
        S.resetKey(k);
        toast('Setting Reset', k);
        onStateChanged({ rerenderPage: true });
        return;
      }

      // 0px Switch (.sw0)
      const swBtn = e.target.closest('[data-sw-key]');
      if (swBtn) {
        const k = swBtn.dataset.swKey;
        const cur = !!S.getByPath(S.state, k);
        S.setByPath(S.state, k, !cur);
        onStateChanged({ rerenderPage: true });
        return;
      }

      // Fader mute icon
      const fmBtn = e.target.closest('[data-fader-mute]');
      if (fmBtn) {
        const k = fmBtn.dataset.faderMute;
        S.setByPath(S.state, k, !S.getByPath(S.state, k));
        onStateChanged({ rerenderPage: true });
        return;
      }

      // Segmented Rail (.seg0)
      const segBtn = e.target.closest('[data-seg-key]');
      if (segBtn) {
        const k = segBtn.dataset.segKey;
        const raw = segBtn.dataset.segVal;
        const val = segBtn.dataset.segNum === '1' ? Number(raw) : raw;
        S.setByPath(S.state, k, val);
        if (k === 'motion.reveal') S.state.motion.preset = 'custom';
        onStateChanged({ rerenderPage: true });
        return;
      }

      // Custom 0px Dropdown Toggle
      const selTog = e.target.closest('[data-sel-toggle]');
      if (selTog) {
        const box = selTog.closest('.sel0');
        const wasOpen = box.classList.contains('open');
        document.querySelectorAll('.sel0.open').forEach(x => x.classList.remove('open'));
        if (!wasOpen) box.classList.add('open');
        return;
      }

      // Custom 0px Dropdown Option
      const selOpt = e.target.closest('[data-sel-key]');
      if (selOpt) {
        const k = selOpt.dataset.selKey;
        const val = selOpt.dataset.selNum === '1' ? Number(selOpt.dataset.selVal) : selOpt.dataset.selVal;
        S.setByPath(S.state, k, val);
        document.querySelectorAll('.sel0.open').forEach(x => x.classList.remove('open'));
        onStateChanged({ rerenderPage: true });
        return;
      }

      // Audio stream sink option
      const stSink = e.target.closest('[data-stream-sink]');
      if (stSink) {
        const idx = Number(stSink.dataset.streamSink);
        S.state.audio.streams[idx].sink = stSink.dataset.sinkVal;
        document.querySelectorAll('.sel0.open').forEach(x => x.classList.remove('open'));
        onStateChanged({ rerenderPage: true });
        return;
      }

      // Wallpaper & Scheme & Filter & Preset clicks
      const wfBtn = e.target.closest('[data-wall-filter]');
      if (wfBtn) { S.ui.wallFilter = wfBtn.dataset.wallFilter; renderMainPage(false); return; }

      const wBtn = e.target.closest('[data-wall-idx]');
      if (wBtn) {
        S.state.appearance.wallIdx = Number(wBtn.dataset.wallIdx);
        onStateChanged({ rerenderPage: true });
        return;
      }

      const scBtn = e.target.closest('[data-scheme-idx]');
      if (scBtn) {
        S.state.appearance.schemeIdx = Number(scBtn.dataset.schemeIdx);
        onStateChanged({ rerenderPage: true });
        return;
      }

      const apPre = e.target.closest('[data-apply-preset]');
      if (apPre) {
        const pr = S.ui.savedPresets.find(x => x.id === apPre.dataset.applyPreset);
        if (pr) {
          S.state.appearance.wallIdx = pr.wallIdx;
          S.state.appearance.schemeIdx = pr.schemeIdx;
          S.state.appearance.hueShift = pr.hueShift;
          S.state.appearance.chromaCap = pr.chromaCap;
          toast('Preset Applied', pr.name);
          onStateChanged({ rerenderPage: true });
        }
        return;
      }

      // Bluetooth controls
      const btCodec = e.target.closest('[data-bt-codec]');
      if (btCodec) {
        const idx = Number(btCodec.dataset.btCodec);
        const c = btCodec.dataset.codecVal;
        S.state.bluetooth.devices[idx].codec = c;
        S.state.bluetooth.devices[idx].profile = c === 'LDAC' ? 'A2DP Sink · 990 kbps' : c === 'AAC' ? 'A2DP Sink · 256 kbps' : 'A2DP Sink · 328 kbps';
        onStateChanged({ rerenderPage: true });
        return;
      }
      const btTog = e.target.closest('[data-bt-toggle]');
      if (btTog) {
        const idx = Number(btTog.dataset.btToggle);
        S.state.bluetooth.devices[idx].connected = !S.state.bluetooth.devices[idx].connected;
        S.ui.selectedBtId = S.state.bluetooth.devices[idx].id;
        onStateChanged({ rerenderPage: true });
        return;
      }
      const btRem = e.target.closest('[data-bt-remove]');
      if (btRem) {
        const idx = Number(btRem.dataset.btRemove);
        const removed = S.state.bluetooth.devices.splice(idx, 1)[0];
        if (removed) S.ui.btNearby.push(Object.assign({}, removed, { connected: false }));
        onStateChanged({ rerenderPage: true });
        return;
      }
      const btPair = e.target.closest('[data-bt-pair]');
      if (btPair) {
        const idx = Number(btPair.dataset.btPair);
        const dev = S.ui.btNearby.splice(idx, 1)[0];
        if (dev) {
          dev.connected = true;
          S.state.bluetooth.devices.push(dev);
          S.ui.selectedBtId = dev.id;
          toast('Bluetooth Paired', dev.name);
          onStateChanged({ rerenderPage: true });
        }
        return;
      }
      const btSel = e.target.closest('[data-bt-select]');
      if (btSel) {
        S.ui.selectedBtId = btSel.dataset.btSelect;
        renderMainPage(false);
        ST.renderInspector();
        return;
      }

      // Control C2 module move
      const modMove = e.target.closest('[data-mod-move]');
      if (modMove) {
        const idx = Number(modMove.dataset.modMove);
        const dir = Number(modMove.dataset.dir);
        const arr = S.state.surfaces.ctrlModules;
        const ni = idx + dir;
        if (ni >= 0 && ni < arr.length) {
          const tmp = arr[idx]; arr[idx] = arr[ni]; arr[ni] = tmp;
          onStateChanged({ rerenderPage: true });
        }
        return;
      }

      // Motion preset & curve selector
      const motPre = e.target.closest('[data-mot-preset]');
      if (motPre) {
        const pr = ME.PRESETS[motPre.dataset.motPreset];
        if (pr) {
          Object.assign(S.state.motion, {
            preset: pr.id,
            enterBezier: pr.enterBezier.slice(),
            exitBezier: pr.exitBezier.slice(),
            enterMs: pr.enterMs,
            exitMs: pr.exitMs,
            shiftPx: pr.shiftPx,
            staggerMs: pr.staggerMs,
            reveal: pr.reveal,
            bladeMs: pr.bladeMs,
            osdInMs: pr.osdInMs,
            osdOutMs: pr.osdOutMs,
            osdTrackMs: pr.osdTrackMs,
          });
          onStateChanged({ rerenderPage: true });
        }
        return;
      }
      const ecBtn = e.target.closest('[data-edit-curve]');
      if (ecBtn) { S.ui.editCurve = ecBtn.dataset.editCurve; renderMainPage(false); return; }

      // Keybind category & record
      const kbCat = e.target.closest('[data-kb-cat]');
      if (kbCat) { S.ui.kbCategory = kbCat.dataset.kbCat; renderMainPage(false); return; }

      const kbRec = e.target.closest('[data-kb-rec]');
      if (kbRec) {
        S.ui.kbRecordingId = S.ui.kbRecordingId === kbRec.dataset.kbRec ? null : kbRec.dataset.kbRec;
        renderMainPage(false);
        return;
      }

      // Inspect file diff from System page
      const inspFile = e.target.closest('[data-inspect-file]');
      if (inspFile) {
        S.ui.inspPinned = true;
        S.ui.inspMode = 'diff';
        navigateTo(inspFile.dataset.inspectFile);
        return;
      }

      // Named Actions (data-act)
      const actBtn = e.target.closest('[data-act]');
      if (actBtn) {
        handleAction(actBtn.dataset.act, actBtn);
      }
    });

    // Text input bindings (Ethernet / Proxy)
    document.addEventListener('input', e => {
      const inp = e.target.closest('[data-inp-key]');
      if (!inp) return;
      S.setByPath(S.state, inp.dataset.inpKey, inp.value);
      const wrap = inp.closest('.ctrl-item');
      if (wrap) wrap.classList.toggle('is-mod', S.isKeyMod(inp.dataset.inpKey));
      onStateChanged({ rerenderPage: false });
    });

    // Header & Inspector controls
    $('modBadgeBtn').addEventListener('click', () => {
      S.ui.inspPinned = true;
      S.ui.inspMode = 'diff';
      ST.renderInspector();
    });

    $('resetPageBtn').addEventListener('click', () => {
      const meta = S.PAGE_META[S.ui.page];
      S.resetPage(S.ui.page);
      toast('Page Reset', `Restored defaults for ${meta.title}`);
      onStateChanged({ rerenderPage: true });
    });

    $('inspModeSeg').addEventListener('click', e => {
      const b = e.target.closest('button[data-insp]');
      if (!b) return;
      S.ui.inspMode = b.dataset.insp;
      S.ui.inspPinned = b.dataset.insp !== 'hide';
      ST.renderInspector();
    });

    $('inspTabs').addEventListener('click', e => {
      const b = e.target.closest('button[data-mode]');
      if (!b) return;
      S.ui.inspMode = b.dataset.mode;
      S.ui.inspPinned = true;
      ST.renderInspector();
    });

    $('inspCloseBtn').addEventListener('click', () => {
      S.ui.inspMode = 'hide';
      S.ui.inspPinned = false;
      ST.renderInspector();
    });

    $('railHealthBtn').addEventListener('click', () => navigateTo('system'));
    $('openSearchBtn').addEventListener('click', openPalette);
  }

  function handleAction(act, btn) {
    switch (act) {
      case 'wifi-scan':
        if (S.ui.wifiScanActive) return;
        S.ui.wifiScanActive = true;
        renderMainPage(false);
        setTimeout(() => {
          S.ui.wifiScanActive = false;
          if (S.ui.page === 'network') renderMainPage(false);
          toast('Wi-Fi Scan Complete', '5 networks visible · Zero-Idle restored');
        }, 1400);
        break;

      case 'wifi-conn': {
        const ssid = btn.dataset.ssid;
        S.state.network.activeSsid = S.state.network.activeSsid === ssid ? '' : ssid;
        const w = S.ui.wifiNetworks.find(x => x.ssid === ssid);
        if (w && S.state.network.activeSsid === ssid) w.saved = true;
        onStateChanged({ rerenderPage: true });
        break;
      }

      case 'wifi-pass': {
        const ssid = btn.dataset.ssid;
        S.ui.wifiShowPass = S.ui.wifiShowPass === ssid ? null : ssid;
        renderMainPage(false);
        break;
      }

      case 'wifi-forget': {
        const ssid = btn.dataset.ssid;
        const w = S.ui.wifiNetworks.find(x => x.ssid === ssid);
        if (w) w.saved = false;
        if (S.state.network.activeSsid === ssid) S.state.network.activeSsid = '';
        onStateChanged({ rerenderPage: true });
        break;
      }

      case 'bt-scan':
        if (S.ui.btScanActive) return;
        S.ui.btScanActive = true;
        renderMainPage(false);
        setTimeout(() => {
          S.ui.btScanActive = false;
          if (S.ui.page === 'bluetooth') renderMainPage(false);
          toast('Bluetooth Discovery Stopped', 'Auto-halted after 2s · Zero-Idle');
        }, 1600);
        break;

      case 'disp-primary': {
        const idx = Number(btn.dataset.idx);
        S.state.displays.outputs.forEach((o, i) => { o.primary = i === idx; });
        onStateChanged({ rerenderPage: true });
        break;
      }

      case 'disp-snap': {
        let curX = 0;
        S.state.displays.outputs.forEach(o => {
          if (!o.enabled) return;
          const [rw, rh] = o.res.split('x').map(Number);
          const rot = o.transform === '90' || o.transform === '270';
          const lw = Math.round((rot ? rh : rw) / o.scale);
          o.x = curX;
          o.y = o.primary ? 0 : 180;
          curX += lw;
        });
        toast('Displays Aligned', 'Snapped edge-to-edge logical coordinates');
        onStateChanged({ rerenderPage: true });
        break;
      }

      case 'disp-id':
        toast('Output Overlay Sent', 'eDP-1 [1] · DP-1 [2] · HDMI-A-1 [3]');
        break;

      case 'kb-resolve': {
        const seen = new Set();
        let n = 1;
        S.state.input.keybinds.forEach(kb => {
          const low = kb.combo.toLowerCase();
          if (seen.has(low)) {
            kb.combo = `Mod+Shift+F${n++}`;
          }
          seen.add(kb.combo.toLowerCase());
        });
        toast('Conflicts Resolved', 'Reassigned duplicate bindings cleanly');
        onStateChanged({ rerenderPage: true });
        break;
      }

      case 'wall-upload':
        $('wallUploadInput').click();
        break;

      case 'save-preset': {
        const ap = S.state.appearance;
        const w = CL.WALLS[ap.wallIdx] || CL.WALLS[0];
        const id = 'sp-' + Date.now();
        const name = `${w.id} ${CL.SCHEME_NAMES[ap.schemeIdx]} ${ap.hueShift >= 0 ? '+' : ''}${ap.hueShift}°`;
        S.ui.savedPresets.push({ id, name, wallIdx: ap.wallIdx, schemeIdx: ap.schemeIdx, hueShift: ap.hueShift, chromaCap: ap.chromaCap });
        toast('OKLCH Preset Saved', name);
        renderMainPage(false);
        break;
      }

      case 'toggle-media-fft':
        S.ui.mediaPreviewPlaying = !S.ui.mediaPreviewPlaying;
        ST.renderInspector();
        break;

      case 'mot-replay-cycle':
        if (S.ui.inspMode === 'hide') { S.ui.inspMode = 'stage'; ST.renderInspector(); }
        ST.triggerMotionReplay(true);
        break;

      case 'mot-toggle-out':
        if (S.ui.inspMode === 'hide') { S.ui.inspMode = 'stage'; ST.renderInspector(); }
        ST.triggerMotionReplay(false);
        break;

      case 'sys-recheck':
        S.ui.diagnosticsStamp = `Verified · ${(0.09 + Math.random() * 0.08).toFixed(2)}ms IPC`;
        toast('Niri 26.04 Audit Passed', 'ext-background-effect-v1 & 8/8 surfaces OK');
        renderMainPage(false);
        break;

      case 'copy-kdl': {
        const ap = S.state.appearance;
        const blurOn = S.state.system.niriBlurMatch && ap.mat === 'blur';
        const txt = `layer-rule {\n    match namespace="^sigv-(bar|control|inbox|media|tray|launcher|osd|notify)$"\n    background-effect { blur ${blurOn}; blur-radius ${blurOn ? ap.blurRadius : 0}; }\n    geometry-corner-radius 0\n}`;
        copyText(txt, 'Niri KDL Snippet Copied');
        break;
      }

      case 'copy-diff': {
        const diff = S.computeConfigDiff(S.ui.page);
        copyText(diff.raw, `Copied ${diff.path}`);
        break;
      }

      case 'export-motion': {
        const obj = ME.buildMotionTokensExport(S.state.motion, S.state.surfaces.barEdge);
        downloadJson('motion-tokens.json', obj);
        toast('Exported motion-tokens.json', 'SIGV Expo v1.0 schema');
        break;
      }

      case 'export-chroma': {
        const ap = S.state.appearance;
        const w = CL.WALLS[ap.wallIdx] || CL.WALLS[0];
        const obj = CL.buildChromaTokensExport(w, ap.schemeIdx, ap.pol, ap.mat);
        downloadJson('chroma-tokens.json', obj);
        toast('Exported chroma-tokens.json', `${w.id} · ${CL.SCHEME_NAMES[ap.schemeIdx]}`);
        break;
      }

      case 'export-bundle': {
        downloadJson('sigv-settings-backup.json', {
          schema: 'sigv.settings-bundle/v1.0',
          exported_at: new Date().toISOString(),
          state: S.state,
        });
        toast('Exported Full Backup', 'sigv-settings-backup.json');
        break;
      }

      case 'factory-reset':
        S.resetAll();
        toast('Factory Reset Complete', 'All 11 domains restored to v1.0 defaults', true);
        onStateChanged({ rerenderPage: true });
        break;
    }
  }

  function copyText(text, label) {
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(text).catch(() => {});
    }
    toast(label, `${text.split('\n').length} lines copied`);
  }

  function downloadJson(filename, obj) {
    try {
      const blob = new Blob([JSON.stringify(obj, null, 2)], { type: 'application/json' });
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = filename;
      document.body.appendChild(a);
      a.click();
      a.remove();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
    } catch (_) {}
  }

  /* ---------------------------------------------------------------- Wallpaper Drag & Upload */
  async function handleWallpaperFile(file) {
    try {
      const entry = await CL.extractFromFile(file);
      CL.WALLS.unshift(entry);
      S.state.appearance.wallIdx = 0;
      S.state.appearance.schemeIdx = 0;
      toast(`Extracted ${entry.id} (${entry.extractMs}ms)`, `WCAG ${entry.schemes[0][S.state.appearance.pol].contrast.text}:1 · OKLCH 6-Color`);
      onStateChanged({ rerenderPage: true });
      return entry;
    } catch (err) {
      toast('Extraction Failed', err.message, true);
      return null;
    }
  }

  function bindWallpaperDrop() {
    const fileInp = $('wallUploadInput');
    fileInp.addEventListener('change', () => {
      if (fileInp.files && fileInp.files[0]) {
        handleWallpaperFile(fileInp.files[0]);
        fileInp.value = '';
      }
    });

    const overlay = $('dropOverlay');
    let depth = 0;
    window.addEventListener('dragenter', e => {
      if (e.dataTransfer && Array.from(e.dataTransfer.types).includes('Files')) {
        depth += 1;
        overlay.classList.add('show');
      }
    });
    window.addEventListener('dragover', e => {
      if (depth > 0) e.preventDefault();
    });
    window.addEventListener('dragleave', () => {
      depth = Math.max(0, depth - 1);
      if (depth === 0) overlay.classList.remove('show');
    });
    window.addEventListener('drop', e => {
      depth = 0;
      overlay.classList.remove('show');
      const f = e.dataTransfer && e.dataTransfer.files && e.dataTransfer.files[0];
      if (f && f.type.startsWith('image/')) {
        e.preventDefault();
        handleWallpaperFile(f);
      }
    });
  }

  /* ---------------------------------------------------------------- Global Ctrl+K Search Palette */
  let palOpen = false;
  let palSel = 0;
  let palMatches = [];

  function openPalette() {
    palOpen = true;
    palSel = 0;
    const bd = $('paletteBackdrop');
    bd.classList.add('open');
    bd.setAttribute('aria-hidden', 'false');
    const inp = $('palInput');
    inp.value = '';
    renderPaletteResults('');
    requestAnimationFrame(() => inp.focus());
  }

  function closePalette() {
    palOpen = false;
    const bd = $('paletteBackdrop');
    bd.classList.remove('open');
    bd.setAttribute('aria-hidden', 'true');
  }

  function renderPaletteResults(query) {
    const q = (query || '').trim().toLowerCase();
    palMatches = S.SEARCH_INDEX.filter(item => {
      if (!q) return true;
      const hay = `${item.title} ${item.desc} ${item.kw} ${item.page} ${item.sub || ''}`.toLowerCase();
      return q.split(/\s+/).every(tok => hay.includes(tok));
    }).slice(0, 14);

    if (palSel >= palMatches.length) palSel = 0;
    $('palCount').textContent = `${palMatches.length} MATCHES`;

    const box = $('palResults');
    if (!palMatches.length) {
      box.innerHTML = `<div class="pal-empty">NO SETTING MATCHES "${esc(query)}"</div>`;
      return;
    }

    const mark = txt => {
      if (!q) return esc(txt);
      const re = new RegExp(`(${q.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')})`, 'ig');
      return esc(txt).replace(re, '<mark>$1</mark>');
    };

    box.innerHTML = palMatches.map((m, idx) => {
      const pathLbl = S.PAGE_META[m.page].title + (m.sub ? ` / ${m.sub}` : '');
      return `
        <button class="pal-row ${idx === palSel ? 'sel' : ''}" type="button" data-pal-idx="${idx}">
          <div class="pal-row-l">
            <div class="pal-row-title">${mark(m.title)}</div>
            <div class="pal-row-desc ell">${esc(m.desc)}</div>
          </div>
          <span class="pal-row-path">${esc(pathLbl)}</span>
        </button>`;
    }).join('');
  }

  function commitPaletteSelection(idx) {
    const item = palMatches[idx];
    if (!item) return;
    closePalette();
    navigateTo(item.page, item.sub || null, item.target);
  }

  function bindPaletteAndShortcuts() {
    $('paletteBackdrop').addEventListener('click', e => {
      if (e.target === $('paletteBackdrop')) closePalette();
      const row = e.target.closest('[data-pal-idx]');
      if (row) commitPaletteSelection(Number(row.dataset.palIdx));
    });

    $('palInput').addEventListener('input', e => {
      palSel = 0;
      renderPaletteResults(e.target.value);
    });

    window.addEventListener('keydown', e => {
      // Live Keybind Recorder Mode
      if (S.ui.kbRecordingId) {
        e.preventDefault();
        if (e.key === 'Escape') {
          S.ui.kbRecordingId = null;
          renderMainPage(false);
          return;
        }
        if (['Shift', 'Control', 'Alt', 'Meta'].includes(e.key)) return;
        const parts = [];
        if (e.metaKey) parts.push('Mod');
        if (e.ctrlKey) parts.push('Ctrl');
        if (e.altKey) parts.push('Alt');
        if (e.shiftKey) parts.push('Shift');
        const mainKey = e.key.length === 1 ? e.key.toUpperCase() : e.key;
        if (!parts.length && mainKey !== 'Print') parts.push('Mod');
        parts.push(mainKey);
        const combo = parts.join('+');
        const kb = S.state.input.keybinds.find(x => x.id === S.ui.kbRecordingId);
        if (kb) kb.combo = combo;
        S.ui.kbRecordingId = null;
        onStateChanged({ rerenderPage: true });
        return;
      }

      // Ctrl+K or '/' opens Global Search Palette
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        if (palOpen) closePalette(); else openPalette();
        return;
      }
      if (!palOpen && e.key === '/' && !['INPUT', 'TEXTAREA'].includes(document.activeElement.tagName)) {
        e.preventDefault();
        openPalette();
        return;
      }

      if (palOpen) {
        if (e.key === 'Escape') { e.preventDefault(); closePalette(); return; }
        if (e.key === 'ArrowDown') {
          e.preventDefault();
          palSel = (palSel + 1) % Math.max(1, palMatches.length);
          renderPaletteResults($('palInput').value);
          return;
        }
        if (e.key === 'ArrowUp') {
          e.preventDefault();
          palSel = (palSel - 1 + Math.max(1, palMatches.length)) % Math.max(1, palMatches.length);
          renderPaletteResults($('palInput').value);
          return;
        }
        if (e.key === 'Enter') {
          e.preventDefault();
          commitPaletteSelection(palSel);
          return;
        }
        return;
      }

      // Convenience inspection shortcuts
      if (e.altKey && e.key.toLowerCase() === 'f') {
        e.preventDefault();
        S.ui.viewMode = S.ui.viewMode === 'windowed' ? 'full' : 'windowed';
        applyEnvironment();
      } else if (e.altKey && e.key.toLowerCase() === 'd') {
        e.preventDefault();
        S.state.appearance.pol = S.state.appearance.pol === 'dark' ? 'light' : 'dark';
        onStateChanged({ rerenderPage: true });
      } else if (e.altKey && e.key.toLowerCase() === 'i') {
        e.preventDefault();
        S.ui.inspMode = S.ui.inspMode === 'hide' ? 'stage' : 'hide';
        S.ui.inspPinned = S.ui.inspMode !== 'hide';
        ST.renderInspector();
      }
    });

    window.addEventListener('resize', () => syncPivotBlade(false));
  }

  /* ---------------------------------------------------------------- Bootstrap */
  function boot() {
    applyEnvironment();
    renderRail();
    renderHeaderAndPivot();
    renderMainPage(false);
    ST.renderDeskBar();
    ST.renderInspector();
    bindGlobalInteractions();
    bindWallpaperDrop();
    bindPaletteAndShortcuts();
  }

  window.SIGV_APP = {
    getCurrentTokens,
    navigateTo,
    openPalette,
    closePalette,
    renderPaletteResults,
    commitPaletteSelection,
    handleWallpaperFile,
    onStateChanged,
    setInspectorMode: mode => { S.ui.inspMode = mode; S.ui.inspPinned = mode !== 'hide'; ST.renderInspector(); },
    setViewMode: mode => { S.ui.viewMode = mode; applyEnvironment(); },
  };

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', boot);
  } else {
    boot();
  }
})();
