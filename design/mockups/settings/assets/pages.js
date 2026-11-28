/* ==========================================================================
   SIGV // Stage 3 — All 11 Settings Domain Renderers & Native SIGV Controls
   Zero native <input type="range"> or browser <select>.
   Every control uses SIGV's 0px architectural grammar:
     - 42px / 34px Recessed Meter Faders (.mfader) with drag + wheel support
     - 0px Square Switches (.sw0)
     - Equal-width Segmented Rails (.seg0)
     - Custom 0px Dropdowns (.sel0)
     - Per-setting modification tracking (2px sig-secondary bar + ↺ reset)
   ========================================================================== */
(function () {
  'use strict';

  const S = window.SIGV_STATE;
  const CL = window.SIGV_CHROMA_LIVE;
  const ME = window.SIGV_MOTION;
  const esc = S.escapeHtml;

  /* ---------------------------------------------------------------- Native SIGV Control Builders */
  function modWrap(keyPath, targetId, innerHtml, extraCls) {
    const mod = keyPath && S.isKeyMod(keyPath);
    const tid = targetId ? ` id="t-${targetId}"` : '';
    const kattr = keyPath ? ` data-mod-key="${keyPath}"` : '';
    return `<div class="ctrl-item ${mod ? 'is-mod' : ''} ${extraCls || ''}"${tid}${kattr}>${innerHtml}</div>`;
  }

  function resetBtnHtml(keyPath) {
    if (!keyPath) return '';
    return `<button class="reset-one" type="button" data-reset-key="${keyPath}" title="Reset to default">↺</button>`;
  }

  function renderSwitchRow(opts) {
    const val = S.getByPath(S.state, opts.key);
    const mod = S.isKeyMod(opts.key);
    const inner = `
      <div class="hrow ${opts.compact ? 'compact' : ''}">
        <div class="hrow-l">
          ${opts.ic ? `<span style="color:var(--tx2)">${S.icon(opts.ic, 15)}</span>` : ''}
          <div class="hrow-txt">
            <div class="hrow-name">${esc(opts.name)}${opts.badge ? ` <span class="tag0 ${opts.badgeCls || ''}">${esc(opts.badge)}</span>` : ''}</div>
            ${opts.desc ? `<div class="hrow-desc">${esc(opts.desc)}</div>` : ''}
          </div>
        </div>
        <div class="hrow-r">
          ${resetBtnHtml(opts.key)}
          <button class="sw0 ${val ? 'on' : ''} ${opts.warn ? 'warn' : ''}" type="button"
                  role="switch" aria-checked="${val}" data-sw-key="${opts.key}">
            <span class="sw-knob"></span>
          </button>
        </div>
      </div>`;
    return modWrap(opts.key, opts.target, inner);
  }

  function renderSegRow(opts) {
    const val = String(S.getByPath(S.state, opts.key));
    const btns = opts.options.map(o => {
      const ov = String(o.val);
      return `<button type="button" class="${val === ov ? 'on' : ''}" data-seg-key="${opts.key}" data-seg-val="${esc(ov)}" data-seg-num="${typeof o.val === 'number' ? '1' : '0'}">${esc(o.label)}</button>`;
    }).join('');
    const inner = `
      <div class="hrow" style="flex-wrap:wrap;gap:10px">
        <div class="hrow-l" style="min-width:190px">
          <div class="hrow-txt">
            <div class="hrow-name">${esc(opts.name)}</div>
            ${opts.desc ? `<div class="hrow-desc">${esc(opts.desc)}</div>` : ''}
          </div>
        </div>
        <div class="hrow-r" style="flex:0 1 auto">
          ${resetBtnHtml(opts.key)}
          <div class="seg0">${btns}</div>
        </div>
      </div>`;
    return modWrap(opts.key, opts.target, inner);
  }

  function renderSelectRow(opts) {
    const val = S.getByPath(S.state, opts.key);
    const cur = opts.options.find(o => String(o.val) === String(val)) || opts.options[0];
    const menu = opts.options.map(o => {
      const on = String(o.val) === String(val);
      return `<button class="sel0-opt ${on ? 'on' : ''}" type="button"
                data-sel-key="${opts.key}" data-sel-val="${esc(String(o.val))}"
                data-sel-num="${typeof o.val === 'number' ? '1' : '0'}">
                <span>${esc(o.label)}</span>
                ${o.meta ? `<span class="mono" style="font-size:10px;color:var(--tx3)">${esc(o.meta)}</span>` : ''}
              </button>`;
    }).join('');
    const inner = `
      <div class="hrow">
        <div class="hrow-l">
          <div class="hrow-txt">
            <div class="hrow-name">${esc(opts.name)}</div>
            ${opts.desc ? `<div class="hrow-desc">${esc(opts.desc)}</div>` : ''}
          </div>
        </div>
        <div class="hrow-r">
          ${resetBtnHtml(opts.key)}
          <div class="sel0">
            <button class="sel0-btn" type="button" data-sel-toggle="1">
              <span class="ell">${esc(cur ? cur.label : val)}</span>
              ${S.icon('chevDown', 12)}
            </button>
            <div class="sel0-menu">${menu}</div>
          </div>
        </div>
      </div>`;
    return modWrap(opts.key, opts.target, inner);
  }

  function renderFader(opts) {
    const raw = Number(S.getByPath(S.state, opts.key));
    const min = opts.min != null ? opts.min : 0;
    const max = opts.max != null ? opts.max : 100;
    const step = opts.step != null ? opts.step : 1;
    const pct = Math.max(0, Math.min(100, ((raw - min) / (max - min)) * 100));
    const muted = opts.muteKey ? !!S.getByPath(S.state, opts.muteKey) : false;
    const isOver = !muted && opts.overThreshold != null && raw > opts.overThreshold;
    const dispVal = muted
      ? 'MUTE'
      : (opts.format ? opts.format(raw) : `${raw}${opts.unit || ''}`);
    const cls = [
      'mfader',
      opts.compact ? 'sm' : '',
      opts.tone === 'sec' ? 'sec' : '',
      isOver ? 'over' : '',
      muted ? 'muted' : '',
    ].filter(Boolean).join(' ');

    const icName = muted && opts.muteIcon ? opts.muteIcon : opts.ic;
    const icHtml = icName
      ? (opts.muteKey
          ? `<button class="mf-ic-btn" type="button" data-fader-mute="${opts.muteKey}" title="Toggle Mute">${S.icon(icName, 15)}</button>`
          : `<span style="color:var(--tx2)">${S.icon(icName, 15)}</span>`)
      : '';

    const inner = `
      <div style="display:flex;align-items:center;gap:6px">
        <div class="${cls}" data-fader-key="${opts.key}" data-min="${min}" data-max="${max}" data-step="${step}"
             data-unit="${esc(opts.unit || '')}" data-over="${opts.overThreshold != null ? opts.overThreshold : ''}"
             data-fmt="${opts.fmtType || ''}">
          <div class="mf-head">
            ${icHtml}
            <div class="mf-head-txt">
              <span class="mf-lbl">${esc(opts.label)}</span>
              ${opts.sub && !opts.compact ? `<span class="mf-sub">${esc(opts.sub)}</span>` : ''}
            </div>
          </div>
          <div class="mf-track">
            <div class="mf-fill" style="width:${muted ? 0 : pct.toFixed(1)}%"></div>
            <div class="mf-ticks"></div>
          </div>
          <div class="mf-val-box">
            <span class="mf-val num">${esc(dispVal)}</span>
          </div>
        </div>
        ${resetBtnHtml(opts.key)}
      </div>`;
    return modWrap(opts.key, opts.target, inner);
  }

  /* ---------------------------------------------------------------- PAGE 01: NETWORK */
  function renderNetwork() {
    const net = S.state.network;
    const sub = S.ui.subTab.network || 'wifi';
    const activeW = S.ui.wifiNetworks.find(w => w.ssid === net.activeSsid);

    let html = `
      <div class="hero-card">
        <div style="min-width:0">
          <div style="display:flex;align-items:center;gap:9px">
            <span class="reg ${net.wifiEnabled ? '' : 'ter'}"></span>
            <span class="hero-metric sm">${net.wifiEnabled ? esc(net.activeSsid || 'Disconnected') : 'Wi-Fi Radio Off'}</span>
            ${net.wifiEnabled && activeW ? `<span class="tag0 v">${esc(activeW.sec)}</span>` : ''}
            ${net.tailscale ? `<span class="tag0 sec">TAILSCALE · ${esc(net.tsExitNode)}</span>` : ''}
          </div>
          <div class="hero-sub mono">${net.wifiEnabled && activeW ? `${activeW.band} · ${activeW.rate} · IPv4 192.168.1.42 · GW 192.168.1.1` : 'Ethernet fallback enp4s0 ready · 2.5GbE'}</div>
        </div>
        <div style="display:flex;align-items:center;gap:10px;flex:none">
          <div class="sig-bars" aria-hidden="true">
            ${[1, 2, 3, 4].map(i => `<b class="${net.wifiEnabled && activeW && activeW.sig >= i ? 'on' : ''}"></b>`).join('')}
          </div>
          <button class="btn0 ${S.ui.wifiScanActive ? 'pri' : ''}" type="button" data-act="wifi-scan">
            ${S.icon('sync', 13)} ${S.ui.wifiScanActive ? 'Scanning…' : 'Scan'}
          </button>
        </div>
      </div>`;

    if (sub === 'wifi') {
      html += `
        <div class="sec-block">
          <div class="sec-head"><span class="sh-title">WIRELESS ADAPTER</span><span class="sh-meta">wlp0s20f3 · Intel AX210</span></div>
          <div class="hlist">
            ${renderSwitchRow({ key: 'network.wifiEnabled', target: 'net-wifi-radio', ic: 'wifi', name: 'Wi-Fi Radio', desc: 'Enable 802.11ax wireless interface (Zero-Poll when idle)' })}
          </div>
        </div>
        <div class="sec-block" id="t-net-wifi-list">
          <div class="sec-head"><span class="sh-title">AVAILABLE NETWORKS</span><span class="sh-meta">${S.ui.wifiNetworks.length} VISIBLE</span></div>
          <div class="hlist">
            ${S.ui.wifiNetworks.map(w => {
              const isConn = net.wifiEnabled && net.activeSsid === w.ssid;
              const showP = S.ui.wifiShowPass === w.ssid;
              return `
                <div class="hrow">
                  <div class="hrow-l">
                    <div class="sig-bars">${[1, 2, 3, 4].map(i => `<b class="${w.sig >= i ? 'on' : ''}"></b>`).join('')}</div>
                    <div class="hrow-txt">
                      <div class="hrow-name">
                        ${esc(w.ssid)}
                        ${isConn ? '<span class="tag0 v">CONNECTED</span>' : ''}
                        <span class="tag0">${esc(w.sec)}</span>
                        ${w.saved ? '<span class="tag0">SAVED</span>' : ''}
                      </div>
                      <div class="hrow-desc mono">${esc(w.band)} · ${esc(w.rate)}${showP && w.pass ? ` · PASS: <strong style="color:var(--v)">${esc(w.pass)}</strong>` : ''}</div>
                    </div>
                  </div>
                  <div class="hrow-r">
                    ${w.saved && w.pass ? `<button class="btn0 sm" type="button" data-act="wifi-pass" data-ssid="${esc(w.ssid)}">${showP ? 'Hide Pass' : 'Password'}</button>` : ''}
                    ${w.saved && !isConn ? `<button class="btn0 sm warn" type="button" data-act="wifi-forget" data-ssid="${esc(w.ssid)}">Forget</button>` : ''}
                    <button class="btn0 sm ${isConn ? '' : 'pri'}" type="button" data-act="wifi-conn" data-ssid="${esc(w.ssid)}" ${!net.wifiEnabled ? 'disabled' : ''}>
                      ${isConn ? 'Disconnect' : 'Connect'}
                    </button>
                  </div>
                </div>`;
            }).join('')}
          </div>
        </div>`;
    } else if (sub === 'eth') {
      html += `
        <div class="sec-block">
          <div class="sec-head"><span class="sh-title">WIRED INTERFACE</span><span class="sh-meta">enp4s0 · 2500 Mbps Full-Duplex</span></div>
          <div class="hlist">
            ${renderSegRow({
              key: 'network.ethMode', target: 'net-eth-mode', name: 'IPv4 Method',
              desc: 'Automatic DHCP lease or static address assignment',
              options: [{ val: 'dhcp', label: 'DHCP Auto' }, { val: 'static', label: 'Static IPv4' }],
            })}
            ${modWrap('network.ethIp', null, `
              <div class="hrow">
                <div class="hrow-l"><div class="hrow-txt"><div class="hrow-name">IPv4 Address / CIDR</div><div class="hrow-desc">Active address on wired link</div></div></div>
                <div class="hrow-r" style="width:220px">${resetBtnHtml('network.ethIp')}<input class="inp0 mono" data-inp-key="network.ethIp" value="${esc(net.ethIp)}"></div>
              </div>`)}
            ${modWrap('network.ethDns', null, `
              <div class="hrow">
                <div class="hrow-l"><div class="hrow-txt"><div class="hrow-name">DNS Resolvers</div><div class="hrow-desc">Comma-separated DoT / standard servers</div></div></div>
                <div class="hrow-r" style="width:220px">${resetBtnHtml('network.ethDns')}<input class="inp0 mono" data-inp-key="network.ethDns" value="${esc(net.ethDns)}"></div>
              </div>`)}
            ${renderSegRow({
              key: 'network.ethMtu', name: 'Interface MTU', desc: 'Maximum transmission unit in bytes',
              options: [{ val: 1420, label: '1420 (WG)' }, { val: 1500, label: '1500 (Std)' }, { val: 9000, label: '9000 (Jumbo)' }],
            })}
          </div>
        </div>`;
    } else if (sub === 'vpn') {
      html += `
        <div class="sec-block">
          <div class="sec-head"><span class="sh-title">TAILSCALE MESH VPN</span><span class="sh-meta">100.84.21.9 · DERP HKG 18ms</span></div>
          <div class="hlist">
            ${renderSwitchRow({ key: 'network.tailscale', target: 'net-vpn-ts', ic: 'vpn', name: 'Tailscale Daemon', desc: 'Zero-config WireGuard mesh across personal nodes', badge: net.tailscale ? 'UP' : 'DOWN', badgeCls: net.tailscale ? 'v' : '' })}
            ${renderSelectRow({
              key: 'network.tsExitNode', name: 'Exit Node', desc: 'Route egress traffic through a Tailscale peer',
              options: [
                { val: 'None', label: 'Direct (No Exit Node)', meta: 'Local' },
                { val: 'HK-Edge-01', label: 'HK-Edge-01', meta: '18ms' },
                { val: 'JP-Tokyo-02', label: 'JP-Tokyo-02', meta: '42ms' },
                { val: 'US-West-01', label: 'US-West-01', meta: '134ms' },
              ],
            })}
            ${renderSwitchRow({ key: 'network.tsMagicDns', name: 'MagicDNS Resolution', desc: 'Resolve tailnet hostnames automatically' })}
          </div>
        </div>
        <div class="sec-block" id="t-net-vpn-wg">
          <div class="sec-head"><span class="sh-title">WIREGUARD KERNEL TUNNELS</span><span class="sh-meta">wg-quick systemd units</span></div>
          <div class="hlist">
            ${renderSwitchRow({ key: 'network.wgHome', ic: 'vpn', name: 'wg0-home', desc: 'Home NAS & Lab Subnet · 10.20.0.0/24 · Last handshake 2h ago' })}
            ${renderSwitchRow({ key: 'network.wgWork', ic: 'vpn', name: 'wg1-work', desc: 'Build Cluster Tunnel · 10.64.0.0/16 · Handshake 14s ago', badge: net.wgWork ? 'ACTIVE' : '', badgeCls: 'sec' })}
          </div>
        </div>`;
    } else {
      html += `
        <div class="sec-block">
          <div class="sec-head"><span class="sh-title">SYSTEM PROXY</span><span class="sh-meta">ENV &amp; XDG PORTAL EXPORT</span></div>
          <div class="hlist">
            ${renderSegRow({
              key: 'network.proxyMode', target: 'net-proxy-mode', name: 'Proxy Mode',
              desc: 'Traffic routing mode synced with Clash tray daemon',
              options: [{ val: 'off', label: 'Direct Off' }, { val: 'rule', label: 'Clash Rule' }, { val: 'manual', label: 'Manual' }],
            })}
            ${modWrap('network.proxyHttp', null, `
              <div class="hrow">
                <div class="hrow-l"><div class="hrow-txt"><div class="hrow-name">HTTP Proxy</div><div class="hrow-desc">Exported as http_proxy / https_proxy</div></div></div>
                <div class="hrow-r" style="width:210px">${resetBtnHtml('network.proxyHttp')}<input class="inp0 mono" data-inp-key="network.proxyHttp" value="${esc(net.proxyHttp)}"></div>
              </div>`)}
            ${modWrap('network.proxySocks', null, `
              <div class="hrow">
                <div class="hrow-l"><div class="hrow-txt"><div class="hrow-name">SOCKS5 Proxy</div><div class="hrow-desc">Exported as all_proxy</div></div></div>
                <div class="hrow-r" style="width:210px">${resetBtnHtml('network.proxySocks')}<input class="inp0 mono" data-inp-key="network.proxySocks" value="${esc(net.proxySocks)}"></div>
              </div>`)}
            ${modWrap('network.proxyBypass', null, `
              <div class="hrow">
                <div class="hrow-l"><div class="hrow-txt"><div class="hrow-name">Bypass Hosts (NO_PROXY)</div><div class="hrow-desc">Local &amp; private subnets excluded from proxy</div></div></div>
                <div class="hrow-r" style="width:260px">${resetBtnHtml('network.proxyBypass')}<input class="inp0 mono" data-inp-key="network.proxyBypass" value="${esc(net.proxyBypass)}"></div>
              </div>`)}
          </div>
        </div>`;
    }
    return html;
  }

  /* ---------------------------------------------------------------- PAGE 02: BLUETOOTH */
  function renderBluetooth() {
    const bt = S.state.bluetooth;
    const activeCnt = bt.devices.filter(d => d.connected).length;
    return `
      <div class="sec-block" id="t-bt-radio">
        <div class="sec-head"><span class="sh-title">BLUEZ ADAPTER · hci0</span><span class="sh-meta">${activeCnt} CONNECTED · ZERO-IDLE SCAN</span></div>
        <div class="hlist">
          ${renderSwitchRow({ key: 'bluetooth.enabled', ic: 'bt', name: 'Bluetooth Radio', desc: 'Intel AX210 Bluetooth 5.3 controller' })}
          ${renderSwitchRow({ key: 'bluetooth.discoverable', name: 'Discoverable Mode', desc: 'Allow nearby hosts to see "sigv-workstation" for 120s' })}
        </div>
      </div>

      <div class="sec-block">
        <div class="sec-head">
          <span class="sh-title">PAIRED &amp; CONNECTED DEVICES</span>
          <button class="btn0 sm ${S.ui.btScanActive ? 'pri' : ''}" type="button" data-act="bt-scan" ${!bt.enabled ? 'disabled' : ''}>
            ${S.icon('sync', 12)} ${S.ui.btScanActive ? 'Discovering…' : 'Scan Nearby'}
          </button>
        </div>
        <div class="hlist">
          ${bt.devices.map((d, idx) => {
            const sel = S.ui.selectedBtId === d.id;
            const codecBtns = d.codecs.length
              ? `<div class="seg0" style="min-height:24px">${d.codecs.map(c => `<button type="button" class="${d.codec === c ? 'on' : ''}" data-bt-codec="${idx}" data-codec-val="${c}" style="padding:3px 7px;font-size:10px" class="mono">${c}</button>`).join('')}</div>`
              : `<span class="tag0">${esc(d.codec)}</span>`;
            const keyPath = `bluetooth.devices.${idx}`;
            return modWrap(keyPath, d.id === 'xm5' ? 'bt-xm5' : null, `
              <div class="hrow" data-bt-select="${d.id}" style="cursor:pointer;${sel ? 'background:var(--elev-sub);' : ''}">
                <div class="hrow-l">
                  <span class="reg sm ${d.connected ? '' : 'sec'}" style="${d.connected ? '' : 'opacity:0.35'}"></span>
                  <div class="hrow-txt">
                    <div class="hrow-name">
                      ${esc(d.name)}
                      ${d.connected ? '<span class="tag0 v">CONNECTED</span>' : '<span class="tag0">PAIRED</span>'}
                    </div>
                    <div class="hrow-desc mono">${esc(d.kind)} · ${esc(d.profile)}</div>
                  </div>
                </div>
                <div class="hrow-r">
                  <div class="bt-bat">
                    <div class="bt-bat-trough"><b style="width:${d.battery}%"></b></div>
                    <span>${d.battery}%</span>
                  </div>
                  ${codecBtns}
                  <button class="btn0 sm ${d.connected ? '' : 'pri'}" type="button" data-bt-toggle="${idx}" ${!bt.enabled ? 'disabled' : ''}>
                    ${d.connected ? 'Disconnect' : 'Connect'}
                  </button>
                  <button class="btn0 sm warn" type="button" data-bt-remove="${idx}" title="Remove device">×</button>
                </div>
              </div>`);
          }).join('')}
        </div>
      </div>

      <div class="sec-block" id="t-bt-nearby">
        <div class="sec-head"><span class="sh-title">AVAILABLE NEARBY DEVICES</span><span class="sh-meta">${S.ui.btNearby.length} FOUND</span></div>
        <div class="hlist">
          ${S.ui.btNearby.length ? S.ui.btNearby.map((d, idx) => `
            <div class="hrow compact">
              <div class="hrow-l">
                <span style="color:var(--tx3)">${S.icon('bt', 14)}</span>
                <div class="hrow-txt">
                  <div class="hrow-name">${esc(d.name)} <span class="tag0">${esc(d.kind)}</span></div>
                  <div class="hrow-desc mono">${esc(d.mac)} · RSSI ${d.rssi} dBm</div>
                </div>
              </div>
              <div class="hrow-r">
                <button class="btn0 sm pri" type="button" data-bt-pair="${idx}" ${!bt.enabled ? 'disabled' : ''}>Pair</button>
              </div>
            </div>`).join('') : '<div class="hrow compact"><span class="hrow-desc mono">All discovered devices paired. Click Scan Nearby to refresh.</span></div>'}
        </div>
      </div>`;
  }

  /* ---------------------------------------------------------------- PAGE 03: AUDIO */
  function renderAudio() {
    const a = S.state.audio;
    const sinks = [
      { val: 'speakers', label: 'Built-in Speakers (ALC295)', meta: 'Analog' },
      { val: 'xm5',      label: 'Sony WH-1000XM5 (LDAC)',     meta: 'BT 990k' },
      { val: 'hdmi',     label: 'DP-1 LG UltraGear Audio',    meta: 'HDMI' },
      { val: 'dac',      label: 'Topping E30 II USB DAC',     meta: '32-bit' },
    ];
    const sources = [
      { val: 'array-mic', label: 'Built-in Digital Array Mic', meta: '48kHz' },
      { val: 'mv7',       label: 'Shure MV7 USB Podcast Mic',  meta: 'USB' },
      { val: 'xm5-hfp',   label: 'WH-1000XM5 Hands-Free',      meta: 'mSBC' },
    ];
    const latMs = ((a.quantum / a.sampleRate) * 1000).toFixed(2);
    return `
      <div class="sec-block">
        <div class="sec-head"><span class="sh-title">OUTPUT SINK</span><span class="sh-meta">PIPEWIRE 1.4 · &gt;90% OVERDRIVE GUARD</span></div>
        <div class="hlist">
          ${renderSelectRow({ key: 'audio.outputId', name: 'Active Output Device', desc: 'Default PipeWire playback sink', options: sinks })}
        </div>
        ${renderFader({
          key: 'audio.outVol', muteKey: 'audio.outMuted', target: 'aud-out-vol',
          ic: 'vol', muteIcon: 'mute', label: 'Master Output', sub: a.outVol > S.state.surfaces.osdOverdrive && !a.outMuted ? 'OVERDRIVE >90%' : 'Linear Cubic',
          min: 0, max: 100, step: 1, unit: '%', overThreshold: S.state.surfaces.osdOverdrive,
        })}
      </div>

      <div class="sec-block">
        <div class="sec-head"><span class="sh-title">INPUT CAPTURE &amp; LIVE LEVEL</span><span class="sh-meta">PAGE-SCOPED ZERO-POLL</span></div>
        <div class="hlist">
          ${renderSelectRow({ key: 'audio.inputId', name: 'Active Input Source', desc: 'Default PipeWire microphone capture', options: sources })}
        </div>
        ${renderFader({
          key: 'audio.inGain', muteKey: 'audio.inMuted', target: 'aud-in-gain',
          ic: 'mic', muteIcon: 'micoff', label: 'Microphone Gain', sub: a.rnnoise ? 'RNNoise Active' : 'Raw PCM',
          min: 0, max: 100, step: 1, unit: '%', tone: 'sec',
        })}
        <div class="mic-meter-box">
          <span class="mono" style="font-size:10px;color:var(--tx3);width:64px">INPUT LVL</span>
          <div class="mic-segs" id="audioMicSegs">${Array.from({ length: 28 }, () => '<i></i>').join('')}</div>
          <span class="mono" id="audioMicDb" style="font-size:10px;color:var(--tx2);width:54px;text-align:right">-24 dB</span>
        </div>
        <div class="hlist">
          ${renderSwitchRow({ key: 'audio.rnnoise', target: 'aud-rnnoise', ic: 'audio', name: 'RNNoise Neural Suppression', desc: 'Filter keyboard & fan noise via PipeWire filter-chain' })}
        </div>
      </div>

      <div class="sec-block" id="t-aud-streams">
        <div class="sec-head"><span class="sh-title">PER-APP MIXER STREAMS</span><span class="sh-meta">${a.streams.length} ACTIVE CLIENTS</span></div>
        <div style="border-top:1px solid var(--hair-soft)">
          ${a.streams.map((st, idx) => {
            const sinkOpts = sinks.map(sk => `<button class="sel0-opt ${st.sink === sk.val ? 'on' : ''}" type="button" data-stream-sink="${idx}" data-sink-val="${sk.val}">${esc(sk.label.split(' (')[0])}</button>`).join('');
            const curSink = sinks.find(sk => sk.val === st.sink) || sinks[0];
            return modWrap(`audio.streams.${idx}`, null, `
              <div class="stream-row">
                <div class="stream-app">
                  <span class="stream-ic">${S.icon(st.ic, 14)}</span>
                  <div class="hrow-txt">
                    <div class="hrow-name" style="font-size:12.5px">${esc(st.name)}</div>
                    <div class="hrow-desc mono" style="font-size:10px">${esc(st.state)}</div>
                  </div>
                </div>
                ${renderFader({
                  key: `audio.streams.${idx}.vol`, muteKey: `audio.streams.${idx}.muted`,
                  ic: 'vol', muteIcon: 'mute', label: 'Gain', compact: true,
                  min: 0, max: 100, step: 1, unit: '%', overThreshold: 95,
                })}
                <div class="sel0" style="min-width:0">
                  <button class="sel0-btn" type="button" data-sel-toggle="1" style="height:34px">
                    <span class="ell">${esc(curSink.label.split(' (')[0])}</span>
                    ${S.icon('chevDown', 11)}
                  </button>
                  <div class="sel0-menu">${sinkOpts}</div>
                </div>
              </div>`);
          }).join('')}
        </div>
      </div>

      <div class="sec-block" id="t-aud-quantum">
        <div class="sec-head"><span class="sh-title">PIPEWIRE PROFILE &amp; QUANTUM</span><span class="sh-meta">LATENCY ${latMs} ms</span></div>
        <div class="hlist">
          ${renderSegRow({
            key: 'audio.profile', name: 'Card Profile', desc: 'Audio node routing profile',
            options: [
              { val: 'Analog Stereo', label: 'Analog Stereo' },
              { val: 'Pro Audio', label: 'Pro Audio' },
              { val: 'IEC958', label: 'IEC958 Digital' },
            ],
          })}
          ${renderSegRow({
            key: 'audio.quantum', name: 'Clock Quantum', desc: 'Buffer size in samples (lower = less latency)',
            options: [
              { val: 64, label: '64' },
              { val: 128, label: '128' },
              { val: 256, label: '256' },
              { val: 512, label: '512' },
              { val: 1024, label: '1024' },
            ],
          })}
          ${renderSegRow({
            key: 'audio.sampleRate', name: 'Sample Rate', desc: 'PipeWire global clock frequency',
            options: [{ val: 48000, label: '48 kHz' }, { val: 96000, label: '96 kHz' }],
          })}
        </div>
      </div>`;
  }

  /* ---------------------------------------------------------------- PAGE 04: DISPLAYS */
  function renderDisplays() {
    const d = S.state.displays;
    const selIdx = Math.max(0, d.outputs.findIndex(o => o.id === S.ui.selectedDisplayId));
    const sel = d.outputs[selIdx];
    const edge = S.state.surfaces.barEdge;

    // Scale logical coordinates onto 16px orthogonal topology canvas
    const SCALE = 0.088;
    const OX = 46;
    const OY = 48;

    const monBlocks = d.outputs.map((o, idx) => {
      const [rw, rh] = o.res.split('x').map(Number);
      const rot = o.transform === '90' || o.transform === '270';
      const lw = Math.round((rot ? rh : rw) / o.scale);
      const lh = Math.round((rot ? rw : rh) / o.scale);
      const px = Math.round(OX + o.x * SCALE);
      const py = Math.round(OY + o.y * SCALE);
      const pw = Math.max(82, Math.round(lw * SCALE));
      const ph = Math.max(66, Math.round(lh * SCALE));
      const showBar = o.enabled && (
        d.barPolicy === 'all' ||
        (d.barPolicy === 'primary' && o.primary) ||
        (d.barPolicy === 'focus' && o.id === sel.id)
      );
      return `
        <div class="topo-mon ${o.id === sel.id ? 'sel' : ''} ${o.enabled ? '' : 'disabled'}"
             data-mon-idx="${idx}"
             style="left:${px}px;top:${py}px;width:${pw}px;height:${ph}px">
          <div class="topo-mon-top">
            <span class="topo-mon-name">
              ${o.primary ? '<span class="reg sm"></span>' : ''}
              ${esc(o.id)}
            </span>
            <span class="mono" style="font-size:9px;color:var(--tx3)">${o.scale}×</span>
          </div>
          <div class="topo-mon-mid">${esc(o.res)} · ${o.hz}Hz${o.vrr !== 'off' ? ' · VRR' : ''}</div>
          <div class="topo-mon-bot">
            <span>${o.x},${o.y}</span>
            <span>${o.enabled ? (o.primary ? 'PRIMARY' : 'EXT') : 'OFF'}</span>
          </div>
          ${showBar ? `<div class="topo-bar-ind ${edge}" title="sigv-bar mounted on ${edge}"></div>` : ''}
        </div>`;
    }).join('');

    return `
      <div class="sec-block" id="t-disp-canvas">
        <div class="sec-head">
          <span class="sh-title">NIRI MULTI-MONITOR TOPOLOGY</span>
          <span class="sh-meta">DRAG OUTPUTS TO ALIGN PHYSICAL COORDINATES</span>
        </div>
        <div class="topo-stage" id="topoStage" data-scale="${SCALE}" data-ox="${OX}" data-oy="${OY}">
          <div class="topo-hud">
            <span class="topo-hud-l">16PX ORTHOGONAL GRID · BAR EDGE: ${edge.toUpperCase()}</span>
            <div class="topo-hud-r">
              <button class="btn0 sm" type="button" data-act="disp-snap">Snap Align</button>
              <button class="btn0 sm" type="button" data-act="disp-id">Identify</button>
            </div>
          </div>
          ${monBlocks}
        </div>
      </div>

      <div class="sec-block">
        <div class="sec-head">
          <span class="sh-title">SELECTED OUTPUT · ${esc(sel.id)} (${esc(sel.model)})</span>
          <div style="display:flex;gap:6px">
            ${!sel.primary && sel.enabled ? `<button class="btn0 sm pri" type="button" data-act="disp-primary" data-idx="${selIdx}">Set Primary</button>` : '<span class="tag0 v">PRIMARY OUTPUT</span>'}
          </div>
        </div>
        <div class="hlist">
          ${renderSwitchRow({ key: `displays.outputs.${selIdx}.enabled`, ic: 'display', name: `Enable ${sel.id}`, desc: 'Toggle DRM output active state in Niri' })}
          ${renderSelectRow({
            key: `displays.outputs.${selIdx}.res`, name: 'Resolution', desc: 'Native and scaled DRM modes',
            options: sel.modes.map(m => ({ val: m, label: m })),
          })}
          ${renderSegRow({
            key: `displays.outputs.${selIdx}.hz`, name: 'Refresh Rate', desc: 'Vertical scanout frequency in Hz',
            options: sel.rates.map(r => ({ val: r, label: `${r} Hz` })),
          })}
          ${renderSegRow({
            key: `displays.outputs.${selIdx}.scale`, target: 'disp-scale', name: 'Fractional Scale',
            desc: 'Niri logical pixel scaling factor',
            options: [1, 1.25, 1.5, 1.75, 2].map(sc => ({ val: sc, label: `${sc}×` })),
          })}
          ${renderSegRow({
            key: `displays.outputs.${selIdx}.transform`, name: 'Transform / Rotation',
            desc: 'Counter-clockwise rotation',
            options: [
              { val: 'normal', label: 'Normal' },
              { val: '90', label: '90°' },
              { val: '180', label: '180°' },
              { val: '270', label: '270°' },
            ],
          })}
          ${renderSegRow({
            key: `displays.outputs.${selIdx}.vrr`, target: 'disp-vrr', name: 'Variable Refresh Rate (VRR)',
            desc: 'Adaptive sync via DRM VRR capability',
            options: [
              { val: 'off', label: 'Off' },
              { val: 'on-demand', label: 'On-Demand' },
              { val: 'on', label: 'Always On' },
            ],
          })}
        </div>
      </div>

      <div class="sec-block">
        <div class="sec-head"><span class="sh-title">COLOR, LUMINANCE &amp; SIGV BAR MOUNT</span><span class="sh-meta">LIVE DESKTOP SYNC</span></div>
        ${renderFader({
          key: 'displays.brightness', target: 'disp-bri', ic: 'bri',
          label: 'Display Brightness', sub: 'Backlight / DDC-CI', min: 15, max: 100, step: 1, unit: '%', tone: 'sec',
        })}
        <div class="hlist">
          ${renderSwitchRow({ key: 'displays.nightLight', target: 'disp-night', ic: 'night', name: 'Night Light Filter', desc: 'Apply warm circadian gamma curve to simulated desktop' })}
        </div>
        ${d.nightLight ? renderFader({
          key: 'displays.nightTemp', ic: 'night', label: 'Night Temperature', sub: 'Warm Kelvin',
          min: 2700, max: 6500, step: 100, unit: 'K', tone: 'sec', compact: true,
        }) : ''}
        <div class="hlist">
          ${renderSegRow({
            key: 'displays.barPolicy', target: 'disp-bar-pol', name: 'sigv-bar Multi-Monitor Policy',
            desc: 'Choose which Wayland outputs mount sigv-bar',
            options: [
              { val: 'primary', label: 'Primary Only' },
              { val: 'focus', label: 'Follow Focus' },
              { val: 'all', label: 'All Outputs' },
            ],
          })}
        </div>
      </div>`;
  }

  /* ---------------------------------------------------------------- PAGE 05: INPUT & KEYBINDS */
  function renderInput() {
    const inp = S.state.input;
    const sub = S.ui.subTab.input || 'keybinds';

    if (sub === 'keybinds') {
      const conflicts = S.getKeybindConflicts();
      const cats = ['All', 'Compositor', 'Windows', 'Workspaces', 'SIGV Shell'];
      const q = S.ui.kbSearch.trim().toLowerCase();
      const filtered = inp.keybinds.filter(kb => {
        if (S.ui.kbCategory !== 'All' && kb.cat !== S.ui.kbCategory) return false;
        if (q && !(kb.action + ' ' + kb.desc + ' ' + kb.combo + ' ' + kb.cat).toLowerCase().includes(q)) return false;
        return true;
      });

      return `
        ${conflicts.size ? `
          <div class="conflict-banner">
            <div style="display:flex;align-items:center;gap:8px">
              ${S.icon('warn', 15)}
              <span><strong>${conflicts.size} Keybind Conflicts Detected</strong> — duplicate shortcut assigned in Niri/SIGV registry.</span>
            </div>
            <button class="btn0 sm warn" type="button" data-act="kb-resolve">Auto-Resolve</button>
          </div>` : ''}
        <div class="sec-block" id="t-inp-kb-table">
          <div class="sec-head">
            <span class="sh-title">NIRI &amp; SIGV UNIFIED KEYBIND REGISTRY</span>
            <span class="sh-meta">${filtered.length} / ${inp.keybinds.length} SHOWN · CLICK KEYCAP TO REBIND</span>
          </div>
          <div class="kb-toolbar">
            <div class="seg0">
              ${cats.map(c => `<button type="button" class="${S.ui.kbCategory === c ? 'on' : ''}" data-kb-cat="${c}">${c}</button>`).join('')}
            </div>
            <input class="inp0 kb-search" id="kbSearchInp" placeholder="Filter action or key…" value="${esc(S.ui.kbSearch)}">
          </div>
          <div style="border-top:1px solid var(--hair-soft)">
            ${filtered.map(kb => {
              const idx = inp.keybinds.findIndex(x => x.id === kb.id);
              const isConf = conflicts.has(kb.id);
              const isRec = S.ui.kbRecordingId === kb.id;
              return modWrap(`input.keybinds.${idx}.combo`, null, `
                <div class="kb-row ${isConf ? 'conflict' : ''}">
                  <div class="mono ell" style="font-size:11.5px;color:var(--tx);font-weight:500">${esc(kb.action)}</div>
                  <div><span class="tag0 ${kb.target === 'sigv' ? 'v' : ''}">${esc(kb.target)}</span></div>
                  <div class="ell" style="font-size:12px;color:var(--tx2)">${esc(kb.desc)}${isConf ? ' <strong style="color:var(--ter)">· CONFLICT</strong>' : ''}</div>
                  <div style="display:flex;align-items:center;gap:6px">
                    ${resetBtnHtml(`input.keybinds.${idx}.combo`)}
                    <button class="kb-combo-btn ${isRec ? 'rec' : ''}" type="button" data-kb-rec="${kb.id}">
                      ${isRec ? 'PRESS KEYS…' : esc(kb.combo)}
                    </button>
                  </div>
                </div>`);
            }).join('')}
          </div>
        </div>`;
    }

    if (sub === 'keyboard') {
      return `
        <div class="sec-block" id="t-inp-repeat">
          <div class="sec-head"><span class="sh-title">KEY REPEAT DYNAMICS</span><span class="sh-meta">NIRI XKB REPEAT</span></div>
          ${renderFader({ key: 'input.repeatDelay', ic: 'input', label: 'Repeat Delay', sub: 'Initial hold latency', min: 150, max: 600, step: 10, unit: 'ms' })}
          ${renderFader({ key: 'input.repeatRate', ic: 'input', label: 'Repeat Rate', sub: 'Characters / second', min: 15, max: 60, step: 1, unit: '/s', tone: 'sec' })}
        </div>
        <div class="sec-block" id="t-inp-ime">
          <div class="sec-head"><span class="sh-title">XKB LAYOUT &amp; FCITX5 IME</span><span class="sh-meta">SYNCED TO SIGV-BAR</span></div>
          <div class="hlist">
            ${renderSegRow({
              key: 'input.xkbLayout', name: 'Keyboard Layout', desc: 'Primary XKB keymap loaded by Niri',
              options: [{ val: 'us', label: 'US' }, { val: 'us-intl', label: 'US Intl' }, { val: 'de', label: 'DE' }, { val: 'jp', label: 'JP' }],
            })}
            ${renderSegRow({
              key: 'input.capsRemap', name: 'Caps Lock Behavior', desc: 'Modal editor ergonomic remap',
              options: [{ val: 'caps', label: 'Caps Lock' }, { val: 'escape', label: 'Escape' }, { val: 'ctrl', label: 'Left Ctrl' }],
            })}
            ${renderSwitchRow({ key: 'input.fcitx5', name: 'Fcitx5 Wayland Bridge', desc: 'Expose live IME badge in sigv-bar tray' })}
            ${renderSegRow({
              key: 'input.imeDefault', name: 'Active IME State', desc: 'Immediately reflected in outer sigv-bar',
              options: [{ val: '拼', label: 'Pinyin · 拼' }, { val: 'EN', label: 'English · EN' }],
            })}
          </div>
        </div>`;
    }

    return `
      <div class="sec-block" id="t-inp-accel">
        <div class="sec-head"><span class="sh-title">POINTER VELOCITY</span><span class="sh-meta">LIBINPUT</span></div>
        ${renderFader({
          key: 'input.ptrSpeed', ic: 'input', label: 'Pointer Sensitivity', sub: 'libinput accel-speed',
          min: -1, max: 1, step: 0.05, fmtType: 'float2', format: v => (v >= 0 ? '+' : '') + Number(v).toFixed(2),
        })}
        <div class="hlist">
          ${renderSegRow({
            key: 'input.accelProfile', name: 'Acceleration Profile', desc: 'Flat 1:1 raw tracking vs adaptive curve',
            options: [{ val: 'flat', label: 'Flat (Raw)' }, { val: 'adaptive', label: 'Adaptive' }],
          })}
        </div>
      </div>
      <div class="sec-block" id="t-inp-touchpad">
        <div class="sec-head"><span class="sh-title">TOUCHPAD &amp; GESTURES</span><span class="sh-meta">NIRI 3-FINGER SWIPE</span></div>
        <div class="hlist">
          ${renderSwitchRow({ key: 'input.naturalScroll', name: 'Natural Scrolling', desc: 'Content tracks finger movement direction' })}
          ${renderSwitchRow({ key: 'input.tapClick', name: 'Tap-to-Click', desc: 'Single tap left click, two-finger tap right click' })}
          ${renderSwitchRow({ key: 'input.dwt', name: 'Disable While Typing (DWT)', desc: 'Suppress accidental palm input during typing' })}
          ${renderSegRow({
            key: 'input.threeFinger', name: 'Three-Finger Horizontal Swipe', desc: 'Compositor action bound to 3-finger swipe',
            options: [{ val: 'workspaces', label: 'Workspaces' }, { val: 'columns', label: 'Scroll Columns' }, { val: 'overview', label: 'Overview' }],
          })}
        </div>
      </div>`;
  }

  /* ---------------------------------------------------------------- PAGE 06: POWER & THERMAL */
  function renderPower() {
    const p = S.state.power;
    const wattMap = { powersave: '7.2 W', balanced: '11.4 W', performance: '28.6 W' };
    const etaMap = { powersave: '7h 12m left', balanced: '4h 38m left', performance: '2h 05m left' };
    return `
      <div class="bcard hi">
        <div style="display:flex;align-items:flex-end;justify-content:space-between;gap:14px">
          <div>
            <div style="display:flex;align-items:baseline;gap:12px">
              <span class="hero-metric num">82%</span>
              <span class="tag0 v">DISCHARGING · ${wattMap[p.profile]}</span>
              ${p.conservation ? `<span class="tag0 sec">CAP ${p.chargeLimit}%</span>` : ''}
            </div>
            <div class="hero-sub mono">${etaMap[p.profile]} · Intel Core i7-11800H + UHD Xe 32EU</div>
          </div>
          <span style="color:var(--v)">${S.icon('bat', 22)}</span>
        </div>
        <div class="bat-bar">
          <div class="bf" style="width:82%"></div>
          ${p.conservation ? `<div class="bt-cap" style="left:${p.chargeLimit}%" title="Charge conservation threshold"></div>` : ''}
        </div>
        <div class="hero-meta-grid">
          <div class="hm-cell"><span class="hm-k">Battery Health</span><span class="hm-v">94% (71.2 Wh)</span></div>
          <div class="hm-cell"><span class="hm-k">Charge Cycles</span><span class="hm-v">142 Cycles</span></div>
          <div class="hm-cell"><span class="hm-k">Package Thermal</span><span class="hm-v">${p.profile === 'performance' ? '58°C · 2400 RPM' : '41°C · Silent'}</span></div>
        </div>
      </div>

      <div class="sec-block" id="t-pwr-profile">
        <div class="sec-head"><span class="sh-title">THERMAL &amp; POWER PROFILE</span><span class="sh-meta">POWER-PROFILES-DAEMON</span></div>
        <div class="hlist">
          ${renderSegRow({
            key: 'power.profile', name: 'Active Power Profile', desc: 'Synchronizes with sigv-control & outer sigv-bar',
            options: [
              { val: 'powersave', label: 'PowerSave' },
              { val: 'balanced', label: 'Balanced' },
              { val: 'performance', label: 'Performance' },
            ],
          })}
        </div>
      </div>

      <div class="sec-block" id="t-pwr-charge">
        <div class="sec-head"><span class="sh-title">BATTERY CONSERVATION MODE</span><span class="sh-meta">ACPI CHARGE_CONTROL_END_THRESHOLD</span></div>
        <div class="hlist">
          ${renderSwitchRow({ key: 'power.conservation', ic: 'bat', name: 'Charge Threshold Protection', desc: 'Halt charging at threshold to extend battery longevity' })}
        </div>
        ${p.conservation ? renderFader({
          key: 'power.chargeLimit', ic: 'power', label: 'Max Charge Threshold', sub: 'Recommended 80%',
          min: 60, max: 100, step: 5, unit: '%', tone: 'sec',
        }) : ''}
      </div>

      <div class="sec-block" id="t-pwr-idle">
        <div class="sec-head"><span class="sh-title">IDLE &amp; SLEEP STAIRCASE</span><span class="sh-meta">SWAYIDLE / HYPRIDLE</span></div>
        <div class="hlist">
          ${renderSegRow({
            key: 'power.dimMin', name: 'Dim Display', desc: 'Reduce backlight to 20% after inactivity',
            options: [{ val: '2m', label: '2m' }, { val: '5m', label: '5m' }, { val: '10m', label: '10m' }, { val: 'never', label: 'Never' }],
          })}
          ${renderSegRow({
            key: 'power.lockMin', name: 'Lock Session', desc: 'Engage Wayland session lock',
            options: [{ val: '5m', label: '5m' }, { val: '10m', label: '10m' }, { val: '15m', label: '15m' }, { val: 'never', label: 'Never' }],
          })}
          ${renderSegRow({
            key: 'power.suspendMin', name: 'Auto Suspend', desc: 'Enter S0ix / S3 deep sleep',
            options: [{ val: '15m', label: '15m' }, { val: '30m', label: '30m' }, { val: '60m', label: '60m' }, { val: 'never', label: 'Never' }],
          })}
          ${renderSegRow({
            key: 'power.lidAction', name: 'Lid Close Action', desc: 'Action when closing laptop lid on battery',
            options: [{ val: 'suspend', label: 'Suspend' }, { val: 'lock', label: 'Lock Only' }, { val: 'ignore', label: 'Ignore' }],
          })}
        </div>
      </div>

      <div class="sec-block" id="t-pwr-igpu">
        <div class="sec-head"><span class="sh-title">SIGV IGPU ZERO-IDLE WATCHDOG</span><span class="sh-meta">REST COST: 0.0% GPU · 0 WAKEUPS/S</span></div>
        <div class="hlist">
          ${renderSwitchRow({ key: 'power.autoMatteLowBat', name: 'Auto-Matte Below 20% Battery', desc: 'Disable compositor backdrop blur automatically on low charge' })}
          ${renderSwitchRow({ key: 'power.zeroMotionPowerSave', name: 'Zero Motion on PowerSave Profile', desc: 'Collapse transition durations to 0ms when PowerSave is active' })}
        </div>
      </div>`;
  }

  /* ---------------------------------------------------------------- PAGE 07: APPEARANCE */
  function renderAppearance() {
    const ap = S.state.appearance;
    const walls = CL.WALLS;
    const activeWall = walls[ap.wallIdx] || walls[0];
    const T = window.SIGV_APP ? window.SIGV_APP.getCurrentTokens() : CL.getTokens(activeWall, ap.schemeIdx, ap.pol);

    const filteredWalls = walls.map((w, idx) => ({ w, idx })).filter(({ w }) => {
      if (S.ui.wallFilter === 'baseline') return !!w.baseline || !!w.custom;
      if (S.ui.wallFilter === 'dark') return w.meanY < 0.14;
      if (S.ui.wallFilter === 'bright') return w.meanY >= 0.14;
      return true;
    });

    const coreMeta = [
      { k: 'sig-vivid', label: 'VIVID' },
      { k: 'sig-soft', label: 'SOFT' },
      { k: 'sig-secondary', label: 'SECOND' },
      { k: 'sig-tertiary', label: 'ALERT' },
      { k: 'surface-base', label: 'BASE' },
      { k: 'surface-elevated', label: 'ELEV' },
    ];

    return `
      <div class="sec-block" id="t-app-drop">
        <button class="drop-zone-card" type="button" data-act="wall-upload">
          <div>
            <div style="font-size:13.5px;font-weight:500;color:var(--tx)">Drop or Upload Local Wallpaper · Live OKLCH Extraction</div>
            <div class="mono" style="font-size:10px;color:var(--tx3);margin-top:3px">CLIENT-SIDE 72-BIN SALIENCE CLUSTERING · WORST-CASE BLUR WCAG LOCK · INSTANT APPLY</div>
          </div>
          <span class="btn0 pri" style="pointer-events:none">${S.icon('upload', 13)} Browse Image</span>
        </button>
      </div>

      <div class="sec-block" id="t-app-walls">
        <div class="sec-head">
          <span class="sh-title">WALLPAPER LIBRARY · ${esc(activeWall.id)} ${esc(S.wallLabel(activeWall))}</span>
          <div class="seg0" style="min-height:24px">
            ${[
              { id: 'all', lbl: `All (${walls.length})` },
              { id: 'baseline', lbl: 'Baseline (6)' },
              { id: 'dark', lbl: 'Dark' },
              { id: 'bright', lbl: 'Bright' },
            ].map(f => `<button type="button" class="${S.ui.wallFilter === f.id ? 'on' : ''}" data-wall-filter="${f.id}" style="padding:2px 8px;font-size:10px">${f.lbl}</button>`).join('')}
          </div>
        </div>
        ${modWrap('appearance.wallIdx', null, `
          <div class="wall-grid">
            ${filteredWalls.map(({ w, idx }) => {
              const lbl = S.wallLabel(w);
              return `
              <button class="wthumb ${idx === ap.wallIdx ? 'on' : ''}" type="button" data-wall-idx="${idx}"
                      style="background-image:url('${w.thumb || w.path}')" title="${esc(w.id + ' · ' + lbl + ' (' + w.file + ')')}">
                <span class="wthumb-badge"></span>
                <span class="wthumb-lum">${w.custom ? 'LIVE' : 'Y ' + Number(w.meanY).toFixed(2)}</span>
                <div class="wthumb-cap">
                  <span class="ell">${esc(lbl)}</span>
                  <span>${esc(w.id)}</span>
                </div>
              </button>`;
            }).join('')}
          </div>`)}
      </div>

      <div class="sec-block" id="t-app-schemes">
        <div class="sec-head">
          <span class="sh-title">ONE UI 5-SCHEME CANDIDATES</span>
          <span class="sh-meta">${CL.SCHEME_NAMES[ap.schemeIdx]} · ${ap.pol.toUpperCase()}</span>
        </div>
        ${modWrap('appearance.schemeIdx', null, `
          <div class="bento c5">
            ${CL.SCHEME_NAMES.map((name, idx) => {
              const sc = CL.getScheme(activeWall, idx);
              const t = sc[ap.pol];
              const sw = [t['sig-vivid'], t['sig-soft'], t['sig-secondary'], t['sig-tertiary'], t['surface-base'], t['surface-elevated']];
              return `
                <button class="scheme-card ${idx === ap.schemeIdx ? 'on' : ''}" type="button" data-scheme-idx="${idx}">
                  <div class="scheme-swatches">${sw.map(c => `<span style="background:${c}"></span>`).join('')}</div>
                  <div class="scheme-name"><span>${name}</span>${idx === ap.schemeIdx ? '<span class="reg sm"></span>' : ''}</div>
                  <div class="scheme-note ell">${idx < 3 ? 'Dynamic OKLCH' : 'Industrial Static'}</div>
                </button>`;
            }).join('')}
          </div>`)}
      </div>

      <div class="sec-block" id="t-app-tuning">
        <div class="sec-head">
          <span class="sh-title">6-COLOR SEMANTIC RULER &amp; OKLCH FINE-TUNING</span>
          <button class="btn0 sm" type="button" data-act="save-preset">+ Save Named Preset</button>
        </div>
        <div class="ruler6">
          ${coreMeta.map(m => {
            const hex = T[m.k];
            const lch = CL.hexToOklch(hex);
            return `
              <div class="r6-cell">
                <div class="r6-chip" style="background:${hex}"></div>
                <div class="r6-name">${m.label}</div>
                <div class="r6-hex">${hex.toUpperCase()}</div>
                <div class="r6-lch">L${Math.round(lch.L * 100)} C${lch.C.toFixed(2)} H${Math.round(lch.H)}°</div>
              </div>`;
          }).join('')}
        </div>
        <div class="bento c2">
          ${renderFader({
            key: 'appearance.hueShift', label: 'Signal Hue Shift', sub: 'OKLCH ΔH°', compact: true,
            min: -45, max: 45, step: 1, unit: '°', fmtType: 'deg', format: v => (v > 0 ? '+' : '') + v + '°',
          })}
          ${renderFader({
            key: 'appearance.chromaCap', label: 'Chroma Ceiling', sub: 'OKLCH C max', compact: true, tone: 'sec',
            min: 0.06, max: 0.24, step: 0.01, fmtType: 'float2', format: v => Number(v).toFixed(2),
          })}
        </div>
        ${S.ui.savedPresets.length ? `
          <div style="display:flex;align-items:center;gap:6px;flex-wrap:wrap">
            <span class="mono" style="font-size:10px;color:var(--tx3)">SAVED PRESETS:</span>
            ${S.ui.savedPresets.map(p => `<button class="btn0 sm mono" type="button" data-apply-preset="${p.id}">■ ${esc(p.name)}</button>`).join('')}
          </div>` : ''}
      </div>

      <div class="sec-block">
        <div class="sec-head"><span class="sh-title">POLARITY, MATERIAL &amp; TYPOGRAPHY</span><span class="sh-meta">0PX GEOMETRY LOCKED</span></div>
        <div class="hlist">
          ${renderSegRow({
            key: 'appearance.pol', target: 'app-polarity', name: 'Polarity', desc: 'Obsidian Dark or Mineral Light across all surfaces',
            options: [{ val: 'dark', label: 'Dark Obsidian' }, { val: 'light', label: 'Light Mineral' }],
          })}
          ${renderSwitchRow({ key: 'appearance.autoSunPol', name: 'Auto-Switch at Sunrise / Sunset', desc: 'Follow local solar rail (07:12 Light · 17:48 Dark)' })}
          ${renderSegRow({
            key: 'appearance.mat', target: 'app-material', name: 'Surface Material', desc: 'Single-pass compositor Frosted Blur vs Zero-Blur Matte',
            options: [{ val: 'blur', label: 'Frosted Blur' }, { val: 'matte', label: 'Matte Solid' }],
          })}
        </div>
        ${ap.mat === 'blur' ? renderFader({
          key: 'appearance.blurRadius', ic: 'layers', label: 'Backdrop Blur Radius', sub: 'Niri ext-background-effect',
          min: 8, max: 48, step: 2, unit: 'px',
        }) : ''}
        <div class="hlist">
          ${renderSegRow({
            key: 'appearance.stroke', target: 'app-outline', name: 'Surface Edge Outline', desc: 'Polarity-matched 1px hairline border vs pure frameless',
            options: [{ val: 'on', label: '1px Adaptive' }, { val: 'off', label: '0px Frameless' }],
          })}
          ${renderSegRow({
            key: 'appearance.density', name: 'Typography Scale', desc: 'Global UI proportion with tabular-nums',
            options: [{ val: '95', label: 'Compact 95%' }, { val: '100', label: 'Standard 100%' }, { val: '108', label: 'Airy 108%' }],
          })}
          ${renderSegRow({
            key: 'appearance.fontFamily', name: 'Primary Sans Stack', desc: 'ExtraLight 200 display tension + Medium 500 labels',
            options: [{ val: 'ibm', label: 'IBM Plex' }, { val: 'fira', label: 'Fira Sans' }, { val: 'system', label: 'System Sans' }],
          })}
        </div>
      </div>`;
  }

  /* ---------------------------------------------------------------- PAGE 08: SURFACES */
  function renderSurfaces() {
    const sf = S.state.surfaces;
    const sub = S.ui.subTab.surfaces || 'bar';

    if (sub === 'bar') {
      return `
        <div class="sec-block">
          <div class="sec-head"><span class="sh-title">SIGV-BAR ANCHOR &amp; IDENTITY</span><span class="sh-meta">LIVE SYNC TO OUTER DESKTOP BAR</span></div>
          <div class="hlist">
            ${renderSegRow({
              key: 'surfaces.barEdge', target: 'surf-bar-edge', name: 'Bar Screen Edge',
              desc: 'Mirrors sigv-bar & auto-inverts all surface slide vectors',
              options: [{ val: 'bottom', label: 'Bottom 38px' }, { val: 'top', label: 'Top 38px' }, { val: 'left', label: 'Left 48px' }],
            })}
            ${renderSelectRow({
              key: 'surfaces.barDistro', target: 'surf-bar-distro', name: 'Start Trigger Distro Mark',
              desc: 'Monochrome Nerd Font glyph mapped from /etc/os-release',
              options: S.DISTROS.map(d => ({ val: d.id, label: d.name })),
            })}
            ${renderSegRow({
              key: 'surfaces.barStartStyle', name: 'Start Active Grammar', desc: 'Unified --tint + 2px short blade or solid vivid block',
              options: [{ val: 'blade', label: 'Tint + 2px Blade' }, { val: 'solid', label: 'Solid Vivid' }],
            })}
            ${renderSegRow({
              key: 'surfaces.w4Slots', name: 'W4 Vernier Aperture Slots', desc: 'Fixed visible slots in sliding Leica workspace viewport',
              options: [{ val: 5, label: '5 Slots (Locked)' }, { val: 6, label: '6 Slots' }, { val: 7, label: '7 Slots' }],
            })}
            ${renderSegRow({
              key: 'surfaces.wsCount', name: 'Simulated Niri Workspaces', desc: 'Preview >5 sliding workspace overflow behavior on live bar',
              options: [{ val: 5, label: '5 WS' }, { val: 8, label: '8 WS' }, { val: 12, label: '12 WS' }],
            })}
            ${renderSwitchRow({ key: 'surfaces.mediaCapsule', name: 'Center Media Capsule', desc: 'Show Per-Track Album Chroma capsule when MPRIS2 is playing' })}
          </div>
        </div>
        <div class="sec-block">
          <div class="sec-head"><span class="sh-title">SIGV-TRAY (T2) PINNED SNI ITEMS</span><span class="sh-meta">UNPINNED COLLAPSE INTO ^ STRIP</span></div>
          <div class="hlist">
            ${renderSwitchRow({ key: 'surfaces.trayClash', compact: true, ic: 'proxy', name: 'Clash · Rule Proxy', desc: 'Keep pinned on sigv-bar tray' })}
            ${renderSwitchRow({ key: 'surfaces.trayTailscale', compact: true, ic: 'vpn', name: 'Tailscale · Mesh VPN', desc: 'Keep pinned on sigv-bar tray' })}
            ${renderSwitchRow({ key: 'surfaces.trayFcitx', compact: true, ic: 'input', name: 'Fcitx5 · IME Indicator', desc: 'Show live 拼 / EN badge on bar' })}
            ${renderSwitchRow({ key: 'surfaces.traySyncthing', compact: true, ic: 'sync', name: 'Syncthing Daemon', desc: 'Keep pinned on sigv-bar tray' })}
          </div>
        </div>`;
    }

    if (sub === 'control') {
      return `
        <div class="sec-block" id="t-surf-ctrl-mods">
          <div class="sec-head"><span class="sh-title">CONTROL C2 BENTO MODULE ORDER</span><span class="sh-meta">CONTROLS.TOML · LIVE STAGE SYNC</span></div>
          <div style="border-top:1px solid var(--hair-soft)">
            ${sf.ctrlModules.map((m, idx) => modWrap(`surfaces.ctrlModules.${idx}`, null, `
              <div class="mod-row">
                <div style="display:flex;align-items:center;gap:10px">
                  <span class="mono" style="font-size:10px;color:var(--tx3)">0${idx + 1}</span>
                  <span style="font-size:12.5px;font-weight:500;color:${m.enabled ? 'var(--tx)' : 'var(--tx3)'}">${esc(m.name)}</span>
                </div>
                <div style="display:flex;align-items:center;gap:6px">
                  <div class="mod-ord">
                    <button class="btn0 sm" type="button" data-mod-move="${idx}" data-dir="-1" ${idx === 0 ? 'disabled' : ''}>↑</button>
                    <button class="btn0 sm" type="button" data-mod-move="${idx}" data-dir="1" ${idx === sf.ctrlModules.length - 1 ? 'disabled' : ''}>↓</button>
                  </div>
                  <button class="sw0 ${m.enabled ? 'on' : ''}" type="button" data-sw-key="surfaces.ctrlModules.${idx}.enabled"><span class="sw-knob"></span></button>
                </div>
              </div>`)).join('')}
          </div>
        </div>
        <div class="sec-block" id="t-surf-ctrl-poll">
          <div class="sec-head"><span class="sh-title">TELEMETRY ZERO-POLL DISCIPLINE</span><span class="sh-meta">/PROC/STAT &amp; /PROC/MEMINFO</span></div>
          <div class="hlist">
            ${renderSwitchRow({ key: 'surfaces.ctrlZeroPoll', name: 'Zero-Poll When Closed (Recommended)', desc: 'Immediately stop CPU/RAM polling on surface unmap', badge: 'ZERO-IDLE', badgeCls: 'v' })}
            ${renderSegRow({
              key: 'surfaces.ctrlPollMs', name: 'Active Poll Interval', desc: 'Sampling cadence strictly while sigv-control is open',
              options: [{ val: 500, label: '500ms' }, { val: 850, label: '850ms' }, { val: 1500, label: '1500ms' }],
            })}
          </div>
        </div>`;
    }

    if (sub === 'inbox') {
      return `
        <div class="sec-block" id="t-surf-inbox-cal">
          <div class="sec-head"><span class="sh-title">SIGV-INBOX WEATHER &amp; CALENDAR</span><span class="sh-meta">LIVE STAGE SYNC</span></div>
          <div class="hlist">
            ${renderSegRow({
              key: 'surfaces.inboxCalView', name: 'Default Calendar State', desc: 'Open collapsed to 7-day Week Strip or expanded Full Month',
              options: [{ val: 'week', label: 'Week Strip' }, { val: 'month', label: 'Full Month Grid' }],
            })}
            ${renderSelectRow({
              key: 'surfaces.inboxWeather', name: 'Weather Telemetry Source', desc: 'Periodic low-frequency atmospheric fetch',
              options: [
                { val: 'open-meteo', label: 'Open-Meteo (No API Key)', meta: '30m cache' },
                { val: 'wttr', label: 'Wttr.in JSON', meta: '30m cache' },
                { val: 'disabled', label: 'Disabled (Clock Only)', meta: 'Offline' },
              ],
            })}
            ${renderSegRow({
              key: 'surfaces.inboxTempUnit', name: 'Temperature Unit', desc: 'Solar rail & 12-hour forecast bar scale',
              options: [{ val: 'C', label: 'Celsius °C' }, { val: 'F', label: 'Fahrenheit °F' }],
            })}
            ${renderSelectRow({
              key: 'surfaces.inboxSlot', name: 'Calendar Bottom Slot Plugin', desc: 'High-density slot below calendar grid',
              options: [
                { val: 'agenda', label: 'CalDAV Agenda Preview' },
                { val: 'pomodoro', label: 'Focus Pomodoro Timer' },
                { val: 'lunar', label: 'Lunar & Solar Terms' },
                { val: 'todo', label: 'Quick Tasks' },
              ],
            })}
            ${renderSwitchRow({ key: 'surfaces.inboxQuiet', ic: 'dnd', name: 'Scheduled Quiet Hours (23:00–07:00)', desc: 'Suppress non-critical notification popups & tint bar square' })}
          </div>
        </div>`;
    }

    if (sub === 'media') {
      return `
        <div class="sec-block" id="t-surf-media-fft">
          <div class="sec-head"><span class="sh-title">SIGV-MEDIA (M1) CHROMA &amp; 32-BAND FFT</span><span class="sh-meta">PIPEWIRE LOGARITHMIC SPECTRUM</span></div>
          <div class="hlist">
            ${renderSwitchRow({ key: 'surfaces.mediaAlbumChroma', name: 'Per-Track Independent Album Chroma', desc: 'Extract local 6-color scheme from track artwork & sync bar capsule' })}
            ${renderSwitchRow({ key: 'surfaces.mediaFft', ic: 'audio', name: '32-Band Logarithmic PipeWire FFT', desc: 'Active only while playing & mapped; zeros immediately on pause' })}
          </div>
          ${sf.mediaFft ? renderFader({
            key: 'surfaces.mediaFftSens', ic: 'audio', label: 'FFT Gain Sensitivity', sub: 'Logarithmic scaling',
            min: 30, max: 120, step: 5, unit: '%', compact: true,
          }) : ''}
          <div class="hlist">
            ${renderSegRow({
              key: 'surfaces.mediaFftGravity', name: '2px Peak Cap Falloff', desc: 'Deceleration gravity of solid 2px peak markers',
              options: [{ val: 'slow', label: 'Slow' }, { val: 'standard', label: 'Standard' }, { val: 'brisk', label: 'Brisk' }],
            })}
            ${renderSelectRow({
              key: 'surfaces.mediaPriority', name: 'MPRIS2 Player Priority', desc: 'Preferred media player binding order',
              options: [
                { val: 'spotify,mpd,firefox', label: 'Spotify → MPD → Firefox' },
                { val: 'mpd,spotify,firefox', label: 'MPD → Spotify → Firefox' },
                { val: 'firefox,spotify,mpd', label: 'Browser → Spotify → MPD' },
              ],
            })}
          </div>
        </div>
        <div class="sec-block" id="t-surf-osd-over">
          <div class="sec-head"><span class="sh-title">SIGV-OSD 48PX PRISM</span><span class="sh-meta">3-QUAD WGPU HARDWARE PATH</span></div>
          <div class="hlist">
            ${renderSegRow({
              key: 'surfaces.osdAnchor', name: 'OSD Anchor Zone', desc: 'Horizontal center offset relative to screen edge',
              options: [{ val: 'bottom', label: 'Bottom Center' }, { val: 'top', label: 'Top Center' }],
            })}
            ${renderSegRow({
              key: 'surfaces.osdDismissMs', name: 'Auto-Dismiss Delay', desc: 'Reset on rapid-fire key hold to prevent flicker',
              options: [{ val: 1000, label: '1.0s' }, { val: 1400, label: '1.4s' }, { val: 2200, label: '2.2s' }],
            })}
          </div>
          ${renderFader({
            key: 'surfaces.osdOverdrive', ic: 'vol', label: 'Overdrive Alarm Threshold', sub: 'Switches OSD to sig-tertiary',
            min: 80, max: 100, step: 2, unit: '%', tone: 'sec', compact: true,
          })}
        </div>`;
    }

    return `
      <div class="sec-block" id="t-surf-lc-pins">
        <div class="sec-head"><span class="sh-title">SIGV-LAUNCHER (640PX COMMAND CONSOLE)</span><span class="sh-meta">EMPTY-STATE BENTO PINS</span></div>
        <div class="hlist">
          ${renderSegRow({
            key: 'surfaces.launcherWidth', name: 'Launcher Console Width', desc: 'Centered dual-row command surface width',
            options: [{ val: 560, label: '560px' }, { val: 640, label: '640px (v1.0)' }, { val: 720, label: '720px' }],
          })}
        </div>
        <div class="bento c3">
          ${[
            { k: 'pinGhostty', lbl: 'Ghostty', sub: 'Terminal' },
            { k: 'pinHelix',   lbl: 'Helix',   sub: 'Rust Editor' },
            { k: 'pinZen',     lbl: 'Zen Browser', sub: 'Web' },
            { k: 'pinFiles',   lbl: 'Files',   sub: 'Manager' },
            { k: 'pinObsidian', lbl: 'Obsidian', sub: 'Vault' },
            { k: 'pinSpotify', lbl: 'Spotify', sub: 'MPRIS2' },
          ].map(p => {
            const on = !!sf[p.k];
            return modWrap(`surfaces.${p.k}`, null, `
              <div class="bcard" style="flex-direction:row;align-items:center;justify-content:space-between;padding:9px 11px">
                <div>
                  <div style="font-size:12px;font-weight:500">${p.lbl}</div>
                  <div class="mono" style="font-size:9.5px;color:var(--tx3)">${p.sub}</div>
                </div>
                <button class="sw0 ${on ? 'on' : ''}" type="button" data-sw-key="surfaces.${p.k}"><span class="sw-knob"></span></button>
              </div>`);
          }).join('')}
        </div>
      </div>
      <div class="sec-block">
        <div class="sec-head"><span class="sh-title">SIGV-NOTIFY STACK &amp; DND ALLOWLIST</span><span class="sh-meta">RIGHT-EDGE 344PX STACK</span></div>
        <div class="hlist">
          ${renderSegRow({
            key: 'surfaces.notifyMax', name: 'Max Simultaneous Toasts', desc: 'Vertical stack cap before queuing',
            options: [{ val: 2, label: '2 Cards' }, { val: 3, label: '3 Cards' }, { val: 4, label: '4 Cards' }],
          })}
          ${renderSegRow({
            key: 'surfaces.notifyTimeout', name: 'Auto-Dismiss Duration', desc: '2px bottom progress bar countdown',
            options: [{ val: 3500, label: '3.5s' }, { val: 5000, label: '5.0s' }, { val: 8000, label: '8.0s' }],
          })}
          ${renderSwitchRow({ key: 'surfaces.notifyHoverPause', name: 'Pause Countdown on Hover', desc: 'Freeze 2px expiry bar while reading a toast' })}
          ${renderSwitchRow({ key: 'surfaces.dndSignal', compact: true, name: 'Allow Signal during Quiet/DND', desc: 'Encrypted messages bypass DND suppression' })}
          ${renderSwitchRow({ key: 'surfaces.dndCargo', compact: true, name: 'Allow Cargo Build Alerts during DND', desc: 'Show compiler finish notifications' })}
          ${renderSwitchRow({ key: 'surfaces.dndDiscord', compact: true, name: 'Allow Discord during DND', desc: 'Allow mentions during Quiet mode' })}
        </div>
      </div>`;
  }

  /* ---------------------------------------------------------------- PAGE 09: WIDGETS */
  function renderWidgets() {
    const w = S.state.widgets;
    return `
      <div class="sec-block" id="t-wid-slots">
        <div class="sec-head"><span class="sh-title">EMBEDDED PANEL SLOT EXTENSIONS</span><span class="sh-meta">SURFACES.MD §3.1</span></div>
        <div class="hlist">
          ${renderSwitchRow({ key: 'widgets.slotTailscale', ic: 'vpn', name: 'Control C2 · Tailscale Node (2×1 Bento)', desc: 'Quick exit-node summary card inside sigv-control' })}
          ${renderSwitchRow({ key: 'widgets.slotRecorder', ic: 'display', name: 'Control C2 · Screen Recorder (1×1 Tile)', desc: 'wf-recorder quick start/stop tile with alert indicator' })}
          ${renderSwitchRow({ key: 'widgets.slotGpuCap', ic: 'power', name: 'Control C2 · Power Limit Telemetry (2×1)', desc: 'Live RAPL package wattage readout when open' })}
          ${renderSelectRow({
            key: 'widgets.inboxPlugin', name: 'Inbox Calendar Bottom Slot', desc: 'Mounted below sigv-inbox week/month calendar',
            options: [
              { val: 'agenda', label: 'CalDAV Agenda' },
              { val: 'pomodoro', label: 'Pomodoro Counter' },
              { val: 'lunar', label: 'Lunar & Solar Terms' },
            ],
          })}
          ${renderSelectRow({
            key: 'widgets.barCustomSlot', name: 'sigv-bar Optional Custom Segment', desc: '38px tabular-nums lightweight slot',
            options: [
              { val: 'none', label: 'None (Pure Clean Bar)' },
              { val: 'weather', label: 'Compact Temp (13°)' },
              { val: 'pomodoro', label: 'Active Focus Timer' },
            ],
          })}
        </div>
      </div>

      <div class="sec-block" id="t-wid-standalone">
        <div class="sec-head"><span class="sh-title">STANDALONE SIGV-WIDGET-* SURFACES</span><span class="sh-meta">RUST NATIVE + PYTHON UNIX SOCKET</span></div>
        <div class="bento c2">
          ${w.standalone.map((item, idx) => modWrap(`widgets.standalone.${idx}`, null, `
            <div class="wcard ${item.enabled ? 'on' : ''}">
              <div class="wcard-top">
                <div>
                  <div style="font-size:13.5px;font-weight:500;color:var(--tx)">${esc(item.name)}</div>
                  <div class="mono" style="font-size:10px;color:var(--tx3);margin-top:2px">${esc(item.ns)}</div>
                </div>
                <button class="sw0 ${item.enabled ? 'on' : ''}" type="button" data-sw-key="widgets.standalone.${idx}.enabled"><span class="sw-knob"></span></button>
              </div>
              <div class="wcard-meta">
                <span class="tag0 ${item.driver === 'Rust Native' ? 'v' : 'sec'}">${esc(item.driver)}</span>
                <span class="tag0">${esc(item.anchor)}</span>
                <span class="tag0">${item.frameless ? '0PX' : '1PX'}</span>
              </div>
              <div style="display:flex;gap:6px;align-items:center">
                <div class="seg0 full" style="min-height:24px">
                  <button type="button" class="${item.layer === 'background' ? 'on' : ''}" data-seg-key="widgets.standalone.${idx}.layer" data-seg-val="background" data-seg-num="0" style="padding:3px 6px;font-size:10px">background</button>
                  <button type="button" class="${item.layer === 'overlay' ? 'on' : ''}" data-seg-key="widgets.standalone.${idx}.layer" data-seg-val="overlay" data-seg-num="0" style="padding:3px 6px;font-size:10px">overlay</button>
                </div>
                <button class="btn0 sm" type="button" data-sw-key="widgets.standalone.${idx}.frameless" title="Toggle frameless typography mode">
                  ${item.frameless ? '0px' : '1px'}
                </button>
              </div>
              <div class="wcard-foot">
                <span>Occlusion Zero-Idle Guard</span>
                <button class="sw0 ${item.zeroIdle ? 'on' : ''}" type="button" data-sw-key="widgets.standalone.${idx}.zeroIdle"><span class="sw-knob"></span></button>
              </div>
            </div>`)).join('')}
        </div>
      </div>`;
  }

  /* ---------------------------------------------------------------- PAGE 10: MOTION & ECO */
  function renderMotion() {
    const m = S.state.motion;
    const presets = Object.values(ME.PRESETS);
    const editB = S.ui.editCurve === 'exit' ? m.exitBezier : m.enterBezier;
    const eb = m.enterBezier.map(v => v.toFixed(2)).join(', ');
    const xb = m.exitBezier.map(v => v.toFixed(2)).join(', ');
    return `
      <div class="sec-block" id="t-mot-presets">
        <div class="sec-head"><span class="sh-title">MOTION PERSONALITY PRESETS</span><span class="sh-meta">WIN8 VELOCITY · 0% OVERSHOOT LOCKED</span></div>
        ${modWrap('motion.preset', null, `
          <div class="bento c4">
            ${presets.map(p => `
              <button class="preset-card ${m.preset === p.id ? 'on' : ''}" type="button" data-mot-preset="${p.id}">
                <span class="pc-name">${esc(p.name)}</span>
                <span class="pc-sub">${esc(p.sub)}</span>
              </button>`).join('')}
          </div>`)}
      </div>

      <div class="sec-block" id="t-mot-bezier">
        <div class="sec-head">
          <span class="sh-title">ZERO-OVERSHOOT CUBIC-BEZIER EDITOR</span>
          <div class="seg0" style="min-height:24px">
            <button type="button" class="${S.ui.editCurve === 'enter' ? 'on' : ''}" data-edit-curve="enter" style="padding:2px 8px;font-size:10px">Edit Enter (Vivid)</button>
            <button type="button" class="${S.ui.editCurve === 'exit' ? 'on' : ''}" data-edit-curve="exit" style="padding:2px 8px;font-size:10px">Edit Exit (Sec)</button>
          </div>
        </div>
        ${modWrap(S.ui.editCurve === 'exit' ? 'motion.exitBezier' : 'motion.enterBezier', null, `
          <div class="bez-workbench">
            <svg class="bez-svg" id="settingsBezSvg" viewBox="0 0 146 146"></svg>
            <div class="bez-info">
              <div class="bez-readout"><em>ENTER CURVE (${m.enterMs}ms)</em><span>${eb}</span></div>
              <div class="bez-readout sec"><em>EXIT CURVE (${m.exitMs}ms)</em><span>${xb}</span></div>
              <div class="bento c2">
                ${['X1', 'Y1', 'X2', 'Y2'].map((lbl, idx) => `
                  <div class="mfader xs ${S.ui.editCurve === 'exit' ? 'sec' : ''}"
                       data-bez-idx="${idx}" data-min="0" data-max="1" data-step="0.01">
                    <div class="mf-head"><span class="mf-lbl mono">${lbl}</span></div>
                    <div class="mf-track">
                      <div class="mf-fill" style="width:${(editB[idx] * 100).toFixed(0)}%"></div>
                      <div class="mf-ticks"></div>
                    </div>
                    <div class="mf-val-box"><span class="mf-val num">${editB[idx].toFixed(2)}</span></div>
                  </div>`).join('')}
              </div>
              <div class="mono" style="font-size:10px;color:var(--tx3)">DRAG HANDLES ON GRAPH OR SLIDE COORDINATES · Y1/Y2 HARD-CLAMPED [0.00, 1.00]</div>
            </div>
          </div>`)}
      </div>

      <div class="sec-block" id="t-mot-timings">
        <div class="sec-head"><span class="sh-title">TIMING, AXIAL DISPLACEMENT &amp; REVEAL GRAMMAR</span><span class="sh-meta">STAGGER CAP ≤60MS</span></div>
        <div class="bento c2">
          ${renderFader({ key: 'motion.enterMs', label: 'Enter Duration', min: 0, max: 400, step: 5, unit: 'ms', compact: true })}
          ${renderFader({ key: 'motion.exitMs', label: 'Exit Duration', min: 0, max: 300, step: 5, unit: 'ms', tone: 'sec', compact: true })}
          ${renderFader({ key: 'motion.shiftPx', label: 'Axial Shift', min: 0, max: 32, step: 1, unit: 'px', compact: true })}
          ${renderFader({ key: 'motion.staggerMs', label: 'Micro-Stagger', min: 0, max: 20, step: 1, unit: 'ms', tone: 'sec', compact: true })}
        </div>
        <div class="hlist">
          ${renderSegRow({
            key: 'motion.reveal', name: 'Surface Reveal Grammar', desc: '90° geometric reveal primitive',
            options: [
              { val: 'curtain', label: 'Slide + Clip Curtain' },
              { val: 'slide', label: 'Slide + Fade' },
              { val: 'blade', label: 'Pure Clip Blade' },
            ],
          })}
        </div>
      </div>

      <div class="sec-block" id="t-mot-playback">
        <div class="sec-head"><span class="sh-title">LIVE STAGE PLAYBACK &amp; SLOW-MOTION INSPECTOR</span><span class="sh-meta">DRIVES RIGHT LIVE STAGE</span></div>
        <div class="bcard hi" style="gap:10px">
          <div style="display:flex;align-items:center;justify-content:space-between;gap:10px;flex-wrap:wrap">
            <div class="seg0">
              ${[
                { val: 1, label: '1.0× Realtime' },
                { val: 2, label: '0.5× Half' },
                { val: 4, label: '0.25× Frame' },
              ].map(o => `<button type="button" class="${m.slowScale === o.val ? 'on' : ''}" data-seg-key="motion.slowScale" data-seg-val="${o.val}" data-seg-num="1">${o.label}</button>`).join('')}
            </div>
            <div style="display:flex;gap:6px">
              <button class="btn0 pri" type="button" data-act="mot-replay-cycle">${S.icon('play', 12)} Replay Cycle</button>
              <button class="btn0" type="button" data-act="mot-toggle-out">${S.ui.motionPreviewOut ? 'Play Enter' : 'Play Exit'}</button>
            </div>
          </div>
          <div class="mono" style="font-size:10px;color:var(--tx3)">EFFECTIVE TIMING: ENTER ${m.enterMs * m.slowScale}MS · EXIT ${m.exitMs * m.slowScale}MS · SCALE ${m.slowScale === 1 ? '1.0×' : m.slowScale === 2 ? '0.5×' : '0.25×'}</div>
        </div>
      </div>

      <div class="sec-block" id="t-mot-eco">
        <div class="sec-head"><span class="sh-title">IGPU ZERO-IDLE RENDERING BUDGET</span><span class="sh-meta">INTEL UHD XE 32EU · WGPU INSTANCED QUADS</span></div>
        <table class="eco-table">
          <thead><tr><th>Surface</th><th>Rest GPU</th><th>Wakeups/s</th><th>Quad Batch</th><th>Zero-Poll Contract</th></tr></thead>
          <tbody>
            <tr><td>sigv-bar</td><td class="ok">0.0%</td><td class="ok">0</td><td>~18 Quads</td><td>Event-driven Niri IPC only</td></tr>
            <tr><td>sigv-control</td><td class="ok">0.0%</td><td class="ok">0</td><td>~76 Quads</td><td>/proc poll halted on unmap</td></tr>
            <tr><td>sigv-media</td><td class="ok">0.0%</td><td class="ok">0</td><td>~68 Quads</td><td>32-band FFT disconnected on pause/close</td></tr>
            <tr><td>sigv-osd</td><td class="ok">0.0%</td><td class="ok">0</td><td>3 Quads</td><td>Unmapped after ${S.state.surfaces.osdDismissMs}ms</td></tr>
            <tr><td>sigv-settings</td><td class="ok">0.0%</td><td class="ok">0</td><td>Workbench</td><td>Audio meter page-scoped; idle on blur</td></tr>
          </tbody>
        </table>
      </div>`;
  }

  /* ---------------------------------------------------------------- PAGE 11: SYSTEM & CONFIG */
  function renderSystem() {
    const sys = S.state.system;
    const ap = S.state.appearance;
    const blurOn = sys.niriBlurMatch && ap.mat === 'blur';
    const kdlSnippet = [
      'layer-rule {',
      '    match namespace="^sigv-(bar|control|inbox|media|tray|launcher|osd|notify)$"',
      `    background-effect { blur ${blurOn}; blur-radius ${blurOn ? ap.blurRadius : 0}; }`,
      '    geometry-corner-radius 0',
      '}',
    ].join('\n');

    const configFiles = [
      { page: 'appearance', file: '~/.config/sigv/theme.toml',    desc: 'Wallpaper, OKLCH 6-color, polarity & blur' },
      { page: 'surfaces',   file: '~/.config/sigv/surfaces.toml', desc: '8 locked Shell surfaces & Control C2 order' },
      { page: 'widgets',    file: '~/.config/sigv/widgets.toml',  desc: 'Panel slots & standalone sigv-widget-*' },
      { page: 'motion',     file: '~/.config/sigv/motion.toml',   desc: 'SIGV Expo velocity curves & timings' },
      { page: 'power',      file: '~/.config/sigv/power.toml',    desc: 'Conservation 80%, thermal & idle staircase' },
      { page: 'displays',   file: '~/.config/niri/config.kdl',    desc: 'Niri outputs, input, keybinds & layer-rules' },
    ];

    return `
      <div class="bento c4">
        <div class="bcard hi"><span class="hm-k">OS / Kernel</span><span class="hm-v" style="margin-top:3px">EndeavourOS</span><span class="mono" style="font-size:10px;color:var(--tx3)">6.14.6-arch1-1</span></div>
        <div class="bcard hi"><span class="hm-k">CPU / iGPU</span><span class="hm-v" style="margin-top:3px">i7-11800H</span><span class="mono" style="font-size:10px;color:var(--tx3)">Intel UHD Xe 32EU</span></div>
        <div class="bcard hi"><span class="hm-k">Compositor</span><span class="hm-v" style="margin-top:3px">Niri 26.04.1</span><span class="mono" style="font-size:10px;color:var(--v)">Wayland Native</span></div>
        <div class="bcard hi"><span class="hm-k">SIGV Runtime</span><span class="hm-v" style="margin-top:3px">v1.0.0-rc1</span><span class="mono" style="font-size:10px;color:var(--tx3)">sctk + wgpu Vulkan</span></div>
      </div>

      <div class="sec-block" id="t-sys-diag">
        <div class="sec-head">
          <span class="sh-title">NIRI 26.04 PROTOCOL &amp; INTEGRATION SELF-CHECK</span>
          <button class="btn0 sm" type="button" data-act="sys-recheck">${S.icon('sync', 12)} Re-run Check</button>
        </div>
        <div class="hlist">
          <div class="diag-row">
            <div><div class="hrow-name">ext-background-effect-v1</div><div class="hrow-desc">Single-pass compositor backdrop blur protocol</div></div>
            <span class="tag0 v">SUPPORTED · PASS</span>
          </div>
          <div class="diag-row">
            <div><div class="hrow-name">zwlr-layer-shell-v1</div><div class="hrow-desc">8 locked Shell surface namespaces registered</div></div>
            <span class="tag0 v">8 / 8 BOUND</span>
          </div>
          <div class="diag-row">
            <div><div class="hrow-name">NIRI_SOCKET IPC Bridge</div><div class="hrow-desc">Read-only workspace &amp; focus event stream (${esc(S.ui.diagnosticsStamp)})</div></div>
            <span class="tag0 v">CONNECTED</span>
          </div>
          ${renderSwitchRow({ key: 'system.niriBlurMatch', name: 'Emit layer-rule Blur Match for SIGV Namespaces', desc: 'Sync backdrop blur radius with ~/.config/niri/config.kdl' })}
        </div>
      </div>

      <div class="sec-block" id="t-sys-kdl">
        <div class="sec-head">
          <span class="sh-title">GENERATED NIRI LAYER-RULE SNIPPET</span>
          <button class="btn0 sm" type="button" data-act="copy-kdl">${S.icon('copy', 12)} Copy KDL</button>
        </div>
        <pre class="code-snippet">${esc(kdlSnippet)}</pre>
      </div>

      <div class="sec-block" id="t-sys-files">
        <div class="sec-head"><span class="sh-title">TOML / KDL CONFIGURATION GOVERNANCE</span><span class="sh-meta">${S.getTotalModCount()} TOTAL MODIFIED KEYS</span></div>
        <div class="hlist">
          ${renderSwitchRow({ key: 'system.hotReload', compact: true, name: 'Bidirectional Hot-Reload Watcher (inotify)', desc: 'Apply external TOML/KDL edits without restarting SIGV' })}
          ${renderSwitchRow({ key: 'system.autoBackup', compact: true, name: 'Auto-Snapshot Before Write', desc: 'Keep rolling 5-version backup in ~/.local/state/sigv/backups' })}
        </div>
        <div class="hlist" style="margin-top:6px">
          ${configFiles.map(cf => {
            const cnt = S.getPageModCount(cf.page);
            return `
              <div class="hrow compact">
                <div class="hrow-l">
                  <span class="reg sm ${cnt ? 'sec' : ''}"></span>
                  <div class="hrow-txt">
                    <div class="hrow-name mono" style="font-size:12px">${esc(cf.file)} ${cnt ? `<span class="tag0 sec">${cnt} MODIFIED</span>` : '<span class="tag0">SYNCED</span>'}</div>
                    <div class="hrow-desc">${esc(cf.desc)}</div>
                  </div>
                </div>
                <div class="hrow-r">
                  <button class="btn0 sm" type="button" data-inspect-file="${cf.page}">Inspect Diff</button>
                </div>
              </div>`;
          }).join('')}
        </div>
        <div style="display:flex;gap:8px;flex-wrap:wrap;margin-top:8px">
          <button class="btn0 pri" type="button" data-act="export-bundle">${S.icon('dl', 13)} Export Full Backup (.json)</button>
          <button class="btn0" type="button" data-act="export-motion">${S.icon('dl', 13)} motion-tokens.json</button>
          <button class="btn0" type="button" data-act="export-chroma">${S.icon('dl', 13)} chroma-tokens.json</button>
          <button class="btn0 warn" type="button" data-act="factory-reset" style="margin-left:auto">↺ Factory Reset All</button>
        </div>
      </div>`;
  }

  /* ---------------------------------------------------------------- Dispatcher */
  function renderPage(pageId) {
    switch (pageId) {
      case 'network':    return renderNetwork();
      case 'bluetooth':  return renderBluetooth();
      case 'audio':      return renderAudio();
      case 'displays':   return renderDisplays();
      case 'input':      return renderInput();
      case 'power':      return renderPower();
      case 'appearance': return renderAppearance();
      case 'surfaces':   return renderSurfaces();
      case 'widgets':    return renderWidgets();
      case 'motion':     return renderMotion();
      case 'system':     return renderSystem();
      default:           return renderAppearance();
    }
  }

  window.SIGV_PAGES = {
    renderPage,
  };
})();
