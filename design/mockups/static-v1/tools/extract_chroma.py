#!/usr/bin/env python3
"""
SIGV Chroma Engine — Stage 1 perceptual extractor (OKLCH / HCT-inspired).

Extracts from every wallpaper in ../../../../Wallpapers:
  * OKLCH salience-weighted hue clusters (primary, secondary, tertiary)
  * 3 One UI–style candidate 6-color palettes (VIVID / ADJACENT / INDUSTRIAL)
  * 2 static industrial presets (OBSIDIAN SIGNAL / CHALK MONO)
  * Dark & Light polarities with tight neutral-chroma discipline (no muddy brown
    darks, no yellowed creams) + worst-case blurred-backdrop contrast enforcement.

Outputs:
  ../assets/chroma-data.js
  ../assets/thumbs/*.jpg
"""
import json, math, os, sys, datetime
import numpy as np
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
STATIC = os.path.dirname(HERE)
WALL_DIR = os.path.normpath(os.path.join(STATIC, "..", "..", "..", "Wallpapers"))
THUMB_DIR = os.path.join(STATIC, "assets", "thumbs")
OUT_JS = os.path.join(STATIC, "assets", "chroma-data.js")

BASELINE = [
    ("wallhaven-w55m8x.jpg", "EMBER HORIZON", "dark · warm ember signal"),
    ("MXBpbZp.png", "CRIMSON NIGHT", "dark · restrained alarm red"),
    ("cornelius-dammrich-2003-mainshot-crop-hd-04.jpg", "ICE CIRCUIT", "dark · cold sci-fi telemetry"),
    ("pexels-denis-linine-214373-714258.jpg", "SNOW GLARE", "extreme bright · stress test"),
    ("pexels-karnib-1198741.jpg", "ACID CANOPY", "high chroma · avant-garde lime"),
    ("qs-niri.jpg", "VIOLET DEEP", "darkest · deep indigo violet"),
]

# ---------------------------------------------------------------- color math
def srgb_to_lin(c):
    c = np.asarray(c, dtype=np.float64)
    return np.where(c <= 0.04045, c / 12.92, ((c + 0.055) / 1.055) ** 2.4)

def lin_to_srgb(c):
    c = np.asarray(c, dtype=np.float64)
    return np.where(c <= 0.0031308, c * 12.92, 1.055 * np.power(np.clip(c, 0, None), 1 / 2.4) - 0.055)

def lin_to_oklab(rgb):
    r, g, b = rgb[..., 0], rgb[..., 1], rgb[..., 2]
    l = 0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b
    m = 0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b
    s = 0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b
    l, m, s = np.cbrt(l), np.cbrt(m), np.cbrt(s)
    return np.stack([
        0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s], axis=-1)

def oklab_to_lin(L, a, b):
    l = (L + 0.3963377774 * a + 0.2158037573 * b) ** 3
    m = (L - 0.1055613458 * a - 0.0638541728 * b) ** 3
    s = (L - 0.0894841775 * a - 1.2914855480 * b) ** 3
    return np.array([
        4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
        -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
        -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s])

def oklch_to_lin(L, C, h):
    hr = math.radians(h)
    return oklab_to_lin(L, C * math.cos(hr), C * math.sin(hr))

def in_gamut(lin, eps=1e-4):
    return bool(np.all(lin >= -eps) and np.all(lin <= 1 + eps))

def gamut_map(L, C, h):
    if in_gamut(oklch_to_lin(L, C, h)):
        return L, C, h
    lo, hi = 0.0, C
    for _ in range(24):
        mid = (lo + hi) / 2
        if in_gamut(oklch_to_lin(L, mid, h)):
            lo = mid
        else:
            hi = mid
    return L, lo, h

def lch_to_srgb(L, C, h):
    L, C, h = gamut_map(L, C, h)
    return np.clip(lin_to_srgb(np.clip(oklch_to_lin(L, C, h), 0, 1)), 0, 1)

def to_hex(s):
    return "#" + "".join(f"{int(round(float(v) * 255)):02x}" for v in s)

def rel_lum(s):
    l = srgb_to_lin(s)
    return float(0.2126 * l[0] + 0.7152 * l[1] + 0.0722 * l[2])

