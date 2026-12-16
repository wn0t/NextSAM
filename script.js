const STORAGE = { theme: "nextsam-web-theme", lang: "nextsam-web-lang" };
const REPO = "wn0t/NextSAM";
const RELEASES_API = `https://api.github.com/repos/${REPO}/releases?per_page=5`;
const FALLBACK_URL = `https://github.com/${REPO}/releases/latest`;

const TRANSLATIONS = {
  pt: {
    pageTitle: "NextSAM — Rust Edition · Windows & Android",
    nav: {
      features: "Recursos",
      android: "Android",
      releases: "Releases",
      comparison: "Comparativo",
    },
    hero: {
      pill: "Reescrito em Rust · Windows & Android",
      title: 'Sua central Steam.<br /><span class="text-gradient">Em Rust. No PC e no Celular.</span>',
      copy: "Reescrito do zero em Rust puro. Farme cartas colecionáveis e até 32 jogos ao mesmo tempo — Online ou Invisível — com um binário ultraleve no Windows e um APK nativo no Android.",
      downloadWin: "Baixar para Windows",
      downloadApk: "Baixar APK Android",
      requirements: "Windows 10/11 (x64) · Android 8–16 (ARM64/ARMv7) · 100% Open Source (Zlib)",
    },
    preview: {
      tabBoth: "PC + Android",
      hint: "Prévia interativa · reage ao tema OLED / Light e idioma",
    },
    mock: {
      navCards: "Farm de Cartas",
      navHours: "Boost de Horas",
      navAch: "Conquistas",
      steamStatus: "Status Steam",
      invisibleActive: "Invisível no Farm",
      cardRunning: "FARM ATIVO · MODO SOLO",
      cardMeta: "4 cartas restantes · 12.4h jogadas · Status Invisível",
      farming: "Farmando",
      row1: "Solo · 12.4h jogadas",
      row2: "Na fila · 8.1h jogadas",
      row3: "Aquecimento <2h · 1.2h",
      log1: "Definindo status Steam para Invisível...",
      log2: "Farmando solo: Civilization VI (4 cartas restantes)",
      hoursRunning: "BOOST DE HORAS · SAFE MODE",
      hoursCount: "12 de 32 jogos simultâneos",
      hoursMeta: "Workers Rust nativos (~3 MB RAM cada) · Invisível",
      achMeta: "Desbloqueio individual ou em massa · Raridade global",
      ach1: "Desbloqueada · 4.2% global",
      ach2: "Bloqueada · 8.7% global",
      phoneBg: "Segundo Plano",
      stop: "Parar",
      phoneNotifTitle: "Farmando 3 jogos · Invisível",
      phoneNotifSub: "8 cartas restantes · WakeLock ativo",
      phoneCardTitle: "Farm de Cartas",
      phoneStat1: "Cartas",
      phoneStat2: "Jogos",
    },
    metrics: {
      m1: "Download Windows (.zip) · Zero .NET",
      m2: "Jogos simultâneos no PC e Android",
      m3Val: "Invisível",
      m3: "Farme sem notificar seus amigos",
      m4: "Core compartilhado entre PC e APK",
    },
    features: {
      eyebrow: "Projetado para velocidade",
      title: "Tudo o que você precisa para sua conta Steam.",
      subtitle: "Arquitetura unificada em Rust: mínimo consumo de memória, resposta instantânea e visual OLED impecável.",
      cards: {
        title: "Farm de Cartas inteligente com QR Code",
        copy: "Faça login escaneando o QR Code no app da Steam, via usuário + Steam Guard ou cookies. O NextSAM lê todas as páginas de insígnias automaticamente, aquece jogos com menos de 2h em paralelo e farma jogos acima de 2h em modo solo — exatamente como o ASF.",
        t1: "Login por QR Code",
        t2: "Drops reais das insígnias",
        t3: "Lógica <2h → Solo",
        vHead: "Insígnias detectadas",
        v1: "4 cartas · modo solo ativo",
        v2: "2 cartas · fila prioritária",
        v3: "2 cartas · aquecimento <2h",
        vFoot: "Pulso limpo de checagem a cada ciclo",
      },
      stealth: {
        title: "Online ou Invisível",
        copy: "Escolha se quer aparecer Online, Invisível ou manter seu status atual durante o farm de cartas e horas. Ao parar, o NextSAM restaura seu status para Online automaticamente.",
        inv: "Invisível",
        keep: "Manter",
      },
      hours: {
        title: "Boost de até 32 jogos + Safe Mode",
        copy: "Simule até 32 jogos simultaneamente sem baixar 1 MB. No Windows usa workers headless em Rust (~3 MB RAM); no Android usa WebSocket direto CM da Steam. Pausa sozinho se você abrir um jogo real.",
        t1: "32 jogos simultâneos",
        t2: "Safe Mode inteligente",
      },
      accounts: {
        title: "Multi-Contas instantâneo",
        copy: "No Windows, troque de conta Steam sem digitar senha e crie atalhos (.lnk) com o avatar de cada perfil. No Android, salve várias sessões protegidas por criptografia hardware Android Keystore (AES-256-GCM).",
        t2: "Atalhos .lnk no PC",
      },
      achievements: {
        title: "Gerenciador de Conquistas",
        copy: "No Windows, conecta direto na <code>steamclient64.dll</code> via FFI em Rust. Desbloqueie ou bloqueie conquistas individualmente ou em massa, com raridade global em tempo real.",
        t1: "Ações em massa",
        t2: "Raridade global",
      },
      cleaner: {
        title: "Limpar Atividade Recente em 1 clique",
        copy: "Deixe seu perfil da Steam sempre limpo após farmar cartas ou testar jogos. Funciona tanto no Windows quanto no Android, sem alterar suas horas totais nem suas conquistas.",
        t1: "1 clique",
        t2: "Windows & Android",
        t3: "Preserva horas e conquistas",
        v1: "Atividade recente limpa em 2.4s",
        v2: "Seguro · Nenhum arquivo de jogo alterado",
      },
    },
    android: {
      eyebrow: "Novo · Android Nativo",
      title: "Farme horas e cartas direto do bolso.",
      subtitle: "Sem servidores externos, sem depender do PC ligado. O APK compila o mesmo motor Rust (<code>libnextsam_android.so</code>) falando direto com a rede Steam3 CM via WebSocket com serviço persistente em segundo plano.",
      p1Title: "ForegroundService + WakeLock",
      p1Desc: "Notificação persistente com progresso ao vivo e controles rápidos em 1 toque.",
      p2Title: "Cofre Multi-Contas Keystore",
      p2Desc: "Tokens criptografados no hardware (AES-256-GCM) para alternar contas em segundos.",
      p3Title: "Android 8 ao 16 (16 KB Ready)",
      p3Desc: "Compatível com Samsung One UI, Pixel e Xiaomi, com proteção contra suspensão de bateria.",
      installBadge: "Instalação Rápida",
      s1Title: "Baixe o NextSAM.apk",
      s1Desc: "Faça o download direto do GitHub Releases pelo botão abaixo.",
      s2Title: "Permita instalar o APK",
      s2Desc: "Autorize a instalação pelo navegador e conceda permissão de notificação/bateria para rodar em segundo plano.",
      s3Title: "Entre com Steam Guard ou QR",
      s3Desc: "Escolha modo Online ou Invisível e inicie seu farm de cartas ou boost de 32 jogos.",
    },
    releases: {
      eyebrow: "Downloads Oficiais",
      title: "Última versão direto do GitHub.",
      subtitle: "Sincronizado em tempo real com os releases oficiais do repositório. Escolha sua plataforma e comece em segundos.",
      viewOnGithub: "Ver no GitHub",
      winDesc: "Windows 10/11 (x64) · Portátil · Rust + WebView2",
      apkDesc: "Android 8–16 (ARM64 + ARMv7) · Rust CM WebSocket",
      otherDesc: "Arquivo de release oficial",
      changelog: "Notas da versão",
      older: "Versões anteriores",
      downloadsLabel: "downloads",
    },
    comparison: {
      eyebrow: "Salto geracional",
      title: "Raízes clássicas. Motor moderno.",
      subtitle: "Compare o SAM clássico com o NextSAM Rust Edition no Windows e no Android.",
      capability: "Recurso",
      legacy: "Legado .NET",
      rCards: "Farm de Cartas (QR / Guard)",
      rStealth: "Modo Online ou Invisível",
      rBooster: "Boost de Horas (32 jogos)",
      rAccounts: "Troca de Multi-Contas",
      rCleaner: "Limpar Atividade Recente",
      rAch: "Gerenciador de Conquistas",
      rUi: "Interface & Idiomas",
      no: "Não",
      smart: "Auto + ASF",
      autoRestore: "Auto-restaurar",
      upTo32: "Até 32 jogos",
      upTo32Bg: "32 + 2º plano",
      shortcuts: "1 clique + .lnk",
      keystore: "Cofre Keystore",
      oneClick: "1 clique",
      basic: "Básico",
      advanced: "Em massa + Raridade",
      pcOnly: "Exclusivo PC",
      classicUi: "WinForms",
    },
    cta: {
      title: "Sua central Steam, reimaginada.",
      copy: "Gratuito, código aberto e rápido como Rust. Disponível para Windows e Android.",
      note: "Sem instalador no PC · APK universal no Android · Licença Zlib",
    },
    footer: {
      description: "Suíte moderna para Steam construída em Rust, com app nativo para Windows (WebView2) e Android (APK).",
      project: "Projeto",
      releases: "Releases",
      issues: "Issues",
      credits: "Créditos",
      based: "Inspirado no SteamAchievementManager original de gibbed.",
      disclaimer: "NextSAM não é afiliado à Valve Corporation ou à Steam.",
    },
  },
  en: {
    pageTitle: "NextSAM — Rust Edition · Windows & Android",
    nav: {
      features: "Features",
      android: "Android",
      releases: "Releases",
      comparison: "Compare",
    },
    hero: {
      pill: "Rewritten in Rust · Windows & Android",
      title: 'Your Steam toolkit.<br /><span class="text-gradient">In Rust. On PC & Mobile.</span>',
      copy: "Rebuilt from scratch in pure Rust. Farm trading cards and idle up to 32 games at once — Online or Invisible — with an ultra-light Windows binary and a native Android APK.",
      downloadWin: "Download for Windows",
      downloadApk: "Download Android APK",
      requirements: "Windows 10/11 (x64) · Android 8–16 (ARM64/ARMv7) · 100% Open Source (Zlib)",
    },
    preview: {
      tabBoth: "PC + Android",
      hint: "Interactive preview · adapts live to OLED / Light & language",
    },
    mock: {
      navCards: "Card Farmer",
      navHours: "Hour Booster",
      navAch: "Achievements",
      steamStatus: "Steam Status",
      invisibleActive: "Invisible while Farming",
      cardRunning: "ACTIVE FARM · SOLO MODE",
      cardMeta: "4 cards left · 12.4h played · Invisible Status",
      farming: "Farming",
      row1: "Solo · 12.4h played",
      row2: "Queued · 8.1h played",
      row3: "Warm-up <2h · 1.2h",
      log1: "Setting Steam status to Invisible...",
      log2: "Solo farming: Civilization VI (4 cards remaining)",
      hoursRunning: "HOUR BOOSTER · SAFE MODE",
      hoursCount: "12 of 32 simultaneous games",
      hoursMeta: "Native Rust workers (~3 MB RAM each) · Invisible",
      achMeta: "Single or bulk unlock · Global rarity stats",
      ach1: "Unlocked · 4.2% global",
      ach2: "Locked · 8.7% global",
      phoneBg: "Background",
      stop: "Stop",
      phoneNotifTitle: "Farming 3 games · Invisible",
      phoneNotifSub: "8 cards left · WakeLock active",
      phoneCardTitle: "Card Farmer",
      phoneStat1: "Cards",
      phoneStat2: "Games",
    },
    metrics: {
      m1: "Windows download (.zip) · Zero .NET",
      m2: "Simultaneous games on PC & Android",
      m3Val: "Invisible",
      m3: "Farm without notifying friends",
      m4: "Shared Rust core across PC & APK",
    },
    features: {
      eyebrow: "Engineered for speed",
      title: "Everything you need for your Steam account.",
      subtitle: "Unified Rust architecture: tiny memory footprint, instant response, and a crisp OLED/Light interface.",
      cards: {
        title: "Smart Card Farmer with QR Code login",
        copy: "Sign in by scanning a QR Code in the Steam mobile app, via credentials + Steam Guard, or session cookies. NextSAM scans all Steam badge pages automatically, warms up <2h games in parallel, and farms ≥2h titles solo — ASF-style.",
        t1: "QR Code Login",
        t2: "Real badge drops",
        t3: "<2h → Solo logic",
        vHead: "Detected badges",
        v1: "4 cards · solo mode active",
        v2: "2 cards · priority queue",
        v3: "2 cards · <2h warm-up",
        vFoot: "Clean drop-check pulse every cycle",
      },
      stealth: {
        title: "Online or Invisible",
        copy: "Choose whether to appear Online, Invisible, or keep your current Steam status while farming cards and hours. When stopped, NextSAM automatically restores Online status.",
        inv: "Invisible",
        keep: "Keep",
      },
      hours: {
        title: "32-Game Hour Booster + Safe Mode",
        copy: "Idle up to 32 games simultaneously without downloading 1 MB. Uses ~3 MB Rust headless workers on Windows and native Steam3 CM WebSockets on Android. Auto-pauses if you launch a real game.",
        t1: "32 simultaneous games",
        t2: "Smart Safe Mode",
      },
      accounts: {
        title: "Instant Multi-Account Switcher",
        copy: "Switch Steam profiles without passwords and generate avatar .lnk shortcuts on Windows. On Android, store multiple sessions encrypted with hardware Android Keystore (AES-256-GCM).",
        t2: "Desktop .lnk shortcuts",
      },
      achievements: {
        title: "Achievement Manager",
        copy: "Connects straight to <code>steamclient64.dll</code> via Rust FFI on Windows. Lock or unlock achievements individually or in bulk with live global rarity percentages.",
        t1: "Bulk actions",
        t2: "Global rarity",
      },
      cleaner: {
        title: "1-Click Recent Activity Cleaner",
        copy: "Keep your Steam profile's recently played list spotless after farming cards or testing titles. Works on both Windows and Android without touching total playtime or achievements.",
        t1: "One click",
        t2: "Windows & Android",
        t3: "Keeps hours & achievements",
        v1: "Recent activity cleaned in 2.4s",
        v2: "Safe · Zero game files modified",
      },
    },
    android: {
      eyebrow: "New · Native Android",
      title: "Farm hours and cards right from your pocket.",
      subtitle: "No cloud servers, no PC left running overnight. The APK bundles the exact same Rust core (<code>libnextsam_android.so</code>) talking directly to Steam3 CM WebSockets inside a persistent background service.",
      p1Title: "ForegroundService + WakeLock",
      p1Desc: "Persistent notification with live farm progress and 1-tap controls.",
      p2Title: "Hardware Keystore Vault",
      p2Desc: "AES-256-GCM encrypted tokens let you switch Steam accounts in seconds.",
      p3Title: "Android 8 to 16 (16 KB Ready)",
      p3Desc: "Built for Samsung One UI, Pixel, and Xiaomi with battery optimization guard.",
      installBadge: "Quick Install",
      s1Title: "Download NextSAM.apk",
      s1Desc: "Grab the latest universal build straight from GitHub Releases below.",
      s2Title: "Allow APK installation",
      s2Desc: "Allow installs from your browser and grant notification/battery permissions for background farming.",
      s3Title: "Sign in with Steam Guard or QR",
      s3Desc: "Pick Online or Invisible mode and launch card farming or 32-game hour boosting.",
    },
    releases: {
      eyebrow: "Official Downloads",
      title: "Latest release straight from GitHub.",
      subtitle: "Synced live with our GitHub Releases. Pick your platform and get started in seconds.",
      viewOnGithub: "View on GitHub",
      winDesc: "Windows 10/11 (x64) · Portable · Rust + WebView2",
      apkDesc: "Android 8–16 (ARM64 + ARMv7) · Rust CM WebSocket",
      otherDesc: "Official release artifact",
      changelog: "Release notes",
      older: "Previous releases",
      downloadsLabel: "downloads",
    },
    comparison: {
      eyebrow: "A generational leap",
      title: "Classic roots. Modern engine.",
      subtitle: "Compare Classic SAM against NextSAM Rust Edition on Windows and Android.",
      capability: "Capability",
      legacy: "Legacy .NET",
      rCards: "Trading Card Farmer (QR / Guard)",
      rStealth: "Online or Invisible Mode",
      rBooster: "Hour Booster (32 games)",
      rAccounts: "Multi-Account Switching",
      rCleaner: "Recent Activity Cleaner",
      rAch: "Achievement Manager",
      rUi: "Interface & Languages",
      no: "No",
      smart: "Auto + ASF",
      autoRestore: "Auto-restore",
      upTo32: "Up to 32 games",
      upTo32Bg: "32 + Background",
      shortcuts: "1-click + .lnk",
      keystore: "Keystore Vault",
      oneClick: "One click",
      basic: "Basic",
      advanced: "Bulk + Rarity",
      pcOnly: "PC only",
      classicUi: "WinForms",
    },
    cta: {
      title: "Your Steam toolkit, reimagined.",
      copy: "Free, open source, and Rust-fast. Available for Windows and Android.",
      note: "Portable on PC · Universal APK on Android · Zlib License",
    },
    footer: {
      description: "Modern Steam utility suite written in Rust, with native Windows (WebView2) and Android (APK) apps.",
      project: "Project",
      releases: "Releases",
      issues: "Issues",
      credits: "Credits",
      based: "Inspired by the original SteamAchievementManager by gibbed.",
      disclaimer: "NextSAM is not affiliated with Valve Corporation or Steam.",
    },
  },
};

