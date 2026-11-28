/* ==========================================================================
   SIGV // Stage 3 — Unified Settings State, Change Tracker, Search Index
   & Bidirectional TOML / KDL Config Diff Generator
   ========================================================================== */
(function () {
  'use strict';

  /* ---------------------------------------------------------------- Icons (1.5px Square Miter) */
  const ICON_PATHS = {
    wifi:      '<path d="M1.5 6.25 8 2l6.5 4.25M4.25 9.25 8 6.75l3.75 2.5"/><rect class="f" x="7" y="11.5" width="2" height="2"/>',
    eth:       '<rect x="2" y="2.5" width="12" height="10"/><path d="M5 12.5v2M11 12.5v2M5 5.5v3M8 5.5v3M11 5.5v3"/>',
    bt:        '<path d="M4.5 4.75 11.25 10.75 8 13.75V2.25l3.25 3-6.75 6"/>',
    vol:       '<path d="M2 6h3l4-3.25v10.5L5 10H2z"/><path d="M11 5.5 12.5 8 11 10.5M13 3.5 15 8l-2 4.5"/>',
    mute:      '<path d="M2 6h3l4-3.25v10.5L5 10H2z"/><path d="M11 6l4 4M15 6l-4 4"/>',
    mic:       '<rect x="6" y="1.75" width="4" height="7.5"/><path d="M3.5 7v2.5l2 2h5l2-2V7M8 11.5v2.75M5.25 14.25h5.5"/>',
    micoff:    '<rect x="6" y="1.75" width="4" height="7.5"/><path d="M3.5 7v2.5l2 2h5l2-2V7M8 11.5v2.75M5.25 14.25h5.5M2 2l12 12"/>',
    display:   '<rect x="1.75" y="2.25" width="12.5" height="8.75"/><path d="M5.5 13.75h5M8 11v2.75"/>',
    input:     '<rect x="1.75" y="3.5" width="12.5" height="9"/><rect class="f" x="4" y="6" width="1.5" height="1.5"/><rect class="f" x="7.25" y="6" width="1.5" height="1.5"/><rect class="f" x="10.5" y="6" width="1.5" height="1.5"/><path d="M4.5 10h7"/>',
    power:     '<path d="M9.5 1.75 3.75 9h4.5l-1.5 5.25L12.5 7H8z"/>',
    bat:       '<rect x="1.75" y="4.75" width="11.5" height="6.5"/><rect class="f" x="13.25" y="6.5" width="1.5" height="3"/><rect class="f" x="3.5" y="6.5" width="7.25" height="3"/>',
    palette:   '<rect x="2" y="2" width="5.5" height="5.5"/><rect x="8.5" y="2" width="5.5" height="5.5"/><rect x="2" y="8.5" width="5.5" height="5.5"/><rect class="f" x="8.5" y="8.5" width="5.5" height="5.5"/>',
    layers:    '<path d="M8 2 14.25 5.5 8 9 1.75 5.5zM1.75 8.75 8 12.25l6.25-3.5M1.75 11.75 8 15 14.25 11.75"/>',
    widgets:   '<rect x="1.75" y="1.75" width="5.5" height="7.5"/><rect x="8.75" y="1.75" width="5.5" height="4.5"/><rect x="8.75" y="7.75" width="5.5" height="6.5"/><rect x="1.75" y="10.75" width="5.5" height="3.5"/>',
    motion:    '<path d="M2 13.5C3.5 4 6.5 2.5 14 2.5"/><rect class="f" x="1.5" y="12.5" width="2.5" height="2.5"/><rect class="f" x="12.5" y="1.5" width="2.5" height="2.5"/>',
    system:    '<path d="M5.5 1.75h5l3.75 3.75v5l-3.75 3.75h-5L1.75 10.5v-5z"/><rect x="6" y="6" width="4" height="4"/>',
    vpn:       '<path d="M8 1.5 13.5 4v4.5L8 14.5 2.5 8.5V4z"/><rect class="f" x="7" y="6.5" width="2" height="3.5"/>',
    proxy:     '<path d="M8 1.5 14 5v6l-6 3.5L2 11V5z"/><path d="M5.5 8h5M8 5.5v5"/>',
    bri:       '<rect x="5.25" y="5.25" width="5.5" height="5.5"/><path d="M8 1v2M8 13v2M1 8h2M13 8h2M3 3l1.25 1.25M11.75 11.75 13 13M13 3l-1.25 1.25M4.25 11.75 3 13"/>',
    night:     '<path d="M11.25 2.5H6.5l-3 3v5l3 3h4.75L8.75 11V5z"/>',
    term:      '<rect x="1.75" y="2.75" width="12.5" height="10.5"/><path d="M4.5 6 7 8l-2.5 2M8.5 10.5h3"/>',
    globe:     '<path d="M8 1.5 14.5 8 8 14.5 1.5 8zM1.5 8h13M8 1.5 5.25 8 8 14.5 10.75 8z"/>',
    audio:     '<path d="M2 8h2l1.5-4.5L8 12.5 10.5 5 12 8h2"/>',
    chat:      '<path d="M1.75 2.25h12.5v8.5H7l-3 3v-3H1.75z"/>',
    lock:      '<rect x="2.75" y="7.25" width="10.5" height="7"/><path d="M5 7.25v-3l1.5-2h3l1.5 2v3"/>',
    sync:      '<path d="M13 7.5V3H8.5M3 8.5V13h4.5M3 7.5 7.5 3M13 8.5 8.5 13"/>',
    chevDown:  '<path d="M3.5 5.5 8 10l4.5-4.5"/>',
    chevUp:    '<path d="M3.5 10.5 8 6l4.5 4.5"/>',
    copy:      '<rect x="5" y="5" width="8.5" height="8.5"/><path d="M11 5V2.5H2.5V11H5"/>',
    upload:    '<path d="M8 11V2.5M4.5 6 8 2.5 11.5 6M2 13.75h12"/>',
    dl:        '<path d="M8 1.75v8.5M4.5 7 8 10.5 11.5 7M2 14.25h12"/>',
    play:      '<path class="f" d="M4 2.5v11L13 8z"/>',
    pause:     '<rect class="f" x="4" y="3" width="3" height="10"/><rect class="f" x="9" y="3" width="3" height="10"/>',
    warn:      '<path d="M8 2 14.5 13.5H1.5z"/><path d="M8 6.5v3.25"/><rect class="f" x="7.25" y="11" width="1.5" height="1.5"/>',
    check:     '<path d="M2.5 8.5 6 12l7.5-8"/>',
    close:     '<path d="M4 4l8 8M12 4l-8 8"/>',
    gear:      '<path d="M5.5 1.75h5l3.75 3.75v5l-3.75 3.75h-5L1.75 10.5v-5z"/><rect x="6" y="6" width="4" height="4"/>',
    dnd:       '<rect x="2.25" y="2.25" width="11.5" height="11.5"/><path d="M5 8h6"/>',
  };

  function icon(name, size) {
    size = size || 15;
    return `<svg class="ic" width="${size}" height="${size}" viewBox="0 0 16 16" aria-hidden="true">${ICON_PATHS[name] || ''}</svg>`;
  }

  const DISTROS = [
    { id: 'eos',    name: 'EndeavourOS', cp: '&#xF322;' },
    { id: 'arch',   name: 'Arch Linux',  cp: '&#xF303;' },
    { id: 'nix',    name: 'NixOS',       cp: '&#xF313;' },
    { id: 'sigv',   name: 'SIGV Vector', cp: null },
    { id: 'fedora', name: 'Fedora',      cp: '&#xF30A;' },
    { id: 'tux',    name: 'Linux Tux',   cp: '&#xF31A;' },
  ];

  function distroMark(kind) {
    if (kind === 'sigv') {
      return `<svg width="15" height="15" viewBox="0 0 16 16" aria-hidden="true">
        <path d="M2 12L9 2h4.5L6.5 12H2z" fill="currentColor"/>
        <rect x="10.5" y="10.5" width="3.5" height="3.5" fill="var(--v)"/></svg>`;
    }
    const d = DISTROS.find(x => x.id === kind) || DISTROS[0];
    return `<i class="distro-glyph" aria-hidden="true">${d.cp}</i>`;
  }

  /* ---------------------------------------------------------------- Navigation Schema (4 Groups · 11 Domains) */
  const NAV_GROUPS = [
    {
      id: 'g1',
      code: '01',
      label: 'CONNECTIVITY & AUDIO',
      items: [
        { id: 'network',   name: 'Network',          ic: 'wifi' },
        { id: 'bluetooth', name: 'Bluetooth',        ic: 'bt' },
        { id: 'audio',     name: 'Audio',            ic: 'vol' },
      ],
    },
    {
      id: 'g2',
      code: '02',
      label: 'HARDWARE & NIRI',
      items: [
        { id: 'displays',  name: 'Displays',         ic: 'display' },
        { id: 'input',     name: 'Input & Keybinds', ic: 'input' },
        { id: 'power',     name: 'Power & Thermal',  ic: 'power' },
      ],
    },
    {
      id: 'g3',
      code: '03',
      label: 'SIGV SHELL',
      items: [
        { id: 'appearance', name: 'Appearance',      ic: 'palette' },
        { id: 'surfaces',   name: 'Surfaces',        ic: 'layers' },
        { id: 'widgets',    name: 'Widgets',         ic: 'widgets' },
        { id: 'motion',     name: 'Motion & Eco',    ic: 'motion' },
      ],
    },
    {
      id: 'g4',
      code: '04',
      label: 'SYSTEM',
      items: [
        { id: 'system',    name: 'System & Config',  ic: 'system' },
      ],
    },
  ];

  const PAGE_META = {
    network: {
      title: 'Network',
      sub: 'WI-FI · ETHERNET · TAILSCALE & WIREGUARD · PROXY',
      file: '~/.config/sigv/network.toml',
      lang: 'toml',
      defaultInsp: 'stage',
      tabs: [
        { id: 'wifi', label: 'Wi-Fi' },
        { id: 'eth',  label: 'Ethernet' },
        { id: 'vpn',  label: 'VPN' },
        { id: 'proxy', label: 'Proxy' },
      ],
    },
    bluetooth: {
      title: 'Bluetooth',
      sub: 'BLUEZ ADAPTER · PAIRED DEVICES · LDAC / AAC / SBC',
      file: '~/.config/sigv/bluetooth.toml',
      lang: 'toml',
      defaultInsp: 'stage',
      tabs: null,
    },
    audio: {
      title: 'Audio',
      sub: 'PIPEWIRE ACOUSTICS · 42PX FADERS · PER-APP MIXER',
      file: '~/.config/sigv/audio.toml',
      lang: 'toml',
      defaultInsp: 'stage',
      tabs: null,
    },
    displays: {
      title: 'Displays',
      sub: 'NIRI MULTI-MONITOR TOPOLOGY · SCALE · VRR · BAR MOUNT',
      file: '~/.config/niri/config.kdl',
      lang: 'kdl',
      defaultInsp: 'stage',
      tabs: null,
    },
    input: {
      title: 'Input & Keybinds',
      sub: 'NIRI & SIGV KEYBINDS · CONFLICT GUARD · FCITX5',
      file: '~/.config/niri/config.kdl',
      lang: 'kdl',
      defaultInsp: 'hide',
      tabs: [
        { id: 'keybinds', label: 'Keybinds' },
        { id: 'keyboard', label: 'Keyboard & IME' },
        { id: 'pointer',  label: 'Pointer & Touchpad' },
      ],
    },
    power: {
      title: 'Power & Thermal',
      sub: 'BATTERY 80% CONSERVATION · THERMAL · IGPU WATCHDOG',
      file: '~/.config/sigv/power.toml',
      lang: 'toml',
      defaultInsp: 'hide',
      tabs: null,
    },
    appearance: {
      title: 'Appearance',
      sub: '29 WALLPAPERS · ONE UI OKLCH 6-COLOR STUDIO',
      file: '~/.config/sigv/theme.toml',
      lang: 'toml',
      defaultInsp: 'stage',
      tabs: null,
    },
    surfaces: {
      title: 'Surfaces',
      sub: '8 LOCKED V1.0 SHELL SURFACES · LIVE STAGE SYNC',
      file: '~/.config/sigv/surfaces.toml',
      lang: 'toml',
      defaultInsp: 'stage',
      tabs: [
        { id: 'bar',      label: 'Bar & Tray' },
        { id: 'control',  label: 'Control C2' },
        { id: 'inbox',    label: 'Inbox' },
        { id: 'media',    label: 'Media & OSD' },
        { id: 'launcher', label: 'Launcher & Notify' },
      ],
    },
    widgets: {
      title: 'Widgets',
      sub: 'PANEL SLOTS · STANDALONE SIGV-WIDGET-* · ZERO-IDLE',
      file: '~/.config/sigv/widgets.toml',
      lang: 'toml',
      defaultInsp: 'stage',
      tabs: null,
    },
    motion: {
      title: 'Motion & Eco',
      sub: 'SIGV EXPO WIN8 VELOCITY · BEZIER STUDIO · IGPU BUDGET',
      file: '~/.config/sigv/motion.toml',
      lang: 'toml',
      defaultInsp: 'stage',
      tabs: null,
    },
    system: {
      title: 'System & Config',
      sub: 'NIRI 26.04 PROTOCOL AUDIT · TOML / KDL GOVERNANCE',
      file: '~/.config/niri/config.kdl',
      lang: 'kdl',
      defaultInsp: 'hide',
      tabs: null,
    },
  };

  /* ---------------------------------------------------------------- Canonical Defaults */
  function createDefaults() {
    return {
      network: {
        wifiEnabled: true,
        activeSsid: 'Atlas 5G',
        ethMode: 'dhcp',
        ethIp: '192.168.1.42/24',
        ethDns: '1.1.1.1, 9.9.9.9',
        ethMtu: 1500,
        tailscale: true,
        tsExitNode: 'HK-Edge-01',
        tsMagicDns: true,
        wgHome: false,
        wgWork: true,
        proxyMode: 'rule',
        proxyHttp: '127.0.0.1:7890',
        proxySocks: '127.0.0.1:7891',
        proxyBypass: 'localhost, 127.0.0.1, 10.0.0.0/8, *.local',
      },
      bluetooth: {
        enabled: true,
        discoverable: false,
        devices: [
          { id: 'xm5',   name: 'Sony WH-1000XM5',   kind: 'Headphones', connected: true,  battery: 84, codec: 'LDAC', codecs: ['LDAC', 'AAC', 'SBC'], mac: '88:C9:E8:41:2B:9A', rssi: -52, profile: 'A2DP Sink · 990 kbps' },
          { id: 'q1pro', name: 'Keychron Q1 Pro',   kind: 'Keyboard',   connected: true,  battery: 92, codec: 'HID',  codecs: [],                     mac: 'DC:2C:26:09:4F:11', rssi: -46, profile: 'BLE HID · 1000 Hz' },
          { id: 'mx3s',  name: 'MX Master 3S',      kind: 'Pointer',    connected: false, battery: 67, codec: 'HID',  codecs: [],                     mac: 'E4:5F:01:82:CA:30', rssi: -61, profile: 'BLE HID · Bolt' },
          { id: 'app2',  name: 'AirPods Pro 2',     kind: 'Earbuds',    connected: false, battery: 78, codec: 'AAC',  codecs: ['AAC', 'SBC'],         mac: '3C:A6:F6:77:1D:04', rssi: -58, profile: 'A2DP Sink · 256 kbps' },
        ],
      },
      audio: {
        outputId: 'speakers',
        outVol: 68,
        outMuted: false,
        inputId: 'array-mic',
        inGain: 62,
        inMuted: false,
        rnnoise: true,
        profile: 'Analog Stereo',
        quantum: 256,
        sampleRate: 48000,
        streams: [
          { id: 'spotify', name: 'Spotify',  ic: 'audio', vol: 76, muted: false, sink: 'speakers', state: 'Playing · 48kHz' },
          { id: 'firefox', name: 'Firefox',  ic: 'globe', vol: 64, muted: false, sink: 'speakers', state: 'Idle · WebAudio' },
          { id: 'ghostty', name: 'Ghostty',  ic: 'term',  vol: 40, muted: false, sink: 'speakers', state: 'Bell · Ready' },
          { id: 'discord', name: 'Discord',  ic: 'chat',  vol: 88, muted: false, sink: 'xm5',      state: 'Voice · 48kHz' },
        ],
      },
      displays: {
        barPolicy: 'primary',
        nightLight: false,
        nightTemp: 4200,
        brightness: 84,
        outputs: [
          { id: 'eDP-1',    model: 'BOE NV156FHM-NY8',    enabled: true,  primary: false, res: '1920x1080', hz: 120, scale: 1.25, transform: 'normal', vrr: 'off',       x: 0,    y: 360, modes: ['1920x1080', '1600x900', '1280x720'], rates: [60, 120] },
          { id: 'DP-1',     model: 'LG UltraGear 27GP850', enabled: true, primary: true,  res: '2560x1440', hz: 165, scale: 1.0,  transform: 'normal', vrr: 'on-demand', x: 1536, y: 0,   modes: ['2560x1440', '1920x1080', '1600x900'], rates: [60, 120, 144, 165] },
          { id: 'HDMI-A-1', model: 'Dell U2422H Portrait', enabled: false, primary: false, res: '1920x1080', hz: 60,  scale: 1.0,  transform: '90',     vrr: 'off',       x: 4160, y: 0,   modes: ['1920x1080', '1680x1050'],             rates: [60, 75] },
        ],
      },
      input: {
        repeatDelay: 280,
        repeatRate: 35,
        xkbLayout: 'us',
        capsRemap: 'escape',
        fcitx5: true,
        imeDefault: '拼',
        ptrSpeed: 0.15,
        accelProfile: 'flat',
        naturalScroll: true,
        tapClick: true,
        dwt: true,
        threeFinger: 'workspaces',
        keybinds: [
          { id: 'kb-launch',   cat: 'SIGV Shell', target: 'sigv', action: 'sigv launcher',          desc: 'Open 640px command launcher',          combo: 'Mod+D' },
          { id: 'kb-ctrl',     cat: 'SIGV Shell', target: 'sigv', action: 'sigv toggle control',    desc: 'Toggle C2 Bento control center',       combo: 'Mod+A' },
          { id: 'kb-inbox',    cat: 'SIGV Shell', target: 'sigv', action: 'sigv toggle inbox',      desc: 'Toggle weather, calendar & inbox',     combo: 'Mod+N' },
          { id: 'kb-settings', cat: 'SIGV Shell', target: 'sigv', action: 'sigv settings',          desc: 'Open SIGV Desktop Control Center',     combo: 'Mod+Comma' },
          { id: 'kb-term',     cat: 'Windows',    target: 'niri', action: 'spawn "ghostty"',        desc: 'Launch Ghostty GPU terminal',          combo: 'Mod+Return' },
          { id: 'kb-close',    cat: 'Windows',    target: 'niri', action: 'close-window',           desc: 'Close focused Wayland window',         combo: 'Mod+Q' },
          { id: 'kb-col-r',    cat: 'Windows',    target: 'niri', action: 'focus-column-right',     desc: 'Focus next scrolling column right',    combo: 'Mod+L' },
          { id: 'kb-col-l',    cat: 'Windows',    target: 'niri', action: 'focus-column-left',      desc: 'Focus previous scrolling column left', combo: 'Mod+H' },
          { id: 'kb-ws-down',  cat: 'Workspaces', target: 'niri', action: 'focus-workspace-down',   desc: 'Switch to next Niri workspace',        combo: 'Mod+J' },
          { id: 'kb-ws-up',    cat: 'Workspaces', target: 'niri', action: 'focus-workspace-up',     desc: 'Switch to previous Niri workspace',    combo: 'Mod+K' },
          { id: 'kb-over',     cat: 'Compositor', target: 'niri', action: 'toggle-overview',        desc: 'Toggle Niri workspace overview',       combo: 'Mod+O' },
          { id: 'kb-shot',     cat: 'Compositor', target: 'niri', action: 'screenshot',             desc: 'Interactive region screenshot',        combo: 'Print' },
        ],
      },
      power: {
        profile: 'balanced',
        conservation: true,
        chargeLimit: 80,
        dimMin: '5m',
        lockMin: '10m',
        suspendMin: '30m',
        lidAction: 'suspend',
        autoMatteLowBat: true,
        zeroMotionPowerSave: true,
      },
      appearance: {
        wallIdx: 0,
        schemeIdx: 0,
        hueShift: 0,
        chromaCap: 0.20,
        pol: 'dark',
        autoSunPol: false,
        mat: 'blur',
        blurRadius: 26,
        stroke: 'on',
        density: '100',
        fontFamily: 'ibm',
      },
      surfaces: {
        barEdge: 'bottom',
        barDistro: 'eos',
        barStartStyle: 'blade',
        w4Slots: 5,
        wsCount: 5,
        mediaCapsule: true,
        trayClash: true,
        trayTailscale: true,
        trayFcitx: true,
        traySyncthing: false,
        ctrlModules: [
          { id: 'conn',   name: 'Network + Bluetooth Header', enabled: true },
          { id: 'quick',  name: '4×1 Quick Toggle Row',       enabled: true },
          { id: 'faders', name: '42px Recessed Meter Faders', enabled: true },
          { id: 'perf',   name: 'CPU / RAM Telemetry Grid',   enabled: true },
          { id: 'chroma', name: 'Chroma Swatch Footer',       enabled: true },
        ],
        ctrlZeroPoll: true,
        ctrlPollMs: 850,
        inboxCalView: 'week',
        inboxWeather: 'open-meteo',
        inboxTempUnit: 'C',
        inboxSlot: 'agenda',
        inboxQuiet: false,
        mediaAlbumChroma: true,
        mediaFft: true,
        mediaFftSens: 75,
        mediaFftGravity: 'standard',
        mediaPriority: 'spotify,mpd,firefox',
        osdAnchor: 'bottom',
        osdDismissMs: 1400,
        osdOverdrive: 90,
        launcherWidth: 640,
        pinGhostty: true,
        pinHelix: true,
        pinZen: true,
        pinFiles: true,
        pinObsidian: false,
        pinSpotify: false,
        notifyMax: 3,
        notifyTimeout: 5000,
        notifyHoverPause: true,
        dndSignal: true,
        dndCargo: true,
        dndSystemd: true,
        dndDiscord: false,
      },
      widgets: {
        slotTailscale: true,
        slotRecorder: false,
        slotGpuCap: false,
        inboxPlugin: 'agenda',
        barCustomSlot: 'none',
        standalone: [
          { id: 'clock',     ns: 'sigv-widget-clock',     name: 'Clock & Solar',      enabled: true,  layer: 'background', driver: 'Rust Native',   anchor: 'Top-Left',      frameless: false, zeroIdle: true },
          { id: 'telemetry', ns: 'sigv-widget-telemetry', name: 'System Telemetry',   enabled: true,  layer: 'background', driver: 'Rust Native',   anchor: 'Top-Right',     frameless: false, zeroIdle: true },
          { id: 'pomodoro',  ns: 'sigv-widget-pomodoro',  name: 'Focus Pomodoro',     enabled: false, layer: 'overlay',    driver: 'Rust Native',   anchor: 'Bottom-Left',   frameless: false, zeroIdle: true },
          { id: 'lyrics',    ns: 'sigv-widget-lyrics',    name: 'Synced Lyrics',      enabled: true,  layer: 'background', driver: 'Python Socket', anchor: 'Bottom-Center', frameless: true,  zeroIdle: true },
          { id: 'gitci',     ns: 'sigv-widget-gitci',     name: 'Git & Cargo Watch',  enabled: false, layer: 'overlay',    driver: 'Python Socket', anchor: 'Right-Center',  frameless: false, zeroIdle: true },
        ],
      },
      motion: {
        preset: 'expo',
        enterBezier: [0.08, 0.57, 0.27, 1.00],
        exitBezier:  [0.53, 0.00, 0.99, 0.36],
        enterMs: 200,
        exitMs: 155,
        shiftPx: 14,
        staggerMs: 14,
        reveal: 'curtain',
        bladeMs: 160,
        osdInMs: 115,
        osdOutMs: 85,
        osdTrackMs: 95,
        slowScale: 1,
      },
      system: {
        hotReload: true,
        autoBackup: true,
        niriBlurMatch: true,
      },
    };
  }

  function deepClone(obj) {
    return JSON.parse(JSON.stringify(obj));
  }

  const DEFAULTS = createDefaults();
  const state = deepClone(DEFAULTS);

  /* Ephemeral UI / Session State (not tracked as config modifications) */
  const ui = {
    page: 'appearance',
    subTab: {
      network: 'wifi',
      input: 'keybinds',
      surfaces: 'bar',
    },
    inspMode: 'stage', // 'stage' | 'diff' | 'hide'
    inspPinned: false,
    viewMode: 'windowed', // 'windowed' | 'full'
    wallFilter: 'all', // 'all' | 'baseline' | 'dark' | 'bright'
    selectedDisplayId: 'DP-1',
    selectedBtId: 'xm5',
    wifiScanActive: false,
    wifiShowPass: null,
    btScanActive: false,
    kbCategory: 'All',
    kbSearch: '',
    kbRecordingId: null,
    editCurve: 'enter',
    motionPreviewOut: false,
    mediaPreviewPlaying: false,
    savedPresets: [
      { id: 'sp-cyber', name: 'CYBER EMBER', wallIdx: 0, schemeIdx: 0, hueShift: 8, chromaCap: 0.22 },
      { id: 'sp-arctic', name: 'ARCTIC STEEL', wallIdx: 2, schemeIdx: 2, hueShift: -6, chromaCap: 0.14 },
    ],
    wifiNetworks: [
      { ssid: 'Atlas 5G',      band: '5 GHz · Wi-Fi 6E', sig: 4, sec: 'WPA3', rate: '866 Mbps', saved: true,  pass: 'sigv-oklch-2026' },
      { ssid: 'SIGV-Lab-6G',   band: '6 GHz · Wi-Fi 6E', sig: 4, sec: 'WPA3', rate: '1.2 Gbps', saved: true,  pass: 'niri-compositor-26' },
      { ssid: 'Studio-Mesh',   band: '5 GHz · Wi-Fi 6',  sig: 3, sec: 'WPA2', rate: '433 Mbps', saved: true,  pass: 'vector-velocity' },
      { ssid: 'Cafe-Guest',    band: '2.4 GHz',          sig: 2, sec: 'OPEN', rate: '72 Mbps',  saved: false, pass: '' },
      { ssid: 'AndroidAP-5G',  band: '5 GHz',            sig: 3, sec: 'WPA3', rate: '390 Mbps', saved: false, pass: '' },
    ],
    btNearby: [
      { id: 'ch720',  name: 'Sony WH-CH720N',    kind: 'Headphones', battery: 90, codec: 'AAC', codecs: ['AAC', 'SBC'], mac: '40:72:18:C2:90:1F', rssi: -64, profile: 'A2DP Sink · 256 kbps' },
      { id: 'dsense', name: 'DualSense Wireless', kind: 'Gamepad',   battery: 75, codec: 'HID', codecs: [],             mac: 'A0:AB:51:04:7E:88', rssi: -59, profile: 'Bluetooth Gamepad' },
    ],
    diagnosticsStamp: 'Verified · 0.14ms IPC',
  };

  /* ---------------------------------------------------------------- Path Access & Modification Tracking */
  function getByPath(obj, path) {
    const parts = path.split('.');
    let cur = obj;
    for (let i = 0; i < parts.length; i++) {
      if (cur == null) return undefined;
      cur = cur[parts[i]];
    }
    return cur;
  }

  function setByPath(obj, path, val) {
    const parts = path.split('.');
    let cur = obj;
    for (let i = 0; i < parts.length - 1; i++) {
      cur = cur[parts[i]];
    }
    cur[parts[parts.length - 1]] = val;
  }

  function eqVal(a, b) {
    if (a === b) return true;
    if (typeof a === 'object' && typeof b === 'object' && a && b) {
      return JSON.stringify(a) === JSON.stringify(b);
    }
    return false;
  }

  function isKeyMod(path) {
    return !eqVal(getByPath(state, path), getByPath(DEFAULTS, path));
  }

  function resetKey(path) {
    const defVal = getByPath(DEFAULTS, path);
    if (defVal !== undefined) {
      setByPath(state, path, deepClone(defVal));
    }
  }

  function countLeafDiffs(cur, def) {
    if (eqVal(cur, def)) return 0;
    if (Array.isArray(cur) && Array.isArray(def)) {
      if (cur.length !== def.length) return Math.abs(cur.length - def.length) + 1;
      let c = 0;
      for (let i = 0; i < cur.length; i++) {
        if (typeof cur[i] === 'object' && cur[i] !== null) {
          c += countLeafDiffs(cur[i], def[i]);
        } else if (cur[i] !== def[i]) {
          c += 1;
        }
      }
      return c;
    }
    if (typeof cur === 'object' && cur !== null && typeof def === 'object' && def !== null) {
      let c = 0;
      for (const k of Object.keys(def)) {
        c += countLeafDiffs(cur[k], def[k]);
      }
      return c;
    }
    return 1;
  }

  function getPageModCount(pageId) {
    if (!state[pageId] || !DEFAULTS[pageId]) return 0;
    return countLeafDiffs(state[pageId], DEFAULTS[pageId]);
  }

  function getTotalModCount() {
    let total = 0;
    for (const k of Object.keys(DEFAULTS)) {
      total += countLeafDiffs(state[k], DEFAULTS[k]);
    }
    return total;
  }

  function resetPage(pageId) {
    if (DEFAULTS[pageId]) {
      state[pageId] = deepClone(DEFAULTS[pageId]);
    }
  }

  function resetAll() {
    const fresh = createDefaults();
    for (const k of Object.keys(fresh)) {
      state[k] = fresh[k];
    }
  }

  /* ---------------------------------------------------------------- Keybind Conflict Detection */
  function getKeybindConflicts() {
    const map = {};
    for (const kb of state.input.keybinds) {
      const key = kb.combo.trim().toLowerCase();
      if (!map[key]) map[key] = [];
      map[key].push(kb.id);
    }
    const conflicts = new Set();
    for (const k in map) {
      if (map[k].length > 1) {
        map[k].forEach(id => conflicts.add(id));
      }
    }
    return conflicts;
  }

  /* ---------------------------------------------------------------- Live Rail Telemetry Readouts */
  function getRailTelemetry(pageId) {
    const CL = window.SIGV_CHROMA_LIVE;
    switch (pageId) {
      case 'network':
        if (!state.network.wifiEnabled) return 'Wi-Fi Off';
        return state.network.activeSsid || 'Offline';
      case 'bluetooth': {
        if (!state.bluetooth.enabled) return 'Off';
        const cnt = state.bluetooth.devices.filter(d => d.connected).length;
        return `${cnt} active`;
      }
      case 'audio':
        return state.audio.outMuted ? 'MUTE' : `${state.audio.outVol}%`;
      case 'displays': {
        const active = state.displays.outputs.filter(o => o.enabled);
        const maxHz = active.reduce((m, o) => Math.max(m, o.hz), 60);
        return `${active.length}× · ${maxHz}Hz`;
      }
      case 'input':
        return `${state.input.xkbLayout.toUpperCase()} · ${state.input.imeDefault}`;
      case 'power': {
        const pMap = { powersave: 'Eco', balanced: 'Bal', performance: 'Perf' };
        return `82% · ${pMap[state.power.profile] || 'Bal'}`;
      }
      case 'appearance': {
        const w = (CL && CL.WALLS[state.appearance.wallIdx]) || { id: 'W01' };
        return `${w.id} · ${state.appearance.pol === 'dark' ? 'Dark' : 'Light'}`;
      }
      case 'surfaces': {
        const edgeLbl = { bottom: 'Bot', top: 'Top', left: 'Left' }[state.surfaces.barEdge];
        return `8 · ${edgeLbl}`;
      }
      case 'widgets': {
        const cnt = state.widgets.standalone.filter(w => w.enabled).length;
        return `${cnt} live`;
      }
      case 'motion': {
        const nm = { expo: 'Expo', tactical: 'Snap', sculptural: 'Glide', zero: '0ms', custom: 'Custom' };
        return nm[state.motion.preset] || 'Custom';
      }
      case 'system':
        return 'Niri 26.04';
      default:
        return '';
    }
  }

  /* ---------------------------------------------------------------- Global Ctrl+K Search Index */
  const SEARCH_INDEX = [
    // Network
    { page: 'network', sub: 'wifi',  target: 'net-wifi-radio', title: 'Wi-Fi Radio', desc: 'Enable or disable wireless adapter', kw: 'wifi wireless wlan network 网络 无线' },
    { page: 'network', sub: 'wifi',  target: 'net-wifi-list',  title: 'Wi-Fi Networks & Scan', desc: 'Connect, inspect password, or forget SSIDs', kw: 'ssid atlas scan password wifi 密码 扫描' },
    { page: 'network', sub: 'eth',   target: 'net-eth-mode',   title: 'Ethernet IPv4 / DNS / MTU', desc: 'DHCP or static addressing on enp4s0', kw: 'ethernet lan dhcp dns mtu ip 有线' },
    { page: 'network', sub: 'vpn',   target: 'net-vpn-ts',     title: 'Tailscale VPN & Exit Node', desc: 'Toggle Tailscale mesh & exit node routing', kw: 'vpn tailscale exit node magicdns 代理 隧道' },
    { page: 'network', sub: 'vpn',   target: 'net-vpn-wg',     title: 'WireGuard Tunnels', desc: 'Enable wg0-home / wg1-work kernel tunnels', kw: 'wireguard wg vpn tunnel' },
    { page: 'network', sub: 'proxy', target: 'net-proxy-mode', title: 'System Proxy / Clash Rule', desc: 'HTTP / SOCKS5 proxy endpoints & bypass list', kw: 'proxy clash socks5 http 代理' },

    // Bluetooth
    { page: 'bluetooth', target: 'bt-radio',   title: 'Bluetooth Adapter & Scan', desc: 'Power radio, discoverable state, scan nearby', kw: 'bluetooth bluez scan discover 蓝牙 扫描' },
    { page: 'bluetooth', target: 'bt-xm5',     title: 'Bluetooth Audio Codec (LDAC / AAC / SBC)', desc: 'Switch high-bitrate A2DP codec on WH-1000XM5', kw: 'ldac aac sbc codec bluetooth sony audio 编解码' },
    { page: 'bluetooth', target: 'bt-nearby',  title: 'Pair New Bluetooth Devices', desc: 'Discover and pair nearby audio or HID devices', kw: 'pair device bluetooth nearby 配对' },

    // Audio
    { page: 'audio', target: 'aud-out-vol',   title: 'Master Output Volume (42px Fader)', desc: 'PipeWire sink volume with >90% Overdrive guard', kw: 'volume speakers audio pipewire overdrive mute 音量 扬声器' },
    { page: 'audio', target: 'aud-in-gain',   title: 'Microphone Input Gain & Live Meter', desc: 'Page-scoped Zero-Poll mic meter & gain fader', kw: 'mic microphone input gain meter 麦克风' },
    { page: 'audio', target: 'aud-rnnoise',   title: 'RNNoise Mic Suppression', desc: 'Neural background noise gate on capture stream', kw: 'rnnoise noise suppression mic 降噪' },
    { page: 'audio', target: 'aud-streams',   title: 'Per-App Audio Mixer Streams', desc: 'Independent faders & sink routing for Spotify, Firefox, Ghostty, Discord', kw: 'per-app mixer spotify discord firefox stream routing 混音 应用' },
    { page: 'audio', target: 'aud-quantum',   title: 'PipeWire Quantum & Sample Rate', desc: 'Audio latency buffer (64..1024 samples) and 48/96kHz', kw: 'pipewire quantum latency sample rate 48khz 96khz pro audio 采样率' },

    // Displays
    { page: 'displays', target: 'disp-canvas',  title: 'Multi-Monitor Orthogonal Topology', desc: 'Drag & align eDP-1, DP-1, HDMI-A-1 physical layout', kw: 'display monitor topology drag multi-monitor layout 多屏 拓扑 排列' },
    { page: 'displays', target: 'disp-scale',   title: 'Fractional Display Scale', desc: 'Set 1.0x / 1.25x / 1.5x / 1.75x / 2.0x Niri output scale', kw: 'scale fractional dpi hidpi 缩放' },
    { page: 'displays', target: 'disp-vrr',     title: 'Variable Refresh Rate (VRR / Adaptive Sync)', desc: 'Configure Off / On-Demand / On per display', kw: 'vrr freesync gsync refresh 165hz variable 刷新率' },
    { page: 'displays', target: 'disp-bar-pol', title: 'Multi-Monitor sigv-bar Mount Policy', desc: 'Mount bar on Primary, Focus output, or All displays', kw: 'bar multi monitor output mount policy 多屏 底栏' },
    { page: 'displays', target: 'disp-night',   title: 'Night Light Color Temperature', desc: 'Warm color filter and Kelvin temperature fader', kw: 'night light warm kelvin 护眼 夜间 色温' },
    { page: 'displays', target: 'disp-bri',     title: 'Display Brightness (42px Fader)', desc: 'Backlight luminance control synced to desktop', kw: 'brightness backlight display 亮度' },

    // Input & Keybinds
    { page: 'input', sub: 'keybinds', target: 'inp-kb-table',   title: 'Niri & SIGV Keybind Registry & Conflict Detector', desc: 'Search, rebind, and resolve duplicate shortcuts', kw: 'keybind shortcut hotkey conflict niri mod 快捷键 键位 冲突' },
    { page: 'input', sub: 'keyboard', target: 'inp-repeat',     title: 'Keyboard Repeat Delay & Rate', desc: 'Tune key repeat latency and characters per second', kw: 'keyboard repeat delay rate 键盘 重复' },
    { page: 'input', sub: 'keyboard', target: 'inp-ime',        title: 'Fcitx5 Input Method & XKB Layout', desc: 'Switch keyboard layout, Caps Lock remap, and Pinyin/EN', kw: 'fcitx5 ime pinyin layout caps escape 输入法 键盘' },
    { page: 'input', sub: 'pointer',  target: 'inp-accel',      title: 'Pointer Speed & Flat Accel Profile', desc: 'Mouse sensitivity and Flat vs Adaptive acceleration', kw: 'mouse pointer speed flat accel 鼠标 灵敏度' },
    { page: 'input', sub: 'pointer',  target: 'inp-touchpad',   title: 'Touchpad Natural Scroll & 3-Finger Gestures', desc: 'Tap-to-click, disable while typing, Niri swipe gesture', kw: 'touchpad gesture natural scroll tap 触控板 手势' },

    // Power & Thermal
    { page: 'power', target: 'pwr-profile',   title: 'Power & Thermal Profile', desc: 'Switch PowerSave / Balanced / Performance mode', kw: 'power profile performance powersave balanced thermal 电源 性能 功耗' },
    { page: 'power', target: 'pwr-charge',    title: '80% Battery Charge Threshold (Conservation)', desc: 'Protect lithium cells by capping max charge percentage', kw: '80% battery charge threshold conservation limit 电池 充电 阈值 保护' },
    { page: 'power', target: 'pwr-idle',      title: 'Screen Dim, Lock & Auto-Suspend Staircase', desc: 'Configure idle timeout steps and lid close action', kw: 'sleep suspend lock dim idle lid 息屏 休眠 锁屏' },
    { page: 'power', target: 'pwr-igpu',      title: 'iGPU Zero-Idle Energy Watchdog', desc: 'Auto-Matte on low battery & Zero-Motion on PowerSave', kw: 'igpu eco zero idle matte battery 能效 核显' },

    // Appearance
    { page: 'appearance', target: 'app-drop',     title: 'Live Local Wallpaper OKLCH Extractor', desc: 'Drop or upload any image to derive 6-color OKLCH tokens', kw: 'upload drop wallpaper oklch extract chroma 壁纸 提取 上传' },
    { page: 'appearance', target: 'app-walls',    title: '29 Real Wallpaper Library', desc: 'Browse & filter dark/bright wallpapers including Snow Glare', kw: 'wallpaper gallery snow ember ice 29 壁纸 库' },
    { page: 'appearance', target: 'app-schemes',  title: 'One UI 5-Scheme Color Candidates', desc: 'Switch VIVID / ADJACENT / INDUSTRIAL / OBSIDIAN / CHALK', kw: 'scheme palette vivid adjacent industrial obsidian chalk one ui 配色 方案' },
    { page: 'appearance', target: 'app-tuning',   title: 'OKLCH 6-Color Hue Shift & Chroma Cap', desc: 'Fine-tune signal hue, chroma ceiling, and save named presets', kw: 'oklch hue chroma swatch preset 6色 微调 色相' },
    { page: 'appearance', target: 'app-polarity', title: 'Dark / Light Polarity & Sunrise Auto-Switch', desc: 'Obsidian Dark or Mineral Light theme polarity', kw: 'dark light polarity theme theme sunrise 暗色 亮色 极性' },
    { page: 'appearance', target: 'app-material', title: 'Frosted Blur / Matte & Blur Radius (42px Fader)', desc: 'Toggle compositor backdrop blur and adjust blur radius px', kw: 'blur matte frosted radius backdrop glass 模糊 材质 毛玻璃' },
    { page: 'appearance', target: 'app-outline',  title: '1px Adaptive Outline vs 0px Frameless', desc: 'Toggle polarity-matched 1px edge crispness stroke', kw: 'outline border 1px 0px stroke 轮廓 边框' },

    // Surfaces
    { page: 'surfaces', sub: 'bar',      target: 'surf-bar-edge',   title: 'sigv-bar Edge Position (Bottom / Top / Left 48px)', desc: 'Mirror status bar and all surface slide vectors', kw: 'bar edge bottom top left 48px 状态栏 位置 底栏 侧栏' },
    { page: 'surfaces', sub: 'bar',      target: 'surf-bar-distro', title: 'Monochrome Distro Mark & W4 Vernier Slots', desc: 'Pick EndeavourOS/Arch/NixOS/SIGV mark & workspace aperture', kw: 'distro logo endeavour arch nix w4 workspace vernier 图标 工作区' },
    { page: 'surfaces', sub: 'control',  target: 'surf-ctrl-mods',  title: 'Control C2 Bento Module Visibility & Order', desc: 'Show, hide, and reorder Control Center Bento blocks', kw: 'control c2 bento reorder modules 控制中心 模块 排序' },
    { page: 'surfaces', sub: 'control',  target: 'surf-ctrl-poll',  title: 'Control C2 Zero-Poll When Closed', desc: 'Stop /proc/stat & RAM telemetry polling on unmap', kw: 'zero poll telemetry cpu ram 遥测 轮询' },
    { page: 'surfaces', sub: 'inbox',    target: 'surf-inbox-cal',  title: 'Inbox Calendar View, Weather & Bottom Slot', desc: 'Week Strip vs Month Grid, Open-Meteo, Agenda slot', kw: 'inbox calendar week month weather solar 日历 天气 通知' },
    { page: 'surfaces', sub: 'media',    target: 'surf-media-fft',  title: 'Media 32-Band PipeWire FFT Visualizer', desc: 'Logarithmic 32-band spectrum, peak cap & album chroma', kw: 'fft spectrum media visualizer album chroma mpris pipewire 频谱 媒体' },
    { page: 'surfaces', sub: 'media',    target: 'surf-osd-over',   title: 'OSD Anchor & >90% Overdrive Alarm Threshold', desc: 'Configure 48px recessed OSD prism dismiss & tertiary overdrive', kw: 'osd overdrive 90% threshold prism 过载' },
    { page: 'surfaces', sub: 'launcher', target: 'surf-lc-pins',    title: 'Launcher Bento Pins & Notify Stack Rules', desc: 'Configure empty-state app pins, max notifications & DND allowlist', kw: 'launcher notify stack dnd pins 启动器 通知 免打扰' },

    // Widgets
    { page: 'widgets', target: 'wid-slots',      title: 'Panel Slot Extensions (Control / Inbox / Bar)', desc: 'Attach Tailscale, Screen Recorder, or GPU cap Bento cards', kw: 'slot widget panel extension control inbox 插件 槽位' },
    { page: 'widgets', target: 'wid-standalone', title: 'Standalone sigv-widget-* Desktop Widgets', desc: 'Clock & Solar, Telemetry, Pomodoro, Lyrics, Git/Cargo + Zero-Idle Guard', kw: 'widget standalone desktop clock lyrics pomodoro python rust occlusion 小组件 桌面' },

    // Motion & Eco
    { page: 'motion', target: 'mot-presets',  title: 'Motion Personality Presets (SIGV Expo / Snap / Glide / Zero)', desc: 'Win8-inspired non-linear velocity profiles with 0% overshoot', kw: 'motion preset expo tactical sculptural zero win8 动效 预设' },
    { page: 'motion', target: 'mot-bezier',   title: 'Zero-Overshoot SVG Cubic-Bezier Editor', desc: 'Drag enter/exit control points clamped strictly to [0, 1]', kw: 'bezier cubic curve overshoot graph editor 贝塞尔 曲线 回弹' },
    { page: 'motion', target: 'mot-timings',  title: 'Enter/Exit Duration, Axial Shift & Stagger', desc: 'Tune 200ms/155ms timing, 14px vector shift & 60ms stagger cap', kw: 'duration ms shift stagger reveal curtain blade 时长 位移 交错' },
    { page: 'motion', target: 'mot-playback', title: 'Slow-Motion Live Stage Replay (1.0× / 0.5× / 0.25×)', desc: 'Test motion curves in slow motion on the Live Stage', kw: 'slow motion 0.25x 0.5x replay test 慢放 试播' },
    { page: 'motion', target: 'mot-eco',      title: 'iGPU Zero-Idle Frame & Wakeup Budget', desc: 'Audit rest GPU usage (0.0%) and wgpu quad batch counts', kw: 'zero idle gpu wakeup quad budget 核显 零唤醒 功耗' },

    // System & Config
    { page: 'system', target: 'sys-diag',   title: 'Niri 26.04 Protocol & ext-background-effect Audit', desc: 'Verify Wayland layer-shell, blur protocol & IPC socket', kw: 'niri 26.04 ext-background-effect protocol ipc audit 自检 协议' },
    { page: 'system', target: 'sys-kdl',    title: 'Niri layer-rule Blur Snippet Generator', desc: 'Copy ready-to-use KDL backdrop blur rules for SIGV', kw: 'layer-rule kdl snippet blur niri 片段' },
    { page: 'system', target: 'sys-files',  title: 'TOML / KDL Config Hot-Reload & Backup Export', desc: 'Inspect modified files, export JSON tokens or factory reset', kw: 'toml kdl config hot-reload export backup factory reset 配置 备份 导出' },
  ];

  /* ---------------------------------------------------------------- Bidirectional TOML / KDL Generator & Line Diff */
  function fmtB(b) {
    return `[${b.map(v => Number(v).toFixed(2)).join(', ')}]`;
  }

  function generateConfigText(pageId, s) {
    const CL = window.SIGV_CHROMA_LIVE;
    const wall = (CL && CL.WALLS[s.appearance.wallIdx]) || { id: 'W01', file: 'wallhaven-w55m8x.jpg' };
    const schemeName = (CL && CL.SCHEME_NAMES[s.appearance.schemeIdx]) || 'VIVID';

    switch (pageId) {
      case 'network':
        return [
          '# ~/.config/sigv/network.toml',
          '[wifi]',
          `enabled = ${s.network.wifiEnabled}`,
          `active_ssid = "${s.network.activeSsid}"`,
          'scan_timeout_ms = 1800',
          '',
          '[ethernet]',
          'interface = "enp4s0"',
          `mode = "${s.network.ethMode}"`,
          `ipv4 = "${s.network.ethIp}"`,
          `dns = "${s.network.ethDns}"`,
          `mtu = ${s.network.ethMtu}`,
          '',
          '[vpn.tailscale]',
          `enabled = ${s.network.tailscale}`,
          `exit_node = "${s.network.tsExitNode}"`,
          `magic_dns = ${s.network.tsMagicDns}`,
          '',
          '[vpn.wireguard]',
          `wg0_home = ${s.network.wgHome}`,
          `wg1_work = ${s.network.wgWork}`,
          '',
          '[proxy]',
          `mode = "${s.network.proxyMode}"`,
          `http = "${s.network.proxyHttp}"`,
          `socks5 = "${s.network.proxySocks}"`,
          `bypass = "${s.network.proxyBypass}"`,
        ].join('\n');

      case 'bluetooth': {
        const lines = [
          '# ~/.config/sigv/bluetooth.toml',
          '[adapter]',
          `powered = ${s.bluetooth.enabled}`,
          `discoverable = ${s.bluetooth.discoverable}`,
          'scan_auto_stop_ms = 2000',
          '',
        ];
        s.bluetooth.devices.forEach(d => {
          lines.push(`[[devices]]`);
          lines.push(`id = "${d.id}"`);
          lines.push(`name = "${d.name}"`);
          lines.push(`connected = ${d.connected}`);
          lines.push(`codec = "${d.codec}"`);
          lines.push('');
        });
        return lines.join('\n').trimEnd();
      }

      case 'audio': {
        const lines = [
          '# ~/.config/sigv/audio.toml',
          '[pipewire]',
          `default_sink = "${s.audio.outputId}"`,
          `master_volume_pct = ${s.audio.outVol}`,
          `master_muted = ${s.audio.outMuted}`,
          `default_source = "${s.audio.inputId}"`,
          `mic_gain_pct = ${s.audio.inGain}`,
          `mic_muted = ${s.audio.inMuted}`,
          `rnnoise_suppression = ${s.audio.rnnoise}`,
          `profile = "${s.audio.profile}"`,
          `quantum = ${s.audio.quantum}`,
          `sample_rate_hz = ${s.audio.sampleRate}`,
          'meter_page_scoped_zero_poll = true',
          '',
        ];
        s.audio.streams.forEach(st => {
          lines.push(`[streams.${st.id}]`);
          lines.push(`volume_pct = ${st.vol}`);
          lines.push(`muted = ${st.muted}`);
          lines.push(`route_sink = "${st.sink}"`);
        });
        return lines.join('\n');
      }

      case 'displays': {
        const lines = [
          '// ~/.config/niri/config.kdl (outputs)',
          `// SIGV Multi-Monitor Bar Policy: ${s.displays.barPolicy}`,
          '',
        ];
        s.displays.outputs.forEach(o => {
          const [rw, rh] = o.res.split('x');
          lines.push(`output "${o.id}" {`);
          if (!o.enabled) {
            lines.push('    off');
          } else {
            lines.push(`    mode "${rw}x${rh}@${o.hz}.000"`);
            lines.push(`    scale ${o.scale}`);
            lines.push(`    transform "${o.transform}"`);
            lines.push(`    position x=${o.x} y=${o.y}`);
            if (o.vrr === 'on') lines.push('    variable-refresh-rate');
            else if (o.vrr === 'on-demand') lines.push('    variable-refresh-rate on-demand=true');
            else lines.push('    // variable-refresh-rate off');
            if (o.primary) lines.push('    focus-at-startup');
          }
          lines.push('}');
          lines.push('');
        });
        lines.push('// ~/.config/sigv/display.toml');
        lines.push(`bar_mount_policy = "${s.displays.barPolicy}"`);
        lines.push(`brightness_pct = ${s.displays.brightness}`);
        lines.push(`night_light = ${s.displays.nightLight}`);
        lines.push(`night_temp_k = ${s.displays.nightTemp}`);
        return lines.join('\n');
      }

      case 'input': {
        const lines = [
          '// ~/.config/niri/config.kdl (input & binds)',
          'input {',
          '    keyboard {',
          `        xkb { layout "${s.input.xkbLayout}"; options "${s.input.capsRemap === 'escape' ? 'caps:escape' : s.input.capsRemap === 'ctrl' ? 'ctrl:nocaps' : ''}"; }`,
          `        repeat-delay ${s.input.repeatDelay}`,
          `        repeat-rate ${s.input.repeatRate}`,
          '    }',
          '    touchpad {',
          `        ${s.input.tapClick ? 'tap' : '// tap off'}`,
          `        ${s.input.dwt ? 'dwt' : '// dwt off'}`,
          `        ${s.input.naturalScroll ? 'natural-scroll' : '// natural-scroll off'}`,
          `        accel-speed ${Number(s.input.ptrSpeed).toFixed(2)}`,
          `        accel-profile "${s.input.accelProfile}"`,
          '    }',
          '}',
          '',
          `// Fcitx5 IME: enabled=${s.input.fcitx5} default="${s.input.imeDefault}" swipe3="${s.input.threeFinger}"`,
          'binds {',
        ];
        s.input.keybinds.forEach(kb => {
          const rhs = kb.target === 'sigv' ? `spawn "sigv" ${kb.action.replace('sigv ', '').split(' ').map(p => `"${p}"`).join(' ')};` : `${kb.action};`;
          lines.push(`    ${kb.combo.padEnd(13)} { ${rhs} }`);
        });
        lines.push('}');
        return lines.join('\n');
      }

      case 'power':
        return [
          '# ~/.config/sigv/power.toml',
          '[profile]',
          `active = "${s.power.profile}"`,
          '',
          '[battery]',
          `conservation_mode = ${s.power.conservation}`,
          `charge_threshold_pct = ${s.power.chargeLimit}`,
          '',
          '[idle_staircase]',
          `dim_after = "${s.power.dimMin}"`,
          `lock_after = "${s.power.lockMin}"`,
          `suspend_after = "${s.power.suspendMin}"`,
          `lid_close = "${s.power.lidAction}"`,
          '',
          '[igpu_zero_idle]',
          `auto_matte_below_20pct = ${s.power.autoMatteLowBat}`,
          `zero_motion_on_powersave = ${s.power.zeroMotionPowerSave}`,
          'rest_gpu_target_pct = 0.0',
          'rest_wakeups_per_sec = 0',
        ].join('\n');

      case 'appearance':
        return [
          '# ~/.config/sigv/theme.toml',
          '[wallpaper]',
          `id = "${wall.id}"`,
          `path = "~/Wallpapers/${wall.file}"`,
          '',
          '[chroma_oklch]',
          `scheme = "${schemeName.toLowerCase()}"`,
          `hue_shift_deg = ${s.appearance.hueShift}`,
          `chroma_cap = ${Number(s.appearance.chromaCap).toFixed(2)}`,
          'worst_case_blur_wcag_lock = true',
          '',
          '[surface]',
          `polarity = "${s.appearance.pol}"`,
          `auto_sunrise_sunset = ${s.appearance.autoSunPol}`,
          `material = "${s.appearance.mat}"`,
          `blur_radius_px = ${s.appearance.mat === 'blur' ? s.appearance.blurRadius : 0}`,
          `outline_stroke = "${s.appearance.stroke === 'on' ? '1px' : '0px'}"`,
          'border_radius_px = 0',
          '',
          '[typography]',
          `font_stack = "${s.appearance.fontFamily}"`,
          `scale_pct = ${s.appearance.density}`,
          'tabular_nums = true',
        ].join('\n');

      case 'surfaces': {
        const modOrder = s.surfaces.ctrlModules.filter(m => m.enabled).map(m => `"${m.id}"`).join(', ');
        const pins = ['ghostty', 'helix', 'zen', 'files', 'obsidian', 'spotify']
          .filter(k => s.surfaces['pin' + k[0].toUpperCase() + k.slice(1)])
          .map(k => `"${k}"`).join(', ');
        return [
          '# ~/.config/sigv/surfaces.toml',
          '[sigv_bar]',
          `edge = "${s.surfaces.barEdge}"`,
          `distro_mark = "${s.surfaces.barDistro}"`,
          `start_active_style = "${s.surfaces.barStartStyle}"`,
          `w4_viewport_slots = ${s.surfaces.w4Slots}`,
          `simulated_workspaces = ${s.surfaces.wsCount}`,
          `center_media_capsule = ${s.surfaces.mediaCapsule}`,
          `tray_pins = [${['Clash', 'Tailscale', 'Fcitx', 'Syncthing'].filter(x => s.surfaces['tray' + x]).map(x => `"${x.toLowerCase()}"`).join(', ')}]`,
          '',
          '[sigv_control]',
          `modules = [${modOrder}]`,
          `zero_poll_when_closed = ${s.surfaces.ctrlZeroPoll}`,
          `poll_interval_ms = ${s.surfaces.ctrlPollMs}`,
          '',
          '[sigv_inbox]',
          `default_calendar = "${s.surfaces.inboxCalView}"`,
          `weather_provider = "${s.surfaces.inboxWeather}"`,
          `temp_unit = "${s.surfaces.inboxTempUnit}"`,
          `calendar_slot = "${s.surfaces.inboxSlot}"`,
          `quiet_hours = ${s.surfaces.inboxQuiet}`,
          '',
          '[sigv_media_osd]',
          `per_track_album_chroma = ${s.surfaces.mediaAlbumChroma}`,
          `pipewire_fft_32band = ${s.surfaces.mediaFft}`,
          `fft_sensitivity_pct = ${s.surfaces.mediaFftSens}`,
          `fft_peak_gravity = "${s.surfaces.mediaFftGravity}"`,
          `mpris_priority = "${s.surfaces.mediaPriority}"`,
          `osd_anchor = "${s.surfaces.osdAnchor}"`,
          `osd_dismiss_ms = ${s.surfaces.osdDismissMs}`,
          `osd_overdrive_pct = ${s.surfaces.osdOverdrive}`,
          '',
          '[sigv_launcher_notify]',
          `launcher_width_px = ${s.surfaces.launcherWidth}`,
          `bento_pins = [${pins}]`,
          `notify_max_visible = ${s.surfaces.notifyMax}`,
          `notify_timeout_ms = ${s.surfaces.notifyTimeout}`,
          `notify_hover_pause = ${s.surfaces.notifyHoverPause}`,
        ].join('\n');
      }

      case 'widgets': {
        const lines = [
          '# ~/.config/sigv/widgets.toml',
          '[panel_slots]',
          `control_tailscale_2x1 = ${s.widgets.slotTailscale}`,
          `control_recorder_1x1 = ${s.widgets.slotRecorder}`,
          `control_gpu_cap_2x1 = ${s.widgets.slotGpuCap}`,
          `inbox_bottom_slot = "${s.widgets.inboxPlugin}"`,
          `bar_custom_slot = "${s.widgets.barCustomSlot}"`,
          '',
        ];
        s.widgets.standalone.forEach(w => {
          lines.push(`[[standalone]]`);
          lines.push(`namespace = "${w.ns}"`);
          lines.push(`enabled = ${w.enabled}`);
          lines.push(`layer = "${w.layer}"`);
          lines.push(`driver = "${w.driver}"`);
          lines.push(`frameless = ${w.frameless}`);
          lines.push(`occlusion_zero_idle = ${w.zeroIdle}`);
          lines.push('');
        });
        return lines.join('\n').trimEnd();
      }

      case 'motion':
        return [
          '# ~/.config/sigv/motion.toml',
          '# SIGV Velocity Contract · Zero Overshoot · Zero Idle GPU',
          '[velocity]',
          `preset = "${s.motion.preset}"`,
          'border_radius_px = 0',
          'overshoot_allowed = false',
          `reveal_grammar = "${s.motion.reveal}"`,
          `enter_cubic_bezier = ${fmtB(s.motion.enterBezier)}`,
          `exit_cubic_bezier = ${fmtB(s.motion.exitBezier)}`,
          `enter_duration_ms = ${s.motion.enterMs}`,
          `exit_duration_ms = ${s.motion.exitMs}`,
          `axial_shift_px = ${s.motion.shiftPx}`,
          `stagger_step_ms = ${s.motion.staggerMs}`,
          'stagger_cap_ms = 60',
          `blade_glide_ms = ${s.motion.bladeMs}`,
          `slow_inspect_scale = ${s.motion.slowScale}`,
          '',
          '[osd]',
          `enter_ms = ${s.motion.osdInMs}`,
          `exit_ms = ${s.motion.osdOutMs}`,
          `value_track_ms = ${s.motion.osdTrackMs}`,
        ].join('\n');

      case 'system':
      default:
        return [
          '// ~/.config/niri/config.kdl (SIGV layer-rules)',
          '// Verified against Niri 26.04 ext-background-effect-v1',
          '',
          'layer-rule {',
          '    match namespace="^sigv-(bar|control|inbox|media|tray|launcher|osd|notify)$"',
          `    background-effect {`,
          `        blur ${s.system.niriBlurMatch && s.appearance.mat === 'blur' ? 'true' : 'false'}`,
          `        blur-radius ${s.appearance.mat === 'blur' ? s.appearance.blurRadius : 0}`,
          '    }',
          '    geometry-corner-radius 0',
          '}',
          '',
          '// ~/.config/sigv/daemon.toml',
          `hot_reload = ${s.system.hotReload}`,
          `auto_backup_on_write = ${s.system.autoBackup}`,
          'ipc_transport = "unix-socket"',
          'zero_idle_gpu_target = 0.0',
        ].join('\n');
    }
  }

  function computeConfigDiff(pageId) {
    const meta = PAGE_META[pageId] || PAGE_META.appearance;
    const defLines = generateConfigText(pageId, DEFAULTS).split('\n');
    const curLines = generateConfigText(pageId, state).split('\n');
    let diffCount = 0;
    const lines = curLines.map((text, idx) => {
      const changed = defLines[idx] !== text;
      if (changed) diffCount += 1;
      return { num: idx + 1, text, changed };
    });
    return {
      path: meta.file,
      lang: meta.lang,
      raw: curLines.join('\n'),
      lines,
      diffCount,
    };
  }

  /* Clean display names for W07-W29 (overrides raw filenames without modifying static/chroma-data.js) */
  const WALL_DISPLAY_NAMES = {
    W07: 'NEON DRIFT',
    W08: 'DUSK ARCH',
    W09: 'AZURE WAVE',
    W10: 'IVORY HALO',
    W11: 'CHROME RIBBON',
    W12: 'RAIN ALLEY',
    W13: 'FROST FERNS',
    W14: 'ALPINE MIST',
    W15: 'URBAN GLASS',
    W16: 'NIGHT RIDGE',
    W17: 'SOLAR RIDGE',
    W18: 'COASTAL HAZE',
    W19: 'VOID HORIZON',
    W20: 'MIDNIGHT PEAK',
    W21: 'SAND DUNES',
    W22: 'HIGHLAND FOG',
    W23: 'DEEP FOREST',
    W24: 'SILVER CLOUD',
    W25: 'STEEL CIRCUIT',
    W26: 'OBSIDIAN EDGE',
    W27: 'COBALT STORM',
    W28: 'AMBER DUSK',
    W29: 'SHADOW GRID',
  };

  function wallLabel(w) {
    if (!w) return '';
    return WALL_DISPLAY_NAMES[w.id] || w.label || w.id;
  }

  function escapeHtml(str) {
    return String(str == null ? '' : str)
      .replace(/&/g, '&amp;')
      .replace(/</g, '&lt;')
      .replace(/>/g, '&gt;')
      .replace(/"/g, '&quot;');
  }

  window.SIGV_STATE = {
    icon,
    DISTROS,
    distroMark,
    NAV_GROUPS,
    PAGE_META,
    DEFAULTS,
    state,
    ui,
    getByPath,
    setByPath,
    isKeyMod,
    resetKey,
    getPageModCount,
    getTotalModCount,
    resetPage,
    resetAll,
    getKeybindConflicts,
    getRailTelemetry,
    SEARCH_INDEX,
    generateConfigText,
    computeConfigDiff,
    wallLabel,
    escapeHtml,
    deepClone,
  };
})();