def contrast(s1, s2):
    a, b = rel_lum(s1), rel_lum(s2)
    if a < b:
        a, b = b, a
    return (a + 0.05) / (b + 0.05)

def over(fg, bg, alpha):
    return fg * alpha + bg * (1 - alpha)

def mix(a, b, t):
    return a * (1 - t) + b * t

def hue_dist(a, b):
    d = abs(a - b) % 360
    return min(d, 360 - d)

# ---------------------------------------------------------------- analysis
def analyse(path):
    im = Image.open(path).convert("RGB")
    W, H = im.size
    small = im.copy()
    small.thumbnail((192, max(64, 192 * H // W + 1)), Image.LANCZOS)
    px = np.asarray(small, dtype=np.float64) / 255.0
    lin = srgb_to_lin(px)
    lab = lin_to_oklab(lin)
    L, A, B = lab[..., 0], lab[..., 1], lab[..., 2]
    C = np.hypot(A, B)
    Hh = (np.degrees(np.arctan2(B, A)) + 360) % 360
    Y = 0.2126 * lin[..., 0] + 0.7152 * lin[..., 1] + 0.0722 * lin[..., 2]

    blur = np.asarray(im.resize((48, 27), Image.BOX), dtype=np.float64) / 255.0
    blurY = 0.2126 * srgb_to_lin(blur[..., 0]) + 0.7152 * srgb_to_lin(blur[..., 1]) + 0.0722 * srgb_to_lin(blur[..., 2])
    flat = blur.reshape(-1, 3)
    order = np.argsort(blurY.reshape(-1))
    bright = flat[order[int(len(order) * 0.95)]]
    dark = flat[order[int(len(order) * 0.05)]]

    def zone(x0, y0, x1, y1):
        gh, gw = blurY.shape
        return float(blurY[int(y0 * gh):max(int(y0 * gh) + 1, int(y1 * gh)), int(x0 * gw):max(int(x0 * gw) + 1, int(x1 * gw))].mean())
    zones = {
        "bar": zone(0, 1 - 38 / 1080, 1, 1),
        "drawer": zone(1 - 396 / 1920, 0, 1, 1),
        "notify": zone(1 - 368 / 1920, 0, 1, 0.33),
        "center": zone(0.33, 0.2, 0.66, 0.6),
    }

    # Salience-weighted OKLCH hue clustering
    mask = (C > 0.035) & (L > 0.16) & (L < 0.97)
    nb = 72
    hist = np.zeros(nb)
    if mask.any():
        w = (C[mask] ** 1.65) * np.clip((L[mask] - 0.14) / 0.30, 0.15, 1.0)
        np.add.at(hist, (Hh[mask] / (360 / nb)).astype(int) % nb, w)
    k = np.exp(-0.5 * (np.arange(-6, 7) / 2.0) ** 2)
    sm = np.array([sum(hist[(i + j) % nb] * k[j + 6] for j in range(-6, 7)) for i in range(nb)])
    peaks = []
    if sm.max() > 0:
        cand = [i for i in range(nb) if sm[i] >= sm[(i - 1) % nb] and sm[i] >= sm[(i + 1) % nb] and sm[i] > 0]
        cand.sort(key=lambda i: -sm[i])
        for i in cand:
            hc = (i + 0.5) * 360 / nb
            if sm[i] < 0.05 * sm.max():
                break
            if all(hue_dist(hc, p["h"]) >= 36 for p in peaks):
                diff = np.abs(Hh - hc)
                diff = np.minimum(diff, 360 - diff)
                sel = mask & (diff < 22)
                if not sel.any():
                    continue
                ws = C[sel] * (np.clip(L[sel], 0.25, 1.0) ** 2.0)
                ang = np.radians(Hh[sel])
                hm = (math.degrees(math.atan2((np.sin(ang) * ws).sum(), (np.cos(ang) * ws).sum())) + 360) % 360
                peaks.append({
                    "h": round(hm, 1),
                    "c": round(float(np.percentile(C[sel], 88)), 4),
                    "l": round(float(np.median(L[sel])), 3),
                    "share": round(float(sel.mean()), 4),
                    "score": round(float(sm[i] / sm.max()), 3),
                })
            if len(peaks) >= 4:
                break
    mean_lab = lab.reshape(-1, 3).mean(axis=0)
    mean_h = (math.degrees(math.atan2(mean_lab[2], mean_lab[1])) + 360) % 360
    for p in peaks:
        p["hex"] = to_hex(lch_to_srgb(min(max(p["l"], 0.48), 0.78), p["c"], p["h"]))
    return {
        "w": W, "h": H,
        "meanY": round(float(Y.mean()), 3),
        "p95Y": round(float(np.percentile(Y, 95)), 3),
        "p05Y": round(float(np.percentile(Y, 5)), 3),
        "meanHue": round(mean_h, 1),
        "meanChroma": round(float(np.hypot(mean_lab[1], mean_lab[2])), 4),
        "peaks": peaks,
        "zones": {k2: round(v, 3) for k2, v in zones.items()},
        "_bright": bright, "_dark": dark,
    }

# ---------------------------------------------------------------- derivation
def neutral_chroma_for_hue(base_nc, hue):
    """Warm hues (red/orange/yellow/olive 10°..125°) read as muddy brown in dark neutrals;
    clamp them tighter so obsidian surfaces stay surgical and mineral."""
    if 10 <= hue <= 125:
        return base_nc * 0.42
    if 125 < hue <= 165:
        return base_nc * 0.60
    return base_nc

def derive(spec, polarity, info):
    hs = spec["hs"]
    nc = neutral_chroma_for_hue(spec["neutral_c"], hs)
    dark = polarity == "dark"
    if dark:
        # True architectural obsidian / graphite (Tone ~8–14) with whisper hue resonance
        base = lch_to_srgb(0.155, nc, hs)
        elev = lch_to_srgb(0.215, nc * 1.35, hs)
        worst = info["_bright"]
        a_blur = float(np.clip(0.79 + 0.08 * (rel_lum(worst) ** 0.75), 0.79, 0.86))
    else:
        # Cold mineral drafting paper (Tone ~95–97), never yellowed cream
        base = lch_to_srgb(0.968, nc * 0.55, hs)
        elev = lch_to_srgb(0.926, nc * 0.90, hs)
        worst = info["_dark"]
        a_blur = float(np.clip(0.83 + 0.07 * (1 - rel_lum(worst)), 0.83, 0.90))
    a_matte = 0.985

    eff_base = over(base, worst, a_blur)
    eff_elev = over(elev, eff_base, a_blur)
    def worst_bg(s):
        return min(contrast(s, eff_base), contrast(s, eff_elev))

    d = 1 if dark else -1
    def tone(h, C, L0, target):
        L = L0
        for _ in range(220):
            s = lch_to_srgb(L, C, h)
            if worst_bg(s) >= target:
                return s
            L += 0.004 * d
            if not (0.04 < L < 0.99):
                break
        return lch_to_srgb(max(0.04, min(0.99, L)), C, h)

    if dark:
        vivid = tone(spec["hv"], spec["cv"], 0.67, 5.4)
        sec   = tone(spec["h2"], spec["c2"], 0.70, 5.2)
        ter   = tone(spec["h3"], spec["c3"], 0.68, 5.2)
        soft  = tone(spec["hv"], spec["cs_dark"], 0.87, 9.0)
        tp = tone(hs, min(nc, 0.004), 0.965, 13.0)
        ts = tone(hs, min(nc * 1.2, 0.007), 0.80, 7.0)
        tm = tone(hs, min(nc * 1.4, 0.009), 0.65, 4.7)
    else:
        vivid = tone(spec["hv"], spec["cv"], 0.53, 4.8)
        sec   = tone(spec["h2"], spec["c2"], 0.52, 4.8)
        ter   = tone(spec["h3"], spec["c3"], 0.52, 4.8)
        soft  = lch_to_srgb(0.915, spec["cs_light"], spec["hv"])
        tp = tone(hs, min(nc * 1.2, 0.006), 0.20, 13.0)
        ts = tone(hs, min(nc * 1.4, 0.010), 0.41, 7.0)
        tm = tone(hs, min(nc * 1.5, 0.012), 0.54, 4.7)

    hair = mix(elev, tp, 0.16 if dark else 0.15)
    strong = mix(elev, tp, 0.36 if dark else 0.42)
    black = lch_to_srgb(0.14, 0.004, hs)
    white = lch_to_srgb(0.99, 0.002, hs)
    on_vivid = black if contrast(black, vivid) >= contrast(white, vivid) else white

    return {
        "sig-vivid": to_hex(vivid),
        "sig-soft": to_hex(soft),
        "sig-secondary": to_hex(sec),
        "sig-tertiary": to_hex(ter),
        "surface-base": to_hex(base),
        "surface-elevated": to_hex(elev),
        "text-primary": to_hex(tp),
        "text-secondary": to_hex(ts),
        "text-muted": to_hex(tm),
        "border-hairline": to_hex(hair),
        "border-strong": to_hex(strong),
        "on-vivid": to_hex(on_vivid),
        "alpha-blur": round(a_blur, 3),
        "alpha-matte": a_matte,
        "contrast": {
            "text": round(worst_bg(tp), 2),
            "secondary": round(worst_bg(ts), 2),
            "muted": round(worst_bg(tm), 2),
            "vivid": round(worst_bg(vivid), 2),
            "tertiary": round(worst_bg(ter), 2),
            "onVivid": round(contrast(on_vivid, vivid), 2),
        },
    }

def schemes_for(info):
    pk = info["peaks"]
    if not pk:
        pk = [{"h": info["meanHue"], "c": 0.08, "l": 0.55, "share": 1, "score": 1}]
    p1 = max(pk, key=lambda p: p["score"] * (0.55 + min(p["c"], 0.26) * 2.4))
    rest = [p for p in pk if p is not p1]
    p2 = max(rest, key=lambda p: p["score"]) if rest else None
    rest2 = [p for p in rest if p is not p2 and hue_dist(p["h"], p1["h"]) >= 42 and (p2 is None or hue_dist(p["h"], p2["h"]) >= 42)]
    p3 = max(rest2, key=lambda p: p["score"]) if rest2 else None

    h1 = p1["h"]
    h2 = p2["h"] if p2 else (h1 + 42) % 360
    h3 = p3["h"] if p3 else (h1 + 175) % 360
    if hue_dist(h3, h1) < 42 or hue_dist(h3, h2) < 32:
        h3 = (h1 + 165) % 360
    # Ensure tertiary reads clearly as alert/signal (push away from near-identical vivid)
    c1 = float(np.clip(p1["c"] * 1.18, 0.145, 0.24))
    c2 = float(np.clip((p2["c"] if p2 else p1["c"]) * 1.0, 0.10, 0.175))

    specs = [
        ("vivid", "VIVID", "主鲜艳方案 · dominant hue at precision signal chroma",
         dict(hv=h1, cv=c1, h2=h2, c2=c2 * 0.88, h3=h3, c3=0.16, hs=h1, cs_dark=0.032, cs_light=0.045, neutral_c=0.0085)),
        ("adjacent", "ADJACENT", "邻近次色方案 · secondary hue promoted, primary demoted",
         dict(hv=(h2 if p2 and hue_dist(h2, h1) >= 25 else (h1 + 36) % 360),
              cv=float(np.clip(c2 * 1.22, 0.13, 0.20)),
              h2=h1, c2=c1 * 0.72,
              h3=(h3 if hue_dist(h3, h2) >= 42 else (h2 + 155) % 360),
              c3=0.15, hs=(h2 if p2 and hue_dist(h2, h1) >= 25 else (h1 + 36) % 360),
              cs_dark=0.028, cs_light=0.04, neutral_c=0.0075)),
        ("industrial", "INDUSTRIAL", "极克制工业方案 · low-chroma steel accent + amber/red alarm",
         dict(hv=h1, cv=0.088, h2=h1, c2=0.038,
              h3=(68.0 if hue_dist(h1, 68) > 48 else 26.0), c3=0.165,
              hs=h1, cs_dark=0.014, cs_light=0.020, neutral_c=0.003)),
    ]
    res = []
    for key, name, note, spec in specs:
        res.append({
            "key": key, "name": name, "note": note,
            "src": {"hv": round(spec["hv"], 1), "cv": round(spec["cv"], 3), "h2": round(spec["h2"], 1), "h3": round(spec["h3"], 1)},
            "dark": derive(spec, "dark", info),
            "light": derive(spec, "light", info),
        })
    return res

def presets(neutral_info):
    P = [
        ("obsidian", "OBSIDIAN SIGNAL", "静态工业预设 · surgical cyan signal on cold obsidian",
         dict(hv=212, cv=0.145, h2=255, c2=0.095, h3=45, c3=0.17, hs=245, cs_dark=0.026, cs_light=0.038, neutral_c=0.007)),
        ("chalk", "CHALK MONO", "静态单色预设 · pure achromatic graphite + vermilion alarm",
         dict(hv=250, cv=0.012, h2=250, c2=0.0, h3=27, c3=0.185, hs=250, cs_dark=0.0, cs_light=0.0, neutral_c=0.0)),
    ]
    return [{
        "key": key, "name": name, "note": note,
        "src": {"hv": spec["hv"], "cv": spec["cv"], "h2": spec["h2"], "h3": spec["h3"]},
        "dark": derive(spec, "dark", neutral_info),
        "light": derive(spec, "light", neutral_info),
    } for key, name, note, spec in P]

def main():
    os.makedirs(THUMB_DIR, exist_ok=True)
    files = sorted(f for f in os.listdir(WALL_DIR) if f.lower().endswith((".jpg", ".jpeg", ".png", ".webp")))
    base_names = [b[0] for b in BASELINE]
    ordered = base_names + [f for f in files if f not in base_names]
    walls = []
    for i, f in enumerate(ordered):
        p = os.path.join(WALL_DIR, f)
        if not os.path.exists(p):
            print("missing", f, file=sys.stderr); continue
        info = analyse(p)
        stem = os.path.splitext(f)[0]
        th = Image.open(p).convert("RGB")
        th.thumbnail((420, 420), Image.LANCZOS)
        th.save(os.path.join(THUMB_DIR, stem + ".jpg"), quality=88)
        bl = next((b for b in BASELINE if b[0] == f), None)
        label = bl[1] if bl else stem.replace("pexels-", "").replace("wallhaven-", "WH ").split("-")[0].upper()[:14]
        wid = f"W{i + 1:02d}"
        entry = {
            "id": wid, "file": f, "path": "../../../Wallpapers/" + f, "thumb": "assets/thumbs/" + stem + ".jpg",
            "label": label, "mood": bl[2] if bl else "library wallpaper", "baseline": bool(bl),
            **{k: v for k, v in info.items() if not k.startswith("_")},
            "schemes": schemes_for(info),
        }
        walls.append(entry)
    neutral = {"_bright": np.array([0.92, 0.92, 0.92]), "_dark": np.array([0.04, 0.04, 0.05])}
    data = {
        "version": "0.2.0-stage1",
        "generated": datetime.datetime.now().isoformat(timespec="seconds"),
        "engine": "OKLCH tone-locked derivation · warm-neutral de-mudding · worst-case blur contrast guard",
        "targets": {"text": 13.0, "secondary": 7.0, "muted": 4.7, "vivid": "5.4 dark / 4.8 light", "tertiary": "5.2 dark / 4.8 light"},
        "wallpapers": walls,
        "presets": presets(neutral),
    }
    with open(OUT_JS, "w") as fh:
        fh.write("/* GENERATED by tools/extract_chroma.py — do not hand-edit. */\n")
        fh.write("window.SIGV_CHROMA = ")
        json.dump(data, fh, ensure_ascii=False, indent=1)
        fh.write(";\n")
    for w in walls[:6]:
        td = w["schemes"][0]["dark"]; tl = w["schemes"][0]["light"]
        print(f"{w['id']} {w['label']:14s} D[base={td['surface-base']} elev={td['surface-elevated']} viv={td['sig-vivid']} tx={td['contrast']['text']}] L[base={tl['surface-base']} viv={tl['sig-vivid']} tx={tl['contrast']['text']}]")

if __name__ == "__main__":
    main()