const $ = (sel, root = document) => root.querySelector(sel);
const $$ = (sel, root = document) => [...root.querySelectorAll(sel)];
const readKey = (obj, path) => path.split(".").reduce((acc, k) => acc?.[k], obj);

const formatBytes = (bytes) => {
  if (!bytes || Number.isNaN(bytes)) return "";
  const units = ["B", "KB", "MB", "GB"];
  const idx = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
  return `${(bytes / 1024 ** idx).toFixed(idx > 1 ? 1 : 0)} ${units[idx]}`;
};

const formatDate = (iso, lang) => {
  if (!iso) return "";
  try {
    return new Intl.DateTimeFormat(lang === "pt" ? "pt-BR" : "en-US", {
      day: "2-digit",
      month: "short",
      year: "numeric",
    }).format(new Date(iso));
  } catch {
    return iso.slice(0, 10);
  }
};

let currentLang = "pt";
let cachedReleases = null;

function setTheme(theme) {
  const next = theme === "light" ? "light" : "dark";
  document.documentElement.dataset.theme = next;
  const meta = $('meta[name="theme-color"]');
  if (meta) meta.content = next === "light" ? "#f5f5f7" : "#000000";
  try {
    localStorage.setItem(STORAGE.theme, next);
  } catch {}
}

function setLanguage(lang) {
  currentLang = lang === "en" ? "en" : "pt";
  const dict = TRANSLATIONS[currentLang];
  document.documentElement.lang = currentLang === "pt" ? "pt-BR" : "en";
  document.title = dict.pageTitle;

  $$("[data-i18n]").forEach((el) => {
    const value = readKey(dict, el.dataset.i18n);
    if (typeof value !== "string") return;
    if (value.includes("<")) el.innerHTML = value;
    else el.textContent = value;
  });

  $$("[data-lang]").forEach((btn) => {
    btn.setAttribute("aria-pressed", String(btn.dataset.lang === currentLang));
  });

  try {
    localStorage.setItem(STORAGE.lang, currentLang);
  } catch {}

  if (cachedReleases) renderReleases(cachedReleases);
}

