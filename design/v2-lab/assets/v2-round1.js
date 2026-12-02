/* ==========================================================================
   SIGV // v2 Design Lab — Round 1 Interactive Modules
   Modules:
     1) Visual Language Specimen (Pixel-Aperture Canvas + OKLCH Readout + 90/10 Grid)
     2) Lock Screen Font Preset Comparison Lab (6 Native Linux Display Candidates)
     3) Button Click Animation Lab (Concepts 1, 2, 3 + Hybrid Composer + 0.25x Slow-Mo)
   Engineering discipline:
     - Zero ambient requestAnimationFrame loops (strictly event-driven, Zero-Idle)
     - Zero border-radius, pure axis-aligned quad animations (WAAPI, zero overshoot)
     - Works identically over file:// and http://
   ========================================================================== */
(function () {
  'use strict';

  const V2 = window.SIGV_V2;
  const CL = window.SIGV_CHROMA_LIVE;
  const ME = window.SIGV_MOTION;

  if (!V2 || !CL || !ME) return;

  /* ========================================================================
     MODULE 01: VISUAL LANGUAGE SPECIMEN & PIXEL-APERTURE CANVAS
     ======================================================================== */
  let bayerEnabled = true;
  let lastWallUrl = '';
  let cachedWallImg = null;

  // Deterministic 0px pixel-cluster fractures breaking out of the main aperture (ref/ Image 2)
  const APERTURE_CLUSTERS = [
    // Right & upper-right stepping fracture clusters
    { x: 214, y: 46, s: 18, mode: 'img' },
    { x: 228, y: 66, s: 14, mode: 'img' },
    { x: 206, y: 74, s: 22, mode: 'img' },
    { x: 236, y: 92, s: 10, mode: 'tint', a: 0.72 },
    { x: 224, y: 112, s: 16, mode: 'img' },
    { x: 242, y: 120, s: 8, mode: 'vivid', a: 0.85 },
    { x: 216, y: 144, s: 18, mode: 'img' },
    { x: 238, y: 152, s: 10, mode: 'tint', a: 0.55 },
    { x: 254, y: 78, s: 6, mode: 'vivid', a: 0.72 },
    { x: 258, y: 104, s: 5, mode: 'vivid', a: 0.55 },
    { x: 248, y: 138, s: 5, mode: 'tint', a: 0.65 },
    { x: 266, y: 94, s: 4, mode: 'vivid', a: 0.45 },
    // Top-edge micro stepping
    { x: 146, y: 24, s: 14, mode: 'img' },
    { x: 168, y: 18, s: 10, mode: 'tint', a: 0.60 },
    { x: 188, y: 26, s: 16, mode: 'img' },
    { x: 204, y: 22, s: 8, mode: 'vivid', a: 0.82 },
    // Lower-left subtle stepped notch
    { x: 26, y: 186, s: 14, mode: 'tint', a: 0.52 },
    { x: 42, y: 218, s: 12, mode: 'img' },
    { x: 64, y: 224, s: 16, mode: 'tint', a: 0.42 },
    { x: 20, y: 206, s: 7, mode: 'vivid', a: 0.64 },
  ];

  // Deterministic interior cutout holes at edges to create stepped mosaic boundary
  const EDGE_NOTCHES = [
    { x: 35, y: 35, s: 16 },
    { x: 51, y: 35, s: 10 },
    { x: 35, y: 51, s: 10 },
    { x: 196, y: 198, s: 18 },
    { x: 182, y: 210, s: 12 },
    { x: 206, y: 180, s: 12 },
    { x: 35, y: 204, s: 14 },
  ];

  function drawApertureCanvas(img) {
    const canvas = document.getElementById('apertureCanvas');
    if (!canvas) return;
    const ctx = canvas.getContext('2d');
    const W = 280;
    const H = 280;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    if (canvas.width !== W * dpr || canvas.height !== H * dpr) {
      canvas.width = W * dpr;
      canvas.height = H * dpr;
    }
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.imageSmoothingEnabled = false;
    ctx.clearRect(0, 0, W, H);

    const T = V2.currentTokens();
    const isMinimal = V2.state.rupture === 'minimal';

    // Helper to draw a cover-fitted crop of the wallpaper into a given axis-aligned rect
    function drawCropRect(dx, dy, dw, dh) {
      if (!img || !img.naturalWidth) {
        ctx.fillStyle = T['sig-soft'];
        ctx.fillRect(dx, dy, dw, dh);
        return;
      }
      const iw = img.naturalWidth;
      const ih = img.naturalHeight;
      const scale = Math.max(W / iw, H / ih);
      const sw = iw * scale;
      const sh = ih * scale;
      const ox = (W - sw) * 0.5;
      const oy = (H - sh) * 0.5;
      ctx.save();
      ctx.beginPath();
      ctx.rect(dx, dy, dw, dh);
      ctx.clip();
      ctx.imageSmoothingEnabled = true;
      ctx.drawImage(img, ox, oy, sw, sh);
      ctx.restore();
    }

    // Core 0px aperture region (maps to the 210x210 inner square at offset 35,35)
    drawCropRect(44, 44, 182, 182);

    if (!isMinimal) {
      // Carve stepped mosaic edge notches to break solid box rigidity
      for (const n of EDGE_NOTCHES) {
        ctx.clearRect(n.x, n.y, n.s, n.s);
      }

      // Emit axis-aligned pixel clusters breaking out across the wireframe boundary
      for (const c of APERTURE_CLUSTERS) {
        if (c.mode === 'img') {
          drawCropRect(c.x, c.y, c.s, c.s);
        } else if (c.mode === 'vivid') {
          ctx.fillStyle = CL.rgba(T['sig-vivid'], c.a || 0.75);
          ctx.fillRect(c.x, c.y, c.s, c.s);
        } else {
          ctx.fillStyle = CL.rgba(T['sig-soft'], c.a || 0.65);
          ctx.fillRect(c.x, c.y, c.s, c.s);
        }
      }

      // Optional crisp 4x4 ordered Bayer halftone step mask on the perimeter
      if (bayerEnabled) {
        const step = 3;
        const bayer4 = [
          [0, 8, 2, 10],
          [12, 4, 14, 6],
          [3, 11, 1, 9],
          [15, 7, 13, 5],
        ];
        ctx.fillStyle = CL.rgba(T['sig-vivid'], 0.22);
        for (let y = 44; y < 226; y += step) {
          for (let x = 156; x < 236; x += step) {
            const ramp = (x - 156) / 80;
            const threshold = (bayer4[((y / step) | 0) & 3][((x / step) | 0) & 3] + 0.5) / 16;
            if (ramp > threshold && x < 226) {
              ctx.fillRect(x, y, step, step);
            }
          }
        }
      }
    }
  }

  function refreshApertureArtwork() {
    const wall = V2.currentWall();
    const url = wall.v2Path;
    if (url === lastWallUrl && cachedWallImg && cachedWallImg.complete) {
      drawApertureCanvas(cachedWallImg);
      return;
    }
    lastWallUrl = url;
    const img = new Image();
    img.onload = () => {
      cachedWallImg = img;
      drawApertureCanvas(img);
    };
    img.onerror = () => {
      cachedWallImg = null;
      drawApertureCanvas(null);
    };
    img.src = url;
  }

  function renderOklchPillar() {
    const host = document.getElementById('oklchPillarGrid');
    const cBadge = document.getElementById('oklchContrastBadge');
    if (!host) return;
    const T = V2.currentTokens();
    const autoInk = hex => (CL.relLumHex(hex) > 0.30 ? '#0c0f14' : '#f7f9fc');
    const items = [
      { key: 'VIVID', hex: T['sig-vivid'], fg: T['on-vivid'] },
      { key: 'SOFT', hex: T['sig-soft'], fg: autoInk(T['sig-soft']) },
      { key: 'SEC', hex: T['sig-secondary'], fg: autoInk(T['sig-secondary']) },
      { key: 'TER', hex: T['sig-tertiary'], fg: autoInk(T['sig-tertiary']) },
      { key: 'BASE', hex: T['surface-base'], fg: T['text-primary'] },
      { key: 'ELEV', hex: T['surface-elevated'], fg: T['text-primary'] },
    ];
    host.innerHTML = items.map(it => {
      const lch = CL.hexToOklch(it.hex);
      return `
        <div class="oklch-cell" style="background:${it.hex};color:${it.fg}">
          <strong>${it.key}</strong>
          <span class="num">${it.hex.toUpperCase()}</span>
          <span class="num" style="opacity:0.82">L${(lch.L * 100).toFixed(0)} H${Math.round(lch.H)}°</span>
        </div>
      `;
    }).join('');
    if (cBadge && T.contrast) {
      cBadge.textContent = `TXT ${T.contrast.text}:1`;
    }

    // Update 90/10 blueprint mini artwork thumbnail
    const bpThumb = document.getElementById('bpThumbImg');
    if (bpThumb) {
      bpThumb.style.backgroundImage = `url("${V2.currentWall().v2Thumb}")`;
    }
  }

  function syncLanguageControls() {
    document.querySelectorAll('[data-set-backdrop]').forEach(b => {
      b.classList.toggle('active', b.dataset.setBackdrop === V2.state.backdrop);
    });
    document.querySelectorAll('[data-set-grid]').forEach(b => {
      b.classList.toggle('active', b.dataset.setGrid === V2.state.grid);
    });
    document.querySelectorAll('[data-set-rupture]').forEach(b => {
      b.classList.toggle('active', b.dataset.setRupture === V2.state.rupture);
    });
    document.querySelectorAll('[data-set-grain]').forEach(b => {
      b.classList.toggle('active', Math.abs(Number(b.dataset.setGrain) - V2.state.grainLevel) < 0.004);
    });
  }

  function initLanguageModule() {
    document.querySelectorAll('[data-set-backdrop]').forEach(btn => {
      btn.addEventListener('click', () => V2.setBackdrop(btn.dataset.setBackdrop));
    });
    document.querySelectorAll('[data-set-grid]').forEach(btn => {
      btn.addEventListener('click', () => V2.setGrid(btn.dataset.setGrid === 'on'));
    });
    document.querySelectorAll('[data-set-rupture]').forEach(btn => {
      btn.addEventListener('click', () => V2.setRupture(btn.dataset.setRupture));
    });
    document.querySelectorAll('[data-set-grain]').forEach(btn => {
      btn.addEventListener('click', () => V2.setGrainLevel(Number(btn.dataset.setGrain)));
    });

    const ditherBtn = document.getElementById('apertureDitherBtn');
    if (ditherBtn) {
      ditherBtn.addEventListener('click', e => {
        e.stopPropagation();
        bayerEnabled = !bayerEnabled;
        ditherBtn.textContent = bayerEnabled ? 'BAYER EDGE · ON' : 'BAYER EDGE · OFF';
        drawApertureCanvas(cachedWallImg);
      });
    }

    const apStage = document.getElementById('apertureStage');
    if (apStage) {
      apStage.addEventListener('click', () => {
        apStage.classList.toggle('snapped');
        V2.pulseMotion('aperture', Math.round(200 * V2.state.slowScale), 'APERTURE');
      });
    }

    // 90/10 Blueprint node hover -> highlight connected 1px vector hairlines in --v
    const nodes = document.querySelectorAll('.bp-node');
    const links = document.querySelectorAll('#bpLinks line');
    nodes.forEach(node => {
      const linkIds = (node.dataset.links || '').split(',').filter(Boolean);
      node.addEventListener('mouseenter', () => {
        links.forEach(l => l.classList.toggle('lit', linkIds.includes(l.id)));
        V2.pulseMotion('bp-link', Math.round(160 * V2.state.slowScale), 'LINK');
      });
      node.addEventListener('mouseleave', () => {
        links.forEach(l => l.classList.remove('lit'));
      });
    });
  }

  /* ========================================================================
     MODULE 02: LOCK SCREEN FONT CANDIDATE COMPARISON LAB
     ======================================================================== */
  const LOCK_FONTS = [
    {
      id: 'editorial-serif',
      idx: '01',
      name: 'Editorial Serif',
      familyLabel: 'Noto Serif Display',
      cssFamily: "'Noto Serif Display', 'Source Serif 4 Display', Georgia, serif",
      defaultWeight: 300,
      tracking: '-0.03em',
      recommended: true,
      vibe: 'REF/ POETIC HIGH-CONTRAST',
      note: 'Razor-thin editorial hairlines echoing ref/ Image 1. Maximum gallery serenity over open wallpapers.',
    },
    {
      id: 'arch-serif',
      idx: '02',
      name: 'Architectural Serif',
      familyLabel: 'Source Serif 4 Display',
      cssFamily: "'Source Serif 4 Display', 'IBM Plex Serif', Georgia, serif",
      defaultWeight: 200,
      tracking: '-0.025em',
      recommended: false,
      vibe: 'HOROLOGICAL SWISS PRINT',
      note: 'Balanced optical display serif with sculptural, highly legible numerals at ExtraLight 200.',
    },
    {
      id: 'swiss-extralight',
      idx: '03',
      name: 'Swiss ExtraLight',
      familyLabel: 'IBM Plex Sans 200',
      cssFamily: "'IBM Plex Sans', 'Inter Display', 'Fira Sans', sans-serif",
      defaultWeight: 200,
      tracking: '-0.04em',
      recommended: false,
      vibe: 'V1.0 LEICA CONTINUITY',
      note: 'Direct lineage from SIGV v1.0. Neutral, architectural, uncompromisingly clean across all densities.',
    },
    {
      id: 'industrial-cond',
      idx: '04',
      name: 'Industrial Condensed',
      familyLabel: 'IBM Plex Sans Condensed',
      cssFamily: "'IBM Plex Sans Condensed', 'Fira Sans Compressed', sans-serif",
      defaultWeight: 200,
      tracking: '-0.015em',
      recommended: false,
      vibe: 'MONUMENTAL POSTER',
      note: 'Tall vertical posture maximizes presence in the upper-middle third while conserving horizontal breathing room.',
    },
    {
      id: 'precision-mono',
      idx: '05',
      name: 'Precision Mono',
      familyLabel: 'IBM Plex Mono',
      cssFamily: "'IBM Plex Mono', 'Iosevka', 'Fira Code', monospace",
      defaultWeight: 200,
      tracking: '-0.03em',
      recommended: false,
      vibe: 'CHRONOMETER TELEMETRY',
      note: 'Absolute fixed-pitch cell alignment. Every digit tick feels like a calibrated laboratory instrument.',
    },
    {
      id: 'geometric-tech',
      idx: '06',
      name: 'Geometric Neo-Tech',
      familyLabel: 'Oxanium',
      cssFamily: "'Oxanium', 'Space Grotesk', 'IBM Plex Sans', sans-serif",
      defaultWeight: 200,
      tracking: '0.02em',
      recommended: false,
      vibe: '0PX DIGITAL APERTURE',
      note: 'Squared geometric counters echo the 0px pixel-cluster grammar without falling into cliché sci-fi tropes.',
    },
  ];

  window.SIGV_V2_FONTS = LOCK_FONTS;

  const lockState = {
    fontId: LOCK_FONTS.some(f => f.id === V2.state.lockFont) ? V2.state.lockFont : 'editorial-serif',
    layout: 'inline',     // inline | stacked | seconds
    weight: 'auto',       // auto | 200 | 300 | 400
    tone: 'auto',         // auto | vivid | dual
    widgets: false,
    veil: true,
    paperMode: false,
    timeSample: '09:42',  // 09:42 | 21:48 | 11:11 | 00:08 | live
    pinned: new Set(['editorial-serif', 'swiss-extralight']),
  };

  function getLockTimeParts() {
    if (lockState.timeSample === 'live') {
      const now = new Date();
      return {
        hh: String(now.getHours()).padStart(2, '0'),
        mm: String(now.getMinutes()).padStart(2, '0'),
        ss: String(now.getSeconds()).padStart(2, '0'),
      };
    }
    const [hh, mm] = lockState.timeSample.split(':');
    return { hh: hh || '09', mm: mm || '42', ss: '18' };
  }

  function currentLockFont() {
    return LOCK_FONTS.find(f => f.id === lockState.fontId) || LOCK_FONTS[0];
  }

  function effectiveWeight(fontObj) {
    if (lockState.weight === 'auto') return fontObj.defaultWeight;
    return Number(lockState.weight) || fontObj.defaultWeight;
  }

  function renderLockStage() {
    const canvas = document.getElementById('lockCanvas');
    const clockEl = document.getElementById('lockClockNum');
    const specEl = document.getElementById('lockActiveSpec');
    const microArt = document.getElementById('lockMicroArt');
    if (!canvas || !clockEl) return;

    const wall = V2.currentWall();
    const font = currentLockFont();
    const wt = effectiveWeight(font);
    const { hh, mm, ss } = getLockTimeParts();

    // Auto optical polarity over wallpaper luminance (Snow Glare lum=0.416 -> dark ink; Ember lum=0.039 -> light ink)
    const ink = lockState.paperMode
      ? (V2.state.pol === 'dark' ? 'light' : 'dark')
      : (wall.meanY > 0.30 ? 'dark' : 'light');

    canvas.dataset.ink = ink;
    canvas.classList.toggle('paper-mode', lockState.paperMode);
    canvas.classList.toggle('show-widgets', lockState.widgets);
    canvas.classList.toggle('no-veil', !lockState.veil);
    canvas.style.backgroundImage = lockState.paperMode ? 'none' : `url("${wall.v2Path}")`;

    if (microArt) {
      microArt.style.backgroundImage = `url("${wall.v2Thumb}")`;
    }

    clockEl.style.fontFamily = font.cssFamily;
    clockEl.style.fontWeight = String(wt);
    clockEl.style.letterSpacing = font.tracking;
    clockEl.className = `lock-clock-num layout-${lockState.layout}` +
      (lockState.tone === 'vivid' ? ' tone-vivid' : '') +
      (lockState.tone === 'dual' ? ' tone-dual' : '');

    if (lockState.layout === 'stacked') {
      clockEl.innerHTML = `<span class="clk-hr">${hh}</span><span class="clk-min">${mm}</span>`;
    } else if (lockState.layout === 'seconds') {
      clockEl.innerHTML = `<span class="clk-hr">${hh}</span><span class="lock-colon">:</span><span class="clk-min">${mm}</span><span class="lock-sec-part">${ss}</span>`;
    } else {
      clockEl.innerHTML = `<span class="clk-hr">${hh}</span><span class="lock-colon">:</span><span class="clk-min">${mm}</span>`;
    }

    if (specEl) {
      specEl.innerHTML = `
        <span>ACTIVE PRESET</span>
        <b>${font.idx} · ${font.name.toUpperCase()}</b>
        <span>${font.familyLabel}</span>
        <span class="num">W${wt} · ${font.tracking}</span>
        <span>${wall.id} ${wall.label} (Y=${wall.meanY})</span>
      `;
    }

    // Sync lock control segments
    document.querySelectorAll('[data-lock-layout]').forEach(b => b.classList.toggle('active', b.dataset.lockLayout === lockState.layout));
    document.querySelectorAll('[data-lock-weight]').forEach(b => b.classList.toggle('active', b.dataset.lockWeight === lockState.weight));
    document.querySelectorAll('[data-lock-tone]').forEach(b => b.classList.toggle('active', b.dataset.lockTone === lockState.tone));
    document.querySelectorAll('[data-lock-widgets]').forEach(b => b.classList.toggle('active', (b.dataset.lockWidgets === 'on') === lockState.widgets));
    document.querySelectorAll('[data-lock-veil]').forEach(b => b.classList.toggle('active', (b.dataset.lockVeil === 'auto') === lockState.veil));
    document.querySelectorAll('[data-lock-time]').forEach(b => b.classList.toggle('active', b.dataset.lockTime === lockState.timeSample));
    document.querySelectorAll('[data-lock-wall]').forEach(b => {
      const target = b.dataset.lockWall;
      const isActive = target === 'PAPER' ? lockState.paperMode : (!lockState.paperMode && wall.id === target);
      b.classList.toggle('active', isActive);
    });
  }

  function renderFontMatrix() {
    const host = document.getElementById('fontMatrix');
    if (!host) return;
    const wall = V2.currentWall();
    const { hh, mm } = getLockTimeParts();
    const ink = lockState.paperMode
      ? (V2.state.pol === 'dark' ? 'light' : 'dark')
      : (wall.meanY > 0.30 ? 'dark' : 'light');

    host.innerHTML = LOCK_FONTS.map(f => {
      const active = f.id === lockState.fontId;
      const pinned = lockState.pinned.has(f.id);
      const wt = effectiveWeight(f);
      const bgStyle = lockState.paperMode ? '' : `background-image:url('${wall.v2Thumb}')`;
      return `
        <article class="font-card v2-surf ${active ? 'active' : ''}" data-font-id="${f.id}">
          <div class="fc-head">
            <div class="fc-title-wrap">
              <span class="fc-idx">${f.idx}</span>
              <span class="fc-name">${f.name}</span>
              ${f.recommended ? '<span class="fc-rec-tag">REC</span>' : ''}
            </div>
            <button class="fc-pin-btn ${pinned ? 'pinned' : ''}" data-pin-font="${f.id}" title="Shortlist candidate">
              <span class="reg-sq sm" style="--rc:${pinned ? 'var(--v)' : 'var(--hair)'}"></span>
              ${pinned ? 'PINNED' : 'PIN'}
            </button>
          </div>
          <div class="fc-preview ${lockState.paperMode ? 'paper-mode' : ''} ${lockState.veil ? '' : 'no-veil'}" data-ink="${ink}" style="${bgStyle}">
            <div class="fc-clock ${lockState.tone === 'vivid' ? 'tone-vivid' : ''}" style="font-family:${f.cssFamily};font-weight:${wt};letter-spacing:${f.tracking}">
              ${hh}<span class="lock-colon">:</span><span style="${lockState.tone === 'dual' ? 'color:var(--v)' : ''}">${mm}</span>
            </div>
            <div class="fc-date">TUE · 01 DEC 2026</div>
          </div>
          <div class="fc-body">
            <div class="fc-digits" style="font-family:${f.cssFamily};font-weight:${Math.max(300, wt)}">0 1 2 3 4 5 6 7 8 9 :</div>
            <div class="fc-meta">
              <span>${f.familyLabel}</span>
              <span>${f.vibe}</span>
            </div>
            <p class="fc-note">${f.note}</p>
          </div>
        </article>
      `;
    }).join('');
  }

  function initLockFontsModule() {
    document.querySelectorAll('[data-lock-layout]').forEach(b => {
      b.addEventListener('click', () => {
        lockState.layout = b.dataset.lockLayout;
        renderLockStage();
      });
    });
    document.querySelectorAll('[data-lock-weight]').forEach(b => {
      b.addEventListener('click', () => {
        lockState.weight = b.dataset.lockWeight;
        renderLockStage();
        renderFontMatrix();
      });
    });
    document.querySelectorAll('[data-lock-tone]').forEach(b => {
      b.addEventListener('click', () => {
        lockState.tone = b.dataset.lockTone;
        renderLockStage();
        renderFontMatrix();
      });
    });
    document.querySelectorAll('[data-lock-widgets]').forEach(b => {
      b.addEventListener('click', () => {
        lockState.widgets = b.dataset.lockWidgets === 'on';
        V2.pulseMotion('lock-w', Math.round(180 * V2.state.slowScale), 'WIDGETS');
        renderLockStage();
      });
    });
    document.querySelectorAll('[data-lock-veil]').forEach(b => {
      b.addEventListener('click', () => {
        lockState.veil = b.dataset.lockVeil === 'auto';
        renderLockStage();
        renderFontMatrix();
      });
    });
    document.querySelectorAll('[data-lock-time]').forEach(b => {
      b.addEventListener('click', () => {
        lockState.timeSample = b.dataset.lockTime;
        renderLockStage();
        renderFontMatrix();
      });
    });
    document.querySelectorAll('[data-lock-wall]').forEach(b => {
      b.addEventListener('click', () => {
        const target = b.dataset.lockWall;
        if (target === 'PAPER') {
          lockState.paperMode = true;
          renderLockStage();
          renderFontMatrix();
        } else {
          lockState.paperMode = false;
          V2.setWallById(target);
        }
      });
    });

    const prevBtn = document.getElementById('lockPrevFont');
    const nextBtn = document.getElementById('lockNextFont');
    function stepFont(delta) {
      const idx = LOCK_FONTS.findIndex(f => f.id === lockState.fontId);
      const next = (idx + delta + LOCK_FONTS.length) % LOCK_FONTS.length;
      lockState.fontId = LOCK_FONTS[next].id;
      V2.pulseMotion('lock-font', Math.round(160 * V2.state.slowScale), 'FONT');
      renderLockStage();
      renderFontMatrix();
    }
    if (prevBtn) prevBtn.addEventListener('click', () => stepFont(-1));
    if (nextBtn) nextBtn.addEventListener('click', () => stepFont(1));

    const matrix = document.getElementById('fontMatrix');
    if (matrix) {
      matrix.addEventListener('click', e => {
        const pinBtn = e.target.closest('[data-pin-font]');
        if (pinBtn) {
          e.stopPropagation();
          const fid = pinBtn.dataset.pinFont;
          if (lockState.pinned.has(fid)) lockState.pinned.delete(fid);
          else lockState.pinned.add(fid);
          renderFontMatrix();
          return;
        }
        const card = e.target.closest('.font-card');
        if (!card) return;
        lockState.fontId = card.dataset.fontId;
        V2.pulseMotion('lock-font', Math.round(160 * V2.state.slowScale), 'FONT');
        renderLockStage();
        renderFontMatrix();
      });
    }

    document.addEventListener('keydown', e => {
      if (V2.state.tab !== 'lock-fonts') return;
      if (e.key === '[') stepFont(-1);
      if (e.key === ']') stepFont(1);
    });
  }

  /* ========================================================================
     MODULE 03: BUTTON CLICK ANIMATION LAB (CONCEPTS 1, 2, 3 + HYBRID)
     ======================================================================== */
  const ICON_SVGS = {
    wifi: '<svg class="ic" width="16" height="16" viewBox="0 0 16 16"><path d="M2 6.5L8 2.5L14 6.5"/><path d="M4.5 9.5L8 7L11.5 9.5"/><rect class="f" x="7" y="11.5" width="2" height="2"/></svg>',
    prev: '<svg class="ic" width="12" height="12" viewBox="0 0 12 12"><path d="M2.5 2.5V9.5"/><path d="M9.5 2.5L4.5 6L9.5 9.5V2.5Z"/></svg>',
    play: '<svg class="ic" width="12" height="12" viewBox="0 0 12 12"><path d="M3.5 2.2L9.8 6L3.5 9.8V2.2Z"/></svg>',
    next: '<svg class="ic" width="12" height="12" viewBox="0 0 12 12"><path d="M9.5 2.5V9.5"/><path d="M2.5 2.5L7.5 6L2.5 9.5V2.5Z"/></svg>',
    apply: '<svg class="ic" width="13" height="13" viewBox="0 0 13 13"><path d="M2 6.8L5.2 10L11 3.2"/></svg>',
  };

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

  function updateClickTelemetry(info) {
    const set = (id, val) => {
      const el = document.getElementById(id);
      if (el) el.textContent = val;
    };
    set('ctConcept', info.concept);
    set('ctArch', info.archetype);
    set('ctCoord', `(${info.x}px, ${info.y}px)`);
    set('ctQuads', info.quads);
    set('ctDur', `${info.durMs}ms (${(1 / V2.state.slowScale).toFixed(2).replace(/\.00$/, '.0')}×)`);
    set('ctSettle', info.durMs === 0 ? 'INSTANT · 0.0% GPU' : 'ACTIVE -> ZERO-IDLE');
    if (info.durMs > 0) {
      clearTimeout(updateClickTelemetry._tid);
      updateClickTelemetry._tid = setTimeout(() => {
        set('ctSettle', 'SETTLED · 0.0% GPU');
      }, info.durMs + 40);
    }
  }

  /* -------------------------------- Concept 1: Pixel Scatter Emitter */
  function emitPixelScatter(wrap, localX, localY, isVivid) {
    const dur = scaledMs(180);
    if (dur === 0) return 0;
    const T = V2.currentTokens();
    const isSmall = wrap.classList.contains('size-24');
    // 5 crisp deterministic-angle architectural scatter vectors (horizontal/diagonal bias)
    const specs = isSmall
      ? [
          { dx: -16, dy: -10, s: 2, vivid: true },
          { dx: 18, dy: -8, s: 3, vivid: true },
          { dx: -14, dy: 11, s: 2, vivid: false },
          { dx: 15, dy: 12, s: 2, vivid: true },
          { dx: 22, dy: 2, s: 2, vivid: false },
        ]
      : [
          { dx: -30, dy: -14, s: 3, vivid: true },
          { dx: 34, dy: -16, s: 4, vivid: true },
          { dx: -26, dy: 16, s: 2, vivid: false },
          { dx: 28, dy: 18, s: 3, vivid: true },
          { dx: 40, dy: -3, s: 2, vivid: false },
          { dx: -38, dy: 4, s: 3, vivid: true },
        ];

    const ease = getActiveCurveCss('enter');
    specs.forEach((sp, i) => {
      const q = document.createElement('span');
      q.className = 'px-scatter-quad';
      q.style.width = sp.s + 'px';
      q.style.height = sp.s + 'px';
      q.style.left = Math.round(localX - sp.s / 2) + 'px';
      q.style.top = Math.round(localY - sp.s / 2) + 'px';
      q.style.background = isVivid
        ? (sp.vivid ? T['on-vivid'] : T['text-primary'])
        : (sp.vivid ? T['sig-vivid'] : T['text-primary']);
      wrap.appendChild(q);

      const jitterX = Math.round(sp.dx + ((i % 2 ? 1 : -1) * 2));
      const jitterY = Math.round(sp.dy);
      const anim = q.animate(
        [
          { transform: 'translate(0px, 0px)', opacity: 1 },
          { transform: `translate(${Math.round(jitterX * 0.72)}px, ${Math.round(jitterY * 0.72)}px)`, opacity: 0.92, offset: 0.55 },
          { transform: `translate(${jitterX}px, ${jitterY}px)`, opacity: 0 },
        ],
        { duration: dur, easing: ease, fill: 'forwards' }
      );
      anim.onfinish = () => q.remove();
    });
    return dur;
  }

  /* -------------------------------- Concept 2: Stepped Pixel Wipe Curtain */
  function startSteppedWipe(wrap, btn, localX, isVivid) {
    const dur = scaledMs(210);
    const layer = btn.querySelector('.wipe-layer');
    if (!layer || dur === 0) return { dur: 0, release: () => {} };

    // Clean any prior wipe container on rapid clicks
    layer.innerHTML = '';

    const T = V2.currentTokens();
    const rect = btn.getBoundingClientRect();
    const W = Math.max(24, Math.round(rect.width));
    const H = Math.max(24, Math.round(rect.height));
    const bandH = 4;
    const count = Math.ceil(H / bandH);
    const originX = Math.max(0, Math.min(W, Math.round(localX)));
    const leftDist = originX;
    const rightDist = Math.max(1, W - originX);

    // Deterministic stepped pixel wavefront lag pattern (4px architectural mosaic steps)
    const stepPattern = [0, 2, 1, 3, 0, 2, 3, 1, 2, 0, 3, 1, 0, 2, 1, 3];
    const fillColor = isVivid
      ? CL.rgba(T['on-vivid'], 0.24)
      : CL.rgba(T['sig-vivid'], V2.state.pol === 'dark' ? 0.24 : 0.19);
    const bladeColor = isVivid ? T['on-vivid'] : T['sig-vivid'];
    const ease = getActiveCurveCss('enter');
    const exitEase = getActiveCurveCss('exit');

    const group = document.createElement('div');
    group.style.cssText = 'position:absolute;inset:0;pointer-events:none;';
    layer.appendChild(group);

    for (let i = 0; i < count; i++) {
      const y = i * bandH;
      const lag = stepPattern[i % stepPattern.length];
      const stepDelay = Math.round(lag * 10 * V2.state.slowScale);
      const bandDur = Math.max(24, dur - stepDelay);

      // Rightward expanding 4px axis-aligned band + 2px leading Signal Blade
      if (rightDist > 0) {
        const rb = document.createElement('span');
        rb.className = 'wipe-band';
        rb.style.top = y + 'px';
        rb.style.left = originX + 'px';
        rb.style.width = rightDist + 'px';
        rb.style.background = fillColor;
        rb.style.transformOrigin = 'left center';

        const rBlade = document.createElement('span');
        rBlade.className = 'wipe-band-blade';
        rBlade.style.right = '0';
        rBlade.style.background = bladeColor;
        rb.appendChild(rBlade);
        group.appendChild(rb);

        rb.animate(
          [
            { transform: 'scaleX(0.01)', opacity: 0.95 },
            { transform: 'scaleX(1)', opacity: 1 },
          ],
          { duration: bandDur, delay: stepDelay, easing: ease, fill: 'both' }
        );
      }

      // Leftward expanding 4px axis-aligned band + 2px leading Signal Blade
      if (leftDist > 0) {
        const lb = document.createElement('span');
        lb.className = 'wipe-band';
        lb.style.top = y + 'px';
        lb.style.left = '0px';
        lb.style.width = leftDist + 'px';
        lb.style.background = fillColor;
        lb.style.transformOrigin = 'right center';

        const lBlade = document.createElement('span');
        lBlade.className = 'wipe-band-blade';
        lBlade.style.left = '0';
        lBlade.style.background = bladeColor;
        lb.appendChild(lBlade);
        group.appendChild(lb);

        lb.animate(
          [
            { transform: 'scaleX(0.01)', opacity: 0.95 },
            { transform: 'scaleX(1)', opacity: 1 },
          ],
          { duration: bandDur, delay: stepDelay, easing: ease, fill: 'both' }
        );
      }
    }

    const startedAt = performance.now();
    let released = false;
    function release() {
      if (released) return;
      released = true;
      const outDur = scaledMs(155);
      if (outDur === 0) {
        group.remove();
        return;
      }
      const elapsed = performance.now() - startedAt;
      // Preserve full wavefront readability on quick taps during 0.5x / 0.25x slow-motion study
      const minSweepMs = Math.round(dur * 0.78);
      const waitMs = Math.max(0, minSweepMs - elapsed);
      setTimeout(() => {
        const fade = group.animate(
          [
            { opacity: 1 },
            { opacity: 0 },
          ],
          { duration: outDur, easing: exitEase, fill: 'forwards' }
        );
        fade.onfinish = () => group.remove();
      }, waitMs);
    }

    return { dur, release, quadCount: count * 2 };
  }

  /* -------------------------------- Concept 3: Micro-Flash Pulse */
  function fireMicroFlash(btn, isVivid) {
    const dur = scaledMs(140);
    const fl = btn.querySelector('.flash-layer');
    if (!fl || dur === 0) return 0;
    const T = V2.currentTokens();
    fl.style.background = isVivid
      ? CL.rgba(T['on-vivid'], 0.28)
      : CL.rgba(T['sig-vivid'], V2.state.pol === 'dark' ? 0.22 : 0.16);
    fl.animate(
      [
        { opacity: 1 },
        { opacity: 0 },
      ],
      { duration: dur, easing: getActiveCurveCss('exit'), fill: 'forwards' }
    );
    return dur;
  }

  /* -------------------------------- Build Archetype Markup */
  function buildButtonHtml(archKey, spec) {
    const clsVivid = archKey === 'vivid' ? 'is-vivid' : '';
    const clsSize = archKey === 'icon24' ? 'size-24' : 'full';
    const attrs = `data-concept="${spec.concept}" data-hover="${spec.hover}" data-press="${spec.press}" data-burst="${spec.burst}" data-arch="${archKey}"`;

    const chrome = `
      <span class="wf-ghost" aria-hidden="true"></span>
      <span class="vf-brackets" aria-hidden="true">
        <i class="vf-tl"></i><i class="vf-tr"></i><i class="vf-bl"></i><i class="vf-br"></i>
      </span>
    `;
    const innerLayers = `
      <span class="blade-hover-edge" aria-hidden="true"></span>
      <span class="wipe-layer" aria-hidden="true"></span>
      <span class="flash-layer" aria-hidden="true"></span>
    `;

    if (archKey === 'bento') {
      return `
        <div class="sigv-btn-wrap ${clsSize}" ${attrs}>
          ${chrome}
          <button type="button" class="sigv-btn arch-bento is-on" data-toggle-btn="1">
            ${innerLayers}
            <span class="bento-left">
              ${ICON_SVGS.wifi}
              <span class="bento-copy">
                <span class="bento-title">Wi-Fi · SIGV-5G</span>
                <span class="bento-sub num">1.2 Gbps · WPA3</span>
              </span>
            </span>
            <span class="bento-state"><span class="reg-sq sm"></span><span class="st-txt">ON</span></span>
          </button>
        </div>
      `;
    }

    if (archKey === 'icon24') {
      const icons = [
        { k: 'prev', svg: ICON_SVGS.prev, label: 'Previous Track' },
        { k: 'play', svg: ICON_SVGS.play, label: 'Play / Pause', on: true },
        { k: 'next', svg: ICON_SVGS.next, label: 'Next Track' },
      ];
      return `
        <div class="icon-row-24">
          ${icons.map(ic => `
            <div class="sigv-btn-wrap ${clsSize}" ${attrs}>
              ${chrome}
              <button type="button" class="sigv-btn arch-icon24 ${ic.on ? 'is-on' : ''}" data-toggle-btn="${ic.k === 'play' ? '1' : '0'}" title="${ic.label}" aria-label="${ic.label}">
                ${innerLayers}
                ${ic.svg}
              </button>
            </div>
          `).join('')}
        </div>
      `;
    }

    if (archKey === 'bar') {
      return `
        <div class="sigv-btn-wrap ${clsSize}" ${attrs}>
          ${chrome}
          <button type="button" class="sigv-btn arch-bar" data-toggle-btn="1">
            ${innerLayers}
            <span class="bar-trig-l">
              <span class="reg-sq"></span>
              <span>W4 · CODE // niri</span>
            </span>
            <span class="bar-trig-r num">14:02</span>
          </button>
        </div>
      `;
    }

    // Archetype 4: High-Saturation Vivid Primary Button
    return `
      <div class="sigv-btn-wrap ${clsSize} ${clsVivid}" ${attrs}>
        ${chrome}
        <button type="button" class="sigv-btn arch-vivid">
          ${innerLayers}
          <span>APPLY CONFIGURATION</span>
          ${ICON_SVGS.apply}
        </button>
      </div>
    `;
  }

  /* -------------------------------- Bind Physical Pointer Lifecycle */
  function triggerPress(wrap, localX, localY) {
    const btn = wrap.querySelector('.sigv-btn');
    if (!btn) return null;
    const isVivid = wrap.classList.contains('is-vivid');
    const pressMode = wrap.dataset.press;
    const burstMode = wrap.dataset.burst;
    const concept = wrap.dataset.concept;
    const arch = wrap.dataset.arch;

    wrap.classList.add('is-pressed');

    let maxDur = scaledMs(120);
    let quadDesc = '+4 QUADS';
    let wipeCtrl = null;

    if (burstMode === 'scatter' || burstMode === 'dual') {
      const d = emitPixelScatter(wrap, localX, localY, isVivid);
      maxDur = Math.max(maxDur, d);
      quadDesc = wrap.classList.contains('size-24') ? '+13 QUADS (8 BRK + 5 PX)' : '+14 QUADS (8 BRK + 6 PX)';
    }
    if (burstMode === 'wipe' || burstMode === 'dual') {
      wipeCtrl = startSteppedWipe(wrap, btn, localX, isVivid);
      maxDur = Math.max(maxDur, wipeCtrl.dur);
      quadDesc = `+${wipeCtrl.quadCount} QUADS (4PX BANDS)`;
    }
    if (pressMode === 'wire' || pressMode === 'flash' || burstMode === 'flash') {
      const d = fireMicroFlash(btn, isVivid);
      maxDur = Math.max(maxDur, d);
      if (burstMode === 'flash') quadDesc = '+5 QUADS (4 WIRE + 1 FLASH)';
    }

    // Toggle real state for stateful archetypes (Bento Tile, Play icon, Bar Trigger)
    if (btn.dataset.toggleBtn === '1') {
      const nowOn = !btn.classList.contains('is-on');
      btn.classList.toggle('is-on', nowOn);
      const stTxt = btn.querySelector('.st-txt');
      if (stTxt) stTxt.textContent = nowOn ? 'ON' : 'OFF';
    }

    V2.pulseMotion('click-lab-' + concept, maxDur + scaledMs(155), concept);
    updateClickTelemetry({
      concept,
      archetype: arch.toUpperCase(),
      x: Math.round(localX),
      y: Math.round(localY),
      quads: quadDesc,
      durMs: maxDur,
    });

    const pressedAt = performance.now();
    const minHoldMs = scaledMs(pressMode === 'wire' ? 95 : 75);

    return () => {
      const wait = Math.max(0, minHoldMs - (performance.now() - pressedAt));
      if (wait > 0) {
        setTimeout(() => wrap.classList.remove('is-pressed'), wait);
      } else {
        wrap.classList.remove('is-pressed');
      }
      if (wipeCtrl) wipeCtrl.release();
    };
  }

  function bindClickButtons(container) {
    if (!container) return;
    container.querySelectorAll('.sigv-btn-wrap').forEach(wrap => {
      const btn = wrap.querySelector('.sigv-btn');
      if (!btn || btn.dataset.bound === '1') return;
      btn.dataset.bound = '1';

      let activeRelease = null;

      btn.addEventListener('pointerdown', e => {
        if (e.button !== 0) return;
        const rect = btn.getBoundingClientRect();
        const lx = e.clientX - rect.left;
        const ly = e.clientY - rect.top;
        if (activeRelease) activeRelease();
        activeRelease = triggerPress(wrap, lx, ly);
      });

      const endPress = () => {
        if (activeRelease) {
          const fn = activeRelease;
          activeRelease = null;
          fn();
        } else {
          wrap.classList.remove('is-pressed');
        }
      };

      btn.addEventListener('pointerup', endPress);
      btn.addEventListener('pointerleave', endPress);
      btn.addEventListener('pointercancel', endPress);

      // Keyboard activation (Enter / Space) fires cleanly from button center
      btn.addEventListener('keydown', e => {
        if (e.key === 'Enter' || e.key === ' ') {
          e.preventDefault();
          const rect = btn.getBoundingClientRect();
          const rel = triggerPress(wrap, rect.width * 0.5, rect.height * 0.5);
          setTimeout(() => { if (rel) rel(); }, scaledMs(130));
        }
      });
    });
  }

  /* -------------------------------- Render Primary 3 Concept Columns + Hybrid Bench */
  const CONCEPTS = [
    {
      id: 'C1',
      code: 'CONCEPT 01',
      name: 'Viewfinder + Pixel Scatter',
      quads: '14 QUADS · 180MS',
      summary: 'Hover locks four 4px L-shaped viewfinder corner brackets. Press snaps brackets inward by 1px and emits 5–6 crisp 2–4px 0px squares from the exact click coordinate.',
      spec: { concept: 'C1 VIEWFINDER', hover: 'vf', press: 'vf', burst: 'scatter' },
      foot: [
        ['HOVER', '4px L-Brackets'],
        ['PRESS', '-1px Snap + 6px Burst'],
        ['SETTLE', '180ms SIGV Expo'],
      ],
    },
    {
      id: 'C2',
      code: 'CONCEPT 02',
      name: 'Stepped Pixel Wipe',
      quads: '~16 QUADS · 210MS',
      summary: 'Press launches a dual-direction 0px curtain split into staggered 4px horizontal pixel steps sweeping out from cursor X, edged by a razor 2px Signal Blade.',
      spec: { concept: 'C2 STEPPED WIPE', hover: 'blade', press: 'wipe', burst: 'wipe' },
      foot: [
        ['HOVER', '2px Edge Blade'],
        ['PRESS', '4px Stepped Curtain'],
        ['RELEASE', '155ms Clean Fade'],
      ],
    },
    {
      id: 'C3',
      code: 'CONCEPT 03 · LOCKED V2 STANDARD',
      name: 'Offset Wireframe Snap',
      quads: '5 QUADS · 80MS',
      summary: 'LOCKED V2 STANDARD — Hover deploys a 1px offset ghost wireframe (+3px, +3px, echoing ref/ Image 2). Press snaps the solid face flush into alignment with a crisp micro-flash.',
      spec: { concept: 'C3 WIREFRAME', hover: 'wire', press: 'wire', burst: 'flash' },
      foot: [
        ['HOVER', '1px Ghost (+3,+3)'],
        ['PRESS', 'Flush Mechanical Snap'],
        ['RELEASE', '155ms Zero Bounce'],
      ],
    },
  ];

  const ARCHETYPES = [
    { key: 'bento', label: '01 · Standard Bento Tile', dim: 'FLEX × 58PX' },
    { key: 'icon24', label: '02 · Small 24px Icon Buttons', dim: '24 × 24PX' },
    { key: 'bar', label: '03 · Wide Bar Trigger', dim: 'FULL × 36PX' },
    { key: 'vivid', label: '04 · Vivid Primary Button', dim: 'SOLID --V / --ONV' },
  ];

  function renderClickBenches() {
    const grid = document.getElementById('clickBenchGrid');
    if (!grid) return;
    grid.innerHTML = CONCEPTS.map(c => `
      <section class="concept-col v2-surf" data-concept-col="${c.id}">
        <header class="cc-head">
          <div class="cc-head-top">
            <span class="cc-id"><span class="reg-sq sm"></span>${c.code}</span>
            <span class="cc-quad-badge">${c.quads}</span>
          </div>
          <h3 class="cc-name">${c.name}</h3>
          <p class="cc-summary">${c.summary}</p>
        </header>
        <div class="cc-slots">
          ${ARCHETYPES.map(a => `
            <div class="arch-slot">
              <div class="arch-label">
                <span>${a.label}</span>
                <span class="num">${a.dim}</span>
              </div>
              <div class="arch-stage">
                ${buildButtonHtml(a.key, c.spec)}
              </div>
            </div>
          `).join('')}
        </div>
        <footer class="cc-foot">
          ${c.foot.map(([k, v]) => `<div><span>${k}</span><b>${v}</b></div>`).join('')}
        </footer>
      </section>
    `).join('');

    bindClickButtons(grid);
  }

  function renderHybridBench() {
    const host = document.getElementById('hybridGrid');
    if (!host) return;
    const hHover = (document.getElementById('hybHover') || {}).value || 'vf';
    const hPress = (document.getElementById('hybPress') || {}).value || 'wire';
    const hBurst = (document.getElementById('hybBurst') || {}).value || 'wipe';

    const spec = {
      concept: `H4 (${hHover.toUpperCase()}+${hPress.toUpperCase()}+${hBurst.toUpperCase()})`,
      hover: hHover,
      press: hPress,
      burst: hBurst,
    };

    host.innerHTML = ARCHETYPES.map(a => `
      <div class="arch-slot">
        <div class="arch-label">
          <span>${a.label}</span>
          <span class="num">${a.dim}</span>
        </div>
        <div class="arch-stage">
          ${buildButtonHtml(a.key, spec)}
        </div>
      </div>
    `).join('');

    bindClickButtons(host);
  }

  /* -------------------------------- Synchronized Side-by-Side Trigger */
  function fireAllSynchronized() {
    const targets = [
      ...document.querySelectorAll('#clickBenchGrid .arch-slot:first-child .sigv-btn-wrap'),
      ...document.querySelectorAll('#clickBenchGrid .arch-slot:nth-child(4) .sigv-btn-wrap'),
      document.querySelector('#hybridGrid .arch-slot:first-child .sigv-btn-wrap'),
    ].filter(Boolean);

    const releases = [];
    targets.forEach(wrap => {
      const btn = wrap.querySelector('.sigv-btn');
      if (!btn) return;
      wrap.classList.add('sim-hover');
      const rect = btn.getBoundingClientRect();
      // Click slightly off-center (36% X) so Stepped Pixel Wipe shows asymmetric dual-wave travel clearly
      const rel = triggerPress(wrap, rect.width * 0.36, rect.height * 0.5);
      if (rel) releases.push({ rel, wrap });
    });

    const holdMs = Math.max(90, Math.round(140 * V2.state.slowScale));
    setTimeout(() => {
      releases.forEach(({ rel, wrap }) => {
        rel();
        setTimeout(() => wrap.classList.remove('sim-hover'), Math.round(180 * V2.state.slowScale));
      });
    }, holdMs);
  }

  function syncClickControls() {
    document.querySelectorAll('[data-set-slow]').forEach(b => {
      b.classList.toggle('active', Number(b.dataset.setSlow) === V2.state.slowScale);
    });
    document.querySelectorAll('[data-set-motion]').forEach(b => {
      b.classList.toggle('active', b.dataset.setMotion === V2.state.motionPreset);
    });
  }

  function initClickLabModule() {
    renderClickBenches();
    renderHybridBench();

    document.querySelectorAll('[data-set-slow]').forEach(b => {
      b.addEventListener('click', () => V2.setSlowScale(Number(b.dataset.setSlow)));
    });
    document.querySelectorAll('[data-set-motion]').forEach(b => {
      b.addEventListener('click', () => V2.setMotionPreset(b.dataset.setMotion));
    });

    ['hybHover', 'hybPress', 'hybBurst'].forEach(id => {
      const sel = document.getElementById(id);
      if (sel) sel.addEventListener('change', renderHybridBench);
    });

    const fireBtn = document.getElementById('fireAllBtn');
    if (fireBtn) fireBtn.addEventListener('click', fireAllSynchronized);

    document.addEventListener('keydown', e => {
      if (V2.state.tab !== 'click-lab') return;
      if (e.target && ['INPUT', 'TEXTAREA', 'SELECT', 'BUTTON'].includes(e.target.tagName)) return;
      if (e.code === 'Space') {
        e.preventDefault();
        fireAllSynchronized();
      }
    });
  }

  /* ========================================================================
     GLOBAL BOOT & REACTIVE SUBSCRIPTION
     ======================================================================== */
  document.addEventListener('DOMContentLoaded', () => {
    V2.subscribe(() => {
      syncLanguageControls();
      refreshApertureArtwork();
      renderOklchPillar();
      renderLockStage();
      renderFontMatrix();
      syncClickControls();
    });

    initLanguageModule();
    initLockFontsModule();
    initClickLabModule();
    V2.boot();

    // Optional one-shot verification trigger for inspecting mid-motion slow-mo frames
    const demoParam = new URLSearchParams(window.location.search).get('demo');
    if (demoParam === 'fire' && V2.state.tab === 'click-lab') {
      setTimeout(() => fireAllSynchronized(), 120);
    }
  });
})();
