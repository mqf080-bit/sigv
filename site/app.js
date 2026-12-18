(() => {
  const root = document.documentElement;

  // Polarity toggle (Dark <-> Light)
  const polarityBtn = document.getElementById("polarity-toggle");
  polarityBtn.addEventListener("click", () => {
    const next = root.dataset.polarity === "dark" ? "light" : "dark";
    root.dataset.polarity = next;
    polarityBtn.textContent = next.toUpperCase();
    polarityBtn.setAttribute("aria-pressed", String(next === "light"));
  });

  // Live OKLCH scheme preview
  document.querySelectorAll(".swatch").forEach((btn) => {
    btn.addEventListener("click", () => {
      root.dataset.scheme = btn.dataset.scheme;
      document.querySelectorAll(".swatch").forEach((b) => b.classList.remove("is-active"));
      btn.classList.add("is-active");
    });
  });

  // Hero screenshot gallery
  const SHOTS = [
    {
      src: "images/sigv-dashboard.jpg",
      alt: "SIGV Spatial Dashboard running on Niri 26.04 with 12-column telemetry, per-track album-art OKLCH spectrum, weather rail, and workspace switcher",
      fig: "FIG 01 · SPATIAL DASHBOARD (MOD+A)",
      meta: "12-COL TELEMETRY · PER-TRACK OKLCH SPECTRUM · SOLAR RAIL · NIRI WORKSPACES",
    },
    {
      src: "images/sigv-launcher.jpg",
      alt: "SIGV Command Deck Launcher over Niri 26.04 desktop with pinned apps, running workspace badges, and corner widgets",
      fig: "FIG 02 · COMMAND DECK LAUNCHER (MOD+SPACE)",
      meta: "APPS / COMMANDS / CALC / FILES · PINNED JUMP CARDS · CORNER WIDGETS",
    },
    {
      src: "images/sigv-control.jpg",
      alt: "SIGV Control Center showing Wi-Fi, Bluetooth, DND, Dark polarity, Frosted blur, Night Light, volume and display sliders, and live OKLCH scheme switcher",
      fig: "FIG 03 · CONTROL CENTER (MOD+C)",
      meta: "AUDIO · BRIGHTNESS · WI-FI & BLUEZ · POWER PROFILE · LIVE CHROMA SWITCHER",
    },
    {
      src: "images/sigv-inbox.jpg",
      alt: "SIGV Inbox showing weather forecast, daylight solar curve, week calendar, and stacked Freedesktop notifications",
      fig: "FIG 04 · INBOX & CALENDAR (MOD+N)",
      meta: "WEATHER & DAYLIGHT BAR · CALENDAR · STACKED FREEDESKTOP NOTIFICATIONS",
    },
    {
      src: "images/sigv-starship.jpg",
      alt: "Kitty terminal with frosted blur and live OKLCH SIGV Starship prompt beside occluded desktop widgets",
      fig: "FIG 05 · LIVE OKLCH STARSHIP & FROSTED TERMINAL",
      meta: "PALETTES.SIGV SYNC · EXT-BACKGROUND-EFFECT BLUR · OCCLUDED DESKTOP WIDGETS",
    },
  ];

  let activeShot = 0;
  const galleryImg = document.getElementById("gallery-main");
  const galleryFig = document.getElementById("gallery-fig");
  const galleryMeta = document.getElementById("gallery-meta");
  const galleryTabs = document.querySelectorAll(".gallery-tab");
  const galleryThumbs = document.querySelectorAll(".thumb");

  function setShot(index) {
    activeShot = (index + SHOTS.length) % SHOTS.length;
    const shot = SHOTS[activeShot];
    galleryImg.src = shot.src;
    galleryImg.alt = shot.alt;
    galleryFig.textContent = shot.fig;
    galleryMeta.textContent = shot.meta;
    galleryTabs.forEach((tab, idx) => {
      const on = idx === activeShot;
      tab.classList.toggle("is-active", on);
      tab.setAttribute("aria-selected", String(on));
    });
    galleryThumbs.forEach((thumb, idx) => {
      thumb.classList.toggle("is-active", idx === activeShot);
    });
  }

  galleryTabs.forEach((tab) => {
    tab.addEventListener("click", () => setShot(Number(tab.dataset.shot)));
  });
  galleryThumbs.forEach((thumb) => {
    thumb.addEventListener("click", () => setShot(Number(thumb.dataset.shot)));
  });
  document.getElementById("gallery-prev").addEventListener("click", () => setShot(activeShot - 1));
  document.getElementById("gallery-next").addEventListener("click", () => setShot(activeShot + 1));

  // Interactive Launcher mock modes
  const MODES = {
    apps: {
      prefix: "/",
      input: "zed",
      ghost: "",
      count: "2 MATCHES",
      sec: "RUNNING & APPLICATIONS",
      footer: "↑↓ SELECT · ↵ OPEN · CTRL+↵ JUMP · ALT+P PIN · TAB MODE · ESC",
      label: "APPS",
      items: [
        { title: "Zed", sub: "crates/sigv-daemon/src/launcher.rs", badge: "WS 01 · RUNNING" },
        { title: "Zen Browser", sub: "Fast privacy-focused browser", badge: "OPEN" },
      ],
    },
    commands: {
      prefix: ">",
      input: "updte",
      ghost: "",
      count: "2 MATCHES",
      sec: "COMMANDS",
      footer: "↑↓ SELECT · ↵ RUN · TAB MODE · ESC",
      label: "COMMANDS",
      items: [
        { title: "Update SIGV to Latest", sub: "download · verify sha256 · install · restart sigv-daemon", badge: "UPD" },
        { title: "Check for SIGV Updates", sub: "sigv update --check · compare installed vs GitHub Latest", badge: "CHK" },
      ],
    },
    calc: {
      prefix: "=",
      input: "1920 / 1.65",
      ghost: "",
      count: "PRECISION CALC",
      sec: "EVALUATOR",
      footer: "↵ COPY RESULT · TAB MODE · ESC",
      label: "CALC",
      items: [
        { title: "1163.636364", sub: "HEX 0x48B · BIN 0b10010001011 · press Enter to copy", badge: "↵ COPY" },
      ],
    },
    files: {
      prefix: "~",
      input: "/mnt/data/ba",
      ghost: "iduNetdiskDownload/",
      count: "2 MATCHES",
      sec: "DIR · /mnt/data",
      footer: "↑↓ SELECT · ↵ OPEN · → COMPLETE · CTRL+H HIDDEN · TAB · ESC",
      label: "FILES",
      items: [
        { title: "BaiduNetdiskDownload", sub: "/mnt/data/BaiduNetdiskDownload", badge: "DIR" },
        { title: "Blender_assets", sub: "/mnt/data/Blender_assets", badge: "DIR" },
      ],
    },
  };

  function renderDeck(modeKey) {
    const m = MODES[modeKey];
    document.getElementById("mock-prefix").textContent = m.prefix;
    const inputEl = document.getElementById("mock-input");
    inputEl.innerHTML = "";
    const typed = document.createElement("span");
    typed.textContent = m.input;
    const caret = document.createElement("span");
    caret.className = "caret";
    inputEl.append(typed, caret);
    if (m.ghost) {
      const ghost = document.createElement("span");
      ghost.className = "ghost";
      ghost.textContent = m.ghost;
      inputEl.append(ghost);
    }
    document.getElementById("mock-count").textContent = m.count;
    document.getElementById("mock-sec").textContent = m.sec;
    document.getElementById("mock-mode-lbl").textContent = m.label;
    const footerEl = document.getElementById("mock-footer").firstElementChild;
    footerEl.innerHTML = `<span class="reg-square sm"></span> ${m.footer}`;

    const listEl = document.getElementById("mock-list");
    listEl.innerHTML = "";
    m.items.forEach((item, idx) => {
      const row = document.createElement("div");
      row.className = `deck-item${idx === 0 ? " is-selected" : ""}`;
      row.innerHTML = `
        <div>
          <div class="deck-item-title"></div>
          <div class="deck-item-sub"></div>
        </div>
        <span class="keycap mono"></span>
      `;
      row.querySelector(".deck-item-title").textContent = item.title;
      row.querySelector(".deck-item-sub").textContent = item.sub;
      row.querySelector(".keycap").textContent = item.badge;
      listEl.append(row);
    });
  }

  document.querySelectorAll(".deck-tab").forEach((tab) => {
    tab.addEventListener("click", () => {
      document.querySelectorAll(".deck-tab").forEach((t) => t.classList.remove("is-active"));
      tab.classList.add("is-active");
      renderDeck(tab.dataset.mode);
    });
  });
  renderDeck("files");

  // Install snippets + copy button
  const SNIPPETS = {
    arch: `curl -fLO https://github.com/mqf080-bit/sigv/releases/latest/download/sigv-0.1.11-x86_64.tar.gz
curl -fLO https://github.com/mqf080-bit/sigv/releases/latest/download/sha256sums.txt
sha256sum -c sha256sums.txt

tar -xzf sigv-0.1.11-x86_64.tar.gz
cd sigv-0.1.11-x86_64

./install.sh --with-session --yes`,
    update: `# Compare installed vs. latest GitHub release (no sudo required)
sigv update --check

# Download, verify sha256sums.txt, install, and restart sigv-daemon
sigv update`,
    source: `git clone https://github.com/mqf080-bit/sigv.git
cd sigv

cargo build --release --locked -p sigv-daemon -p sigv-cli -p sigv-settings
cargo clippy --workspace --all-targets --locked -- -D warnings
dbus-run-session -- cargo test --workspace --locked

./dev/refresh-shell.sh --install`,
  };

  let currentCode = "arch";
  const codeBlock = document.getElementById("code-block");
  const copyBtn = document.getElementById("copy-code");
  codeBlock.textContent = SNIPPETS[currentCode];

  document.querySelectorAll(".code-tab").forEach((tab) => {
    tab.addEventListener("click", () => {
      currentCode = tab.dataset.code;
      document.querySelectorAll(".code-tab").forEach((t) => t.classList.remove("is-active"));
      tab.classList.add("is-active");
      codeBlock.textContent = SNIPPETS[currentCode];
      copyBtn.textContent = "COPY";
    });
  });

  copyBtn.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(SNIPPETS[currentCode]);
      copyBtn.textContent = "COPIED";
      setTimeout(() => {
        copyBtn.textContent = "COPY";
      }, 1600);
    } catch {
      copyBtn.textContent = "SELECT";
    }
  });
})();