function bindPreviewControls() {
  const stage = $("#preview-stage");
  const modeBtns = $$("[data-preview]");

  modeBtns.forEach((btn) => {
    btn.addEventListener("click", () => {
      const mode = btn.dataset.preview;
      modeBtns.forEach((b) => {
        const active = b === btn;
        b.classList.toggle("active", active);
        b.setAttribute("aria-selected", String(active));
      });
      if (stage) {
        stage.classList.remove("mode-both", "mode-desktop", "mode-mobile");
        stage.classList.add(`mode-${mode}`);
      }
    });
  });

  // On small screens, default the interactive showcase to Android or keep stacked nicely
  const mockNavBtns = $$("[data-mock-tab]");
  const mockPanes = $$("[data-mock-pane]");
  mockNavBtns.forEach((btn) => {
    btn.addEventListener("click", () => {
      const tab = btn.dataset.mockTab;
      mockNavBtns.forEach((b) => b.classList.toggle("active", b === btn));
      mockPanes.forEach((p) => p.classList.toggle("active", p.dataset.mockPane === tab));
    });
  });
}

function bindNavigation() {
  const toggle = $("#menu-toggle");
  const nav = $("#nav-content");

  const closeMenu = () => {
    nav?.classList.remove("open");
    toggle?.setAttribute("aria-expanded", "false");
  };

  toggle?.addEventListener("click", () => {
    const open = nav?.classList.toggle("open");
    toggle.setAttribute("aria-expanded", String(Boolean(open)));
  });

  $$(".nav-links a").forEach((link) => link.addEventListener("click", closeMenu));
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape") closeMenu();
  });

  $("#theme-toggle")?.addEventListener("click", () => {
    const cur = document.documentElement.dataset.theme;
    setTheme(cur === "light" ? "dark" : "light");
  });

  $$("[data-lang]").forEach((btn) => {
    btn.addEventListener("click", () => setLanguage(btn.dataset.lang));
  });
}

