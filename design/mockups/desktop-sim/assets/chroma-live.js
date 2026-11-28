/* ==========================================================================
   SIGV // Stage 2 — Client-Side Live OKLCH Wallpaper Chroma Engine
   Faithful JavaScript port of tools/extract_chroma.py:
     - Offscreen Canvas downsampling (192px analysis + 48x27 blurred backdrop)
     - Salience-weighted 72-bin OKLCH hue clustering + circular Gaussian smoothing
     - Warm-neutral de-mudding + worst-case blurred backdrop WCAG tone-locking
     - Outputs 3 dynamic schemes (VIVID / ADJACENT / INDUSTRIAL) + 2 static presets
   Zero external dependencies. Works identically over file:// and http://.
   ========================================================================== */
(function () {
  'use strict';

  const STAGE1 = window.SIGV_CHROMA || { wallpapers: [], presets: [] };
  const SCHEME_NAMES = ['VIVID', 'ADJACENT', 'INDUSTRIAL', 'OBSIDIAN', 'CHALK'];

  /* ---------------------------------------------------------------- OKLCH Math */
  function clamp(v, lo, hi) {
    return v < lo ? lo : (v > hi ? hi : v);
  }

  function srgbToLin(c) {
    return c <= 0.04045 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4);
  }

  function linToSrgb(c) {
    if (c <= 0) return 0;
    if (c >= 1) return 1;
    return c <= 0.0031308 ? c * 12.92 : 1.055 * Math.pow(c, 1 / 2.4) - 0.055;
  }

  function linToOklab(r, g, b) {
    const l = Math.cbrt(Math.max(0, 0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b));
    const m = Math.cbrt(Math.max(0, 0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b));
    const s = Math.cbrt(Math.max(0, 0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b));
    return [
      0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
      1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
      0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
    ];
  }

  function oklabToLin(L, a, b) {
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

  function oklchToLin(L, C, h) {
    const hr = (h * Math.PI) / 180;
    return oklabToLin(L, C * Math.cos(hr), C * Math.sin(hr));
  }

  function inGamut(lin) {
    const eps = 1e-4;
    return (
      lin[0] >= -eps && lin[0] <= 1 + eps &&
      lin[1] >= -eps && lin[1] <= 1 + eps &&
      lin[2] >= -eps && lin[2] <= 1 + eps
    );
  }

  function gamutMap(L, C, h) {
    if (inGamut(oklchToLin(L, C, h))) return [L, C, h];
    let lo = 0.0;
    let hi = C;
    for (let i = 0; i < 24; i++) {
      const mid = (lo + hi) * 0.5;
      if (inGamut(oklchToLin(L, mid, h))) lo = mid;
      else hi = mid;
    }
    return [L, lo, h];
  }

  function lchToSrgb(L, C, h) {
    const mapped = gamutMap(L, C, h);
    const lin = oklchToLin(mapped[0], mapped[1], mapped[2]);
    return [
      clamp(linToSrgb(clamp(lin[0], 0, 1)), 0, 1),
      clamp(linToSrgb(clamp(lin[1], 0, 1)), 0, 1),
      clamp(linToSrgb(clamp(lin[2], 0, 1)), 0, 1),
    ];
  }

  function srgbToHex(s) {
    const h = v => Math.round(clamp(v, 0, 1) * 255).toString(16).padStart(2, '0');
    return '#' + h(s[0]) + h(s[1]) + h(s[2]);
  }

  function hexToRgb(hex) {
    const clean = (hex || '#000000').replace('#', '');
    return [
      parseInt(clean.slice(0, 2), 16) || 0,
      parseInt(clean.slice(2, 4), 16) || 0,
      parseInt(clean.slice(4, 6), 16) || 0,
    ];
  }

  function rgba(hex, a) {
    const [r, g, b] = hexToRgb(hex);
    return `rgba(${r},${g},${b},${a})`;
  }

  function relLumSrgb(s) {
    return 0.2126 * srgbToLin(s[0]) + 0.7152 * srgbToLin(s[1]) + 0.0722 * srgbToLin(s[2]);
  }

  function relLumHex(hex) {
    const [r, g, b] = hexToRgb(hex);
    return relLumSrgb([r / 255, g / 255, b / 255]);
  }

  function contrastSrgb(s1, s2) {
    let a = relLumSrgb(s1);
    let b = relLumSrgb(s2);
    if (a < b) { const t = a; a = b; b = t; }
    return (a + 0.05) / (b + 0.05);
  }

  function hexToOklch(hex) {
    const [r, g, b] = hexToRgb(hex);
    const [L, A, B] = linToOklab(srgbToLin(r / 255), srgbToLin(g / 255), srgbToLin(b / 255));
    const C = Math.hypot(A, B);
    let H = (Math.atan2(B, A) * 180) / Math.PI;
    if (H < 0) H += 360;
    return { L: +L.toFixed(4), C: +C.toFixed(4), H: +H.toFixed(1) };
  }

  function overSrgb(fg, bg, alpha) {
    return [
      fg[0] * alpha + bg[0] * (1 - alpha),
      fg[1] * alpha + bg[1] * (1 - alpha),
      fg[2] * alpha + bg[2] * (1 - alpha),
    ];
  }

  function mixSrgb(a, b, t) {
    return [
      a[0] * (1 - t) + b[0] * t,
      a[1] * (1 - t) + b[1] * t,
      a[2] * (1 - t) + b[2] * t,
    ];
  }

  function hueDist(a, b) {
    const d = Math.abs(a - b) % 360;
    return Math.min(d, 360 - d);
  }

  function percentile(sortedArr, p) {
    if (!sortedArr.length) return 0;
    const idx = Math.min(sortedArr.length - 1, Math.max(0, Math.floor((sortedArr.length - 1) * (p / 100))));
    return sortedArr[idx];
  }

  /* ---------------------------------------------------------------- Image Analysis */
  function analyseImageSource(img) {
    const W = Math.max(1, img.naturalWidth || img.width || 1920);
    const H = Math.max(1, img.naturalHeight || img.height || 1080);

    // 1) Analysis canvas (192px wide)
    const sw = Math.min(192, W);
    const sh = Math.max(1, Math.min(192, Math.round((sw * H) / W)));
    const c1 = document.createElement('canvas');
    c1.width = sw;
    c1.height = sh;
    const ctx1 = c1.getContext('2d', { willReadFrequently: true });
    ctx1.imageSmoothingEnabled = true;
    ctx1.imageSmoothingQuality = 'high';
    ctx1.drawImage(img, 0, 0, sw, sh);
    const px = ctx1.getImageData(0, 0, sw, sh).data;

    const N = sw * sh;
    const Larr = new Float64Array(N);
    const Carr = new Float64Array(N);
    const Harr = new Float64Array(N);
    const Yarr = new Float64Array(N);
    const mask = new Uint8Array(N);

    let sumY = 0;
    let sumL = 0, sumA = 0, sumB = 0;
    const nb = 72;
    const hist = new Float64Array(nb);

    for (let i = 0; i < N; i++) {
      const o = i * 4;
      // Premultiply alpha over dark obsidian fallback for transparent PNGs
      const alpha = px[o + 3] / 255;
      const sr = (px[o] / 255) * alpha + 0.05 * (1 - alpha);
      const sg = (px[o + 1] / 255) * alpha + 0.06 * (1 - alpha);
      const sb = (px[o + 2] / 255) * alpha + 0.07 * (1 - alpha);
      const lr = srgbToLin(sr);
      const lg = srgbToLin(sg);
      const lb = srgbToLin(sb);

      const y = 0.2126 * lr + 0.7152 * lg + 0.0722 * lb;
      Yarr[i] = y;
      sumY += y;

      const lab = linToOklab(lr, lg, lb);
      const L = lab[0], A = lab[1], B = lab[2];
      sumL += L; sumA += A; sumB += B;

      const C = Math.hypot(A, B);
      let Hh = (Math.atan2(B, A) * 180) / Math.PI;
      if (Hh < 0) Hh += 360;

      Larr[i] = L;
      Carr[i] = C;
      Harr[i] = Hh;

      if (C > 0.035 && L > 0.16 && L < 0.97) {
        mask[i] = 1;
        const weight = Math.pow(C, 1.65) * clamp((L - 0.14) / 0.30, 0.15, 1.0);
        const bin = Math.floor(Hh / (360 / nb)) % nb;
        hist[bin] += weight;
      }
    }

    // 2) Blurred worst-case backdrop canvas (48x27)
    const c2 = document.createElement('canvas');
    c2.width = 48;
    c2.height = 27;
    const ctx2 = c2.getContext('2d', { willReadFrequently: true });
    ctx2.imageSmoothingEnabled = true;
    ctx2.imageSmoothingQuality = 'high';
    ctx2.drawImage(img, 0, 0, 48, 27);
    const bpx = ctx2.getImageData(0, 0, 48, 27).data;
    const bN = 48 * 27;
    const blurSamples = [];
    for (let i = 0; i < bN; i++) {
      const o = i * 4;
      const alpha = bpx[o + 3] / 255;
      const sr = (bpx[o] / 255) * alpha + 0.05 * (1 - alpha);
      const sg = (bpx[o + 1] / 255) * alpha + 0.06 * (1 - alpha);
      const sb = (bpx[o + 2] / 255) * alpha + 0.07 * (1 - alpha);
      const y = 0.2126 * srgbToLin(sr) + 0.7152 * srgbToLin(sg) + 0.0722 * srgbToLin(sb);
      blurSamples.push({ y, s: [sr, sg, sb] });
    }
    blurSamples.sort((a, b) => a.y - b.y);
    const bright = blurSamples[Math.min(bN - 1, Math.floor(bN * 0.95))].s;
    const dark = blurSamples[Math.max(0, Math.floor(bN * 0.05))].s;

    // 3) Circular Gaussian smoothing over 72 hue bins
    const kernel = [];
    for (let j = -6; j <= 6; j++) kernel.push(Math.exp(-0.5 * Math.pow(j / 2.0, 2)));
    const sm = new Float64Array(nb);
    let smMax = 0;
    for (let i = 0; i < nb; i++) {
      let acc = 0;
      for (let j = -6; j <= 6; j++) {
        acc += hist[(i + j + nb) % nb] * kernel[j + 6];
      }
      sm[i] = acc;
      if (acc > smMax) smMax = acc;
    }

    // 4) Extract salient hue peaks separated by >= 36 degrees
    const peaks = [];
    if (smMax > 0) {
      const cand = [];
      for (let i = 0; i < nb; i++) {
        if (sm[i] > 0 && sm[i] >= sm[(i - 1 + nb) % nb] && sm[i] >= sm[(i + 1) % nb]) {
          cand.push(i);
        }
      }
      cand.sort((a, b) => sm[b] - sm[a]);

      for (let ci = 0; ci < cand.length; ci++) {
        const i = cand[ci];
        if (sm[i] < 0.05 * smMax) break;
        const hc = ((i + 0.5) * 360) / nb;
        if (!peaks.every(p => hueDist(hc, p.h) >= 36)) continue;

        let sinSum = 0, cosSum = 0;
        const selC = [];
        const selL = [];
        for (let k = 0; k < N; k++) {
          if (!mask[k]) continue;
          const diff = hueDist(Harr[k], hc);
          if (diff < 22) {
            const ws = Carr[k] * Math.pow(clamp(Larr[k], 0.25, 1.0), 2.0);
            const ang = (Harr[k] * Math.PI) / 180;
            sinSum += Math.sin(ang) * ws;
            cosSum += Math.cos(ang) * ws;
            selC.push(Carr[k]);
            selL.push(Larr[k]);
          }
        }
        if (!selC.length) continue;
        selC.sort((a, b) => a - b);
        selL.sort((a, b) => a - b);
        let hm = (Math.atan2(sinSum, cosSum) * 180) / Math.PI;
        if (hm < 0) hm += 360;
        const pC = percentile(selC, 88);
        const pL = percentile(selL, 50);
        peaks.push({
          h: +hm.toFixed(1),
          c: +pC.toFixed(4),
          l: +pL.toFixed(3),
          share: +(selC.length / N).toFixed(4),
          score: +(sm[i] / smMax).toFixed(3),
          hex: srgbToHex(lchToSrgb(clamp(pL, 0.48, 0.78), pC, hm)),
        });
        if (peaks.length >= 4) break;
      }
    }

    const meanA = sumA / N;
    const meanB = sumB / N;
    let meanHue = (Math.atan2(meanB, meanA) * 180) / Math.PI;
    if (!Number.isFinite(meanHue)) meanHue = 212;
    if (meanHue < 0) meanHue += 360;
    const meanChroma = Math.hypot(meanA, meanB);
    if (meanChroma < 0.005) meanHue = 212; // Achromatic neutral fallback to surgical cyan

    const sortedY = Array.from(Yarr).sort((a, b) => a - b);

    return {
      w: W,
      h: H,
      meanY: +(sumY / N).toFixed(3),
      p95Y: +percentile(sortedY, 95).toFixed(3),
      p05Y: +percentile(sortedY, 5).toFixed(3),
      meanHue: +meanHue.toFixed(1),
      meanChroma: +meanChroma.toFixed(4),
      peaks,
      _bright: bright,
      _dark: dark,
    };
  }

  /* ---------------------------------------------------------------- Token Derivation */
  function neutralChromaForHue(baseNc, hue) {
    if (hue >= 10 && hue <= 125) return baseNc * 0.42;
    if (hue > 125 && hue <= 165) return baseNc * 0.60;
    return baseNc;
  }

  function derivePolarity(spec, polarity, info) {
    const hs = spec.hs;
    const nc = neutralChromaForHue(spec.neutral_c, hs);
    const dark = polarity === 'dark';

    let base, elev, worst, aBlur;
    if (dark) {
      base = lchToSrgb(0.155, nc, hs);
      elev = lchToSrgb(0.215, nc * 1.35, hs);
      worst = info._bright;
      aBlur = clamp(0.79 + 0.08 * Math.pow(relLumSrgb(worst), 0.75), 0.79, 0.86);
    } else {
      base = lchToSrgb(0.968, nc * 0.55, hs);
      elev = lchToSrgb(0.926, nc * 0.90, hs);
      worst = info._dark;
      aBlur = clamp(0.83 + 0.07 * (1 - relLumSrgb(worst)), 0.83, 0.90);
    }
    const aMatte = 0.985;

    const effBase = overSrgb(base, worst, aBlur);
    const effElev = overSrgb(elev, effBase, aBlur);
    const worstBg = s => Math.min(contrastSrgb(s, effBase), contrastSrgb(s, effElev));

    const dir = dark ? 1 : -1;
    function toneLock(h, C, L0, target) {
      let L = L0;
      for (let i = 0; i < 220; i++) {
        const s = lchToSrgb(L, C, h);
        if (worstBg(s) >= target) return s;
        L += 0.004 * dir;
        if (L <= 0.04 || L >= 0.99) break;
      }
      return lchToSrgb(clamp(L, 0.04, 0.99), C, h);
    }

    let vivid, sec, ter, soft, tp, ts, tm;
    if (dark) {
      vivid = toneLock(spec.hv, spec.cv, 0.67, 5.4);
      sec   = toneLock(spec.h2, spec.c2, 0.70, 5.2);
      ter   = toneLock(spec.h3, spec.c3, 0.68, 5.2);
      soft  = toneLock(spec.hv, spec.cs_dark, 0.87, 9.0);
      tp    = toneLock(hs, Math.min(nc, 0.004), 0.965, 13.0);
      ts    = toneLock(hs, Math.min(nc * 1.2, 0.007), 0.80, 7.0);
      tm    = toneLock(hs, Math.min(nc * 1.4, 0.009), 0.65, 4.7);
    } else {
      vivid = toneLock(spec.hv, spec.cv, 0.53, 4.8);
      sec   = toneLock(spec.h2, spec.c2, 0.52, 4.8);
      ter   = toneLock(spec.h3, spec.c3, 0.52, 4.8);
      soft  = lchToSrgb(0.915, spec.cs_light, spec.hv);
      tp    = toneLock(hs, Math.min(nc * 1.2, 0.006), 0.20, 13.0);
      ts    = toneLock(hs, Math.min(nc * 1.4, 0.010), 0.41, 7.0);
      tm    = toneLock(hs, Math.min(nc * 1.5, 0.012), 0.54, 4.7);
    }

    const hair = mixSrgb(elev, tp, dark ? 0.16 : 0.15);
    const strong = mixSrgb(elev, tp, dark ? 0.36 : 0.42);
    const black = lchToSrgb(0.14, 0.004, hs);
    const white = lchToSrgb(0.99, 0.002, hs);
    const onVivid = contrastSrgb(black, vivid) >= contrastSrgb(white, vivid) ? black : white;

    return {
      'sig-vivid': srgbToHex(vivid),
      'sig-soft': srgbToHex(soft),
      'sig-secondary': srgbToHex(sec),
      'sig-tertiary': srgbToHex(ter),
      'surface-base': srgbToHex(base),
      'surface-elevated': srgbToHex(elev),
      'text-primary': srgbToHex(tp),
      'text-secondary': srgbToHex(ts),
      'text-muted': srgbToHex(tm),
      'border-hairline': srgbToHex(hair),
      'border-strong': srgbToHex(strong),
      'on-vivid': srgbToHex(onVivid),
      'alpha-blur': +aBlur.toFixed(3),
      'alpha-matte': aMatte,
      contrast: {
        text: +worstBg(tp).toFixed(2),
        secondary: +worstBg(ts).toFixed(2),
        muted: +worstBg(tm).toFixed(2),
        vivid: +worstBg(vivid).toFixed(2),
        tertiary: +worstBg(ter).toFixed(2),
        onVivid: +contrastSrgb(onVivid, vivid).toFixed(2),
      },
    };
  }

  function buildDynamicSchemes(info) {
    let pk = info.peaks && info.peaks.length
      ? info.peaks
      : [{ h: info.meanHue || 212, c: 0.08, l: 0.55, share: 1, score: 1 }];

    let p1 = pk[0];
    let p1Score = -1;
    for (const p of pk) {
      const sc = p.score * (0.55 + Math.min(p.c, 0.26) * 2.4);
      if (sc > p1Score) { p1Score = sc; p1 = p; }
    }
    const rest = pk.filter(p => p !== p1);
    const p2 = rest.length ? rest.reduce((a, b) => (b.score > a.score ? b : a)) : null;
    const rest2 = rest.filter(p => p !== p2 && hueDist(p.h, p1.h) >= 42 && (!p2 || hueDist(p.h, p2.h) >= 42));
    const p3 = rest2.length ? rest2.reduce((a, b) => (b.score > a.score ? b : a)) : null;

    const h1 = p1.h;
    const h2 = p2 ? p2.h : (h1 + 42) % 360;
    let h3 = p3 ? p3.h : (h1 + 175) % 360;
    if (hueDist(h3, h1) < 42 || hueDist(h3, h2) < 32) {
      h3 = (h1 + 165) % 360;
    }

    const c1 = clamp(p1.c * 1.18, 0.145, 0.24);
    const c2 = clamp((p2 ? p2.c : p1.c) * 1.0, 0.10, 0.175);
    const adjH = (p2 && hueDist(h2, h1) >= 25) ? h2 : (h1 + 36) % 360;

    const specs = [
      {
        key: 'vivid', name: 'VIVID', note: 'Dominant hue at precision signal chroma',
        hv: h1, cv: c1, h2, c2: c2 * 0.88, h3, c3: 0.16,
        hs: h1, cs_dark: 0.032, cs_light: 0.045, neutral_c: 0.0085,
      },
      {
        key: 'adjacent', name: 'ADJACENT', note: 'Secondary hue promoted, primary demoted',
        hv: adjH, cv: clamp(c2 * 1.22, 0.13, 0.20),
        h2: h1, c2: c1 * 0.72,
        h3: hueDist(h3, h2) >= 42 ? h3 : (h2 + 155) % 360, c3: 0.15,
        hs: adjH, cs_dark: 0.028, cs_light: 0.040, neutral_c: 0.0075,
      },
      {
        key: 'industrial', name: 'INDUSTRIAL', note: 'Low-chroma steel accent + amber/red alarm',
        hv: h1, cv: 0.088, h2: h1, c2: 0.038,
        h3: hueDist(h1, 68) > 48 ? 68.0 : 26.0, c3: 0.165,
        hs: h1, cs_dark: 0.014, cs_light: 0.020, neutral_c: 0.003,
      },
    ];

    return specs.map(sp => ({
      key: sp.key,
      name: sp.name,
      note: sp.note,
      src: { hv: +sp.hv.toFixed(1), cv: +sp.cv.toFixed(3), h2: +sp.h2.toFixed(1), h3: +sp.h3.toFixed(1) },
      dark: derivePolarity(sp, 'dark', info),
      light: derivePolarity(sp, 'light', info),
    }));
  }

  function makeThumbDataUrl(img) {
    const maxDim = 260;
    const W = Math.max(1, img.naturalWidth || img.width || 1);
    const H = Math.max(1, img.naturalHeight || img.height || 1);
    const scale = Math.min(1, maxDim / Math.max(W, H));
    const c = document.createElement('canvas');
    c.width = Math.max(1, Math.round(W * scale));
    c.height = Math.max(1, Math.round(H * scale));
    const ctx = c.getContext('2d');
    ctx.imageSmoothingEnabled = true;
    ctx.imageSmoothingQuality = 'high';
    ctx.drawImage(img, 0, 0, c.width, c.height);
    return c.toDataURL('image/jpeg', 0.82);
  }

  let customCounter = 0;

  /**
   * Live-extract a complete SIGV wallpaper entry from an HTMLImageElement or Blob/File.
   */
  function extractFromImageElement(img, filename, dataUrl) {
    const t0 = performance.now();
    const info = analyseImageSource(img);
    const schemes = buildDynamicSchemes(info);
    const thumb = makeThumbDataUrl(img);
    const ms = Math.max(1, Math.round(performance.now() - t0));
    customCounter += 1;
    const cleanName = (filename || `custom-${customCounter}`).replace(/\.[^.]+$/, '');
    return {
      id: `C${String(customCounter).padStart(2, '0')}`,
      file: filename || `custom-${customCounter}.png`,
      path: dataUrl,
      thumb,
      custom: true,
      baseline: false,
      label: cleanName.slice(0, 14).toUpperCase(),
      mood: `live OKLCH · ${ms}ms`,
      extractMs: ms,
      w: info.w,
      h: info.h,
      meanY: info.meanY,
      p95Y: info.p95Y,
      p05Y: info.p05Y,
      meanHue: info.meanHue,
      meanChroma: info.meanChroma,
      peaks: info.peaks,
      schemes,
    };
  }

  function extractFromFile(file) {
    return new Promise((resolve, reject) => {
      if (!file || !file.type.startsWith('image/')) {
        reject(new Error('Please drop or select a valid image file.'));
        return;
      }
      const reader = new FileReader();
      reader.onerror = () => reject(new Error('Failed to read image file.'));
      reader.onload = () => {
        const dataUrl = reader.result;
        const img = new Image();
        img.onerror = () => reject(new Error('Browser could not decode image.'));
        img.onload = () => {
          try {
            resolve(extractFromImageElement(img, file.name, dataUrl));
          } catch (err) {
            reject(err);
          }
        };
        img.src = dataUrl;
      };
      reader.readAsDataURL(file);
    });
  }

  /* ---------------------------------------------------------------- CSS Token Derivation */
  function tokenVars(T, pol, mat) {
    const dark = pol === 'dark';
    const blur = mat === 'blur';
    const a = blur ? T['alpha-blur'] : T['alpha-matte'];
    return {
      '--v': T['sig-vivid'],
      '--soft': T['sig-soft'],
      '--sec': T['sig-secondary'],
      '--ter': T['sig-tertiary'],
      '--base': T['surface-base'],
      '--elev': T['surface-elevated'],
      '--tx': T['text-primary'],
      '--tx2': T['text-secondary'],
      '--tx3': T['text-muted'],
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
      '--alpha': String(a),
    };
  }

  function applyTokensToElement(el, T, pol, mat) {
    const vars = tokenVars(T, pol, mat);
    for (const k in vars) el.style.setProperty(k, vars[k]);
    return vars;
  }

  // Normalize Stage 1 thumbnails so desktop-sim references ../static/assets/thumbs/...
  const WALLS = (STAGE1.wallpapers || []).map(w => Object.assign({}, w, {
    thumb: w.thumb && !w.thumb.startsWith('data:') && !w.thumb.startsWith('../') ? ('../static/' + w.thumb) : w.thumb,
  }));
  const PRESETS = STAGE1.presets || [];

  function getScheme(wallObj, schemeIdx) {
    if (schemeIdx >= 3) return PRESETS[schemeIdx - 3] || PRESETS[0];
    return wallObj.schemes[schemeIdx] || wallObj.schemes[0];
  }

  function getTokens(wallObj, schemeIdx, pol) {
    const sc = getScheme(wallObj, schemeIdx);
    return sc[pol] || sc.dark;
  }

  function buildChromaTokensExport(wallObj, schemeIdx, pol, mat) {
    const sc = getScheme(wallObj, schemeIdx);
    const T = sc[pol];
    const derived = tokenVars(T, pol, mat);
    const coreKeys = ['sig-vivid', 'sig-soft', 'sig-secondary', 'sig-tertiary', 'surface-base', 'surface-elevated'];
    const oklchMap = {};
    for (const k of coreKeys) oklchMap[k] = hexToOklch(T[k]);

    return {
      schema: 'sigv.chroma-tokens/v1.0',
      exported_at: new Date().toISOString(),
      source: {
        id: wallObj.id,
        label: wallObj.label,
        file: wallObj.file,
        custom_live_extracted: !!wallObj.custom,
        resolution: [wallObj.w, wallObj.h],
        mean_luminance_y: wallObj.meanY,
        mean_hue_deg: wallObj.meanHue,
      },
      selection: {
        scheme_key: sc.key,
        scheme_name: sc.name,
        polarity: pol,
        material: mat,
      },
      palette_6: {
        'sig-vivid': T['sig-vivid'],
        'sig-soft': T['sig-soft'],
        'sig-secondary': T['sig-secondary'],
        'sig-tertiary': T['sig-tertiary'],
        'surface-base': T['surface-base'],
        'surface-elevated': T['surface-elevated'],
      },
      palette_oklch: oklchMap,
      typography_and_edges: {
        'text-primary': T['text-primary'],
        'text-secondary': T['text-secondary'],
        'text-muted': T['text-muted'],
        'border-hairline': T['border-hairline'],
        'border-strong': T['border-strong'],
        'on-vivid': T['on-vivid'],
      },
      compositor_surface: {
        alpha_blur: T['alpha-blur'],
        alpha_matte: T['alpha-matte'],
        active_alpha: mat === 'blur' ? T['alpha-blur'] : T['alpha-matte'],
        backdrop_blur_radius_px: mat === 'blur' ? 26 : 0,
        outline: derived['--outline'],
        hair_soft: derived['--hair-soft'],
        elev_sub: derived['--elev-sub'],
        zone_hi: derived['--zone-hi'],
        zone_deep: derived['--zone-deep'],
        tint: derived['--tint'],
        vfill: derived['--vfill'],
        sfill: derived['--sfill'],
        ttint: derived['--ttint'],
      },
      wcag_contrast: T.contrast,
    };
  }

  window.SIGV_CHROMA_LIVE = {
    WALLS,
    PRESETS,
    SCHEME_NAMES,
    getScheme,
    getTokens,
    tokenVars,
    applyTokensToElement,
    extractFromFile,
    extractFromImageElement,
    hexToOklch,
    rgba,
    relLumHex,
    buildChromaTokensExport,
  };
})();