function renderReleases(releases) {
  if (!Array.isArray(releases) || releases.length === 0) return;
  const dict = TRANSLATIONS[currentLang].releases;
  const latest = releases[0];
  const assets = Array.isArray(latest.assets) ? latest.assets : [];

  const winAsset =
    assets.find((a) => /\.zip$/i.test(a.name) && /win/i.test(a.name)) ||
    assets.find((a) => /\.zip$/i.test(a.name)) ||
    assets.find((a) => /\.exe$/i.test(a.name));
  const apkAsset = assets.find((a) => /\.apk$/i.test(a.name));

  const tag = latest.tag_name || "v2.0.0";
  const releaseUrl = latest.html_url || FALLBACK_URL;

  $$("[data-release-version]").forEach((el) => (el.textContent = tag));
  $$("[data-release-name]").forEach((el) => (el.textContent = latest.name || `NextSAM ${tag}`));
  $$("[data-release-url]").forEach((el) => (el.href = releaseUrl));

  const dateEl = $("[data-release-date]");
  if (dateEl && latest.published_at) {
    dateEl.textContent = formatDate(latest.published_at, currentLang);
  }

  const totalDownloads = assets.reduce((sum, a) => sum + (Number(a.download_count) || 0), 0);
  const dlEl = $("[data-release-downloads]");
  if (dlEl && totalDownloads > 0) {
    dlEl.style.display = "inline-flex";
    dlEl.textContent = `${totalDownloads.toLocaleString(currentLang === "pt" ? "pt-BR" : "en-US")} ${dict.downloadsLabel}`;
  }

  if (winAsset) {
    $$("[data-win-download]").forEach((el) => (el.href = winAsset.browser_download_url));
    const ext = winAsset.name.endsWith(".exe") ? ".exe" : ".zip";
    $$("[data-win-size]").forEach((el) => (el.textContent = `${formatBytes(winAsset.size)} · ${ext}`));
  }

  if (apkAsset) {
    $$("[data-apk-download]").forEach((el) => (el.href = apkAsset.browser_download_url));
    $$("[data-apk-size]").forEach((el) => (el.textContent = `${formatBytes(apkAsset.size)} · .apk`));
  }

  // Render dynamic asset cards in Releases Hub
  const assetsWrap = $("#release-assets");
  if (assetsWrap && assets.length > 0) {
    assetsWrap.innerHTML = "";
    const sorted = [...assets].sort((a, b) => {
      const rank = (name) => (/\.zip$|\.exe$/i.test(name) ? 0 : /\.apk$/i.test(name) ? 1 : 2);
      return rank(a.name) - rank(b.name);
    });

    sorted.forEach((asset) => {
      const isApk = /\.apk$/i.test(asset.name);
      const isWin = /\.zip$|\.exe$/i.test(asset.name);
      const a = document.createElement("a");
      a.className = "asset-card";
      a.href = asset.browser_download_url;
      a.target = "_blank";
      a.rel = "noreferrer";

      const iconWrap = document.createElement("span");
      iconWrap.className = `asset-icon ${isWin ? "win" : isApk ? "apk" : "other"}`;
      iconWrap.innerHTML = `<svg><use href="#${isWin ? "i-windows" : isApk ? "i-android" : "i-download"}"/></svg>`;

      const info = document.createElement("div");
      info.className = "asset-info";
      const strong = document.createElement("strong");
      strong.textContent = asset.name;
      const small = document.createElement("small");
      small.textContent = isWin ? dict.winDesc : isApk ? dict.apkDesc : dict.otherDesc;
      info.append(strong, small);

      const right = document.createElement("div");
      right.className = "asset-right";
      const size = document.createElement("span");
      size.className = "asset-size";
      size.textContent = formatBytes(asset.size);
      const dlIcon = document.createElement("span");
      dlIcon.className = "asset-dl-icon";
      dlIcon.innerHTML = '<svg><use href="#i-download"/></svg>';
      right.append(size, dlIcon);

      a.append(iconWrap, info, right);
      assetsWrap.appendChild(a);
    });
  }

  // Safely parse release notes lines (plain text, zero raw HTML injection)
  const notesWrap = $("#release-notes");
  const notesList = $("#release-notes-list");
  if (notesWrap && notesList && typeof latest.body === "string" && latest.body.trim()) {
    const lines = latest.body
      .split(/\r?\n/)
      .map((l) => l.trim())
      .filter((l) => l && !l.startsWith("#") && !l.startsWith("---"))
      .map((l) => l.replace(/^[-*•]\s+/, "").replace(/\*\*(.*?)\*\*/g, "$1").replace(/`(.*?)`/g, "$1"))
      .slice(0, 6);

    if (lines.length > 0) {
      notesList.innerHTML = "";
      lines.forEach((line) => {
        const li = document.createElement("li");
        li.textContent = line;
        notesList.appendChild(li);
      });
      notesWrap.hidden = false;
    }
  }

  // Render previous releases if more than 1 exist
  const histWrap = $("#release-history");
  const histList = $("#release-history-list");
  if (histWrap && histList && releases.length > 1) {
    histList.innerHTML = "";
    releases.slice(1, 5).forEach((rel) => {
      const a = document.createElement("a");
      a.className = "history-chip";
      a.href = rel.html_url || FALLBACK_URL;
      a.target = "_blank";
      a.rel = "noreferrer";
      const strong = document.createElement("strong");
      strong.textContent = rel.tag_name;
      const span = document.createElement("span");
      span.textContent = formatDate(rel.published_at, currentLang);
      a.append(strong, span);
      histList.appendChild(a);
    });
    histWrap.hidden = false;
  }
}

async function loadGitHubReleases() {
  try {
    const res = await fetch(RELEASES_API, {
      headers: { Accept: "application/vnd.github+json" },
    });
    if (!res.ok) return;
    const data = await res.json();
    if (!Array.isArray(data) || data.length === 0) return;
    cachedReleases = data;
    renderReleases(data);
  } catch {
    // Graceful static fallback already present in HTML
  }
}

function init() {
  const savedTheme = (() => {
    try {
      return localStorage.getItem(STORAGE.theme);
    } catch {
      return null;
    }
  })();
  setTheme(savedTheme || "dark");

  const savedLang = (() => {
    try {
      return localStorage.getItem(STORAGE.lang);
    } catch {
      return null;
    }
  })();
  const detectedLang = savedLang || (navigator.language?.toLowerCase().startsWith("pt") ? "pt" : "en");
  setLanguage(detectedLang);

  bindNavigation();
  bindPreviewControls();
  loadGitHubReleases();
}

init();
