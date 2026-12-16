// ============================================================================
// NextSAM 9.0 (Rust Edition) — Frontend Controller
// ============================================================================

(() => {
  "use strict";

  // -------------------- RPC Bridge (Desktop wry IPC OR Android JNI Bridge) --------------------
  const IS_ANDROID = typeof window.NextSAMAndroid !== "undefined";
  if (IS_ANDROID) {
    document.documentElement.setAttribute("data-platform", "android");
  }

  let reqSeq = 1;
  const pending = new Map();

  function postRaw(payload) {
    const str = JSON.stringify(payload);
    if (IS_ANDROID) {
      window.NextSAMAndroid.postMessage(str);
    } else if (window.ipc) {
      window.ipc.postMessage(str);
    }
  }

  function rpc(method, params = {}) {
    return new Promise((resolve, reject) => {
      const id = reqSeq++;
      pending.set(id, { resolve, reject });
      postRaw({ id, method, params });
    });
  }

  function sendWindowCmd(cmd) {
    if (!IS_ANDROID) postRaw({ method: cmd });
  }

  window.__nextsamResolve = (res) => {
    const entry = pending.get(res.id);
    if (!entry) return;
    pending.delete(res.id);
    if (res.ok) entry.resolve(res.data);
    else entry.reject(new Error(res.error || "Erro desconhecido"));
  };

  window.__nextsamEvent = (event, payload) => {
    if (event === "hoursFarmUpdate") {
      state.hoursFarm = payload;
      renderHoursFarmState();
    } else if (event === "cardFarmUpdate") {
      state.cardFarm = payload;
      renderCardFarmState();
    } else if (event === "badgeGamesUpdate") {
      state.badgeGames = payload || [];
      renderCardGamesList();
    } else if (event === "toast" && payload?.message) {
      showToast(payload.message);
    }
  };

  // -------------------- Application State --------------------
  const state = {
    page: "library",
    connected: false,
    connectionError: null,
    env: null,
    settings: {
      farmTargetHours: 2,
      farmDailyLimitHours: 8,
      safeMode: true,
      theme: "oled",
      language: "pt-BR",
      farmPersonaStatus: "invisible",
      restoreOnlineAfterFarm: true,
      cardFarmMode: "smart",
      cardThresholdHours: 2,
      cardCheckMinutes: 10,
      cardBlacklist: [],
    },
    games: [],
    accounts: [],
    sortMode: 0, // 0=recent, 1=playtime, 2=name
    selectedGame: null,
    promptGame: null,
    achievements: [],
    achRarity: {},
    achFilter: "all",
    farmSelectedIds: new Set(),
    hoursFarm: { active: false, elapsedSecs: 0, activeAppIds: [], activeCount: 0, selectedCount: 0 },
    webAuth: { authenticated: false },
    badgeGames: [],
    cardFarm: {
      active: false,
      phase: "idle",
      activeAppIds: [],
      activeGameNames: [],
      elapsedSecs: 0,
      nextCheckInSecs: 0,
      cardsDroppedSession: 0,
      totalCardsRemaining: 0,
      gamesRemaining: 0,
      logs: [],
    },
    qrTimer: null,
    qrSession: null,
    credsSession: null,
    credsTimer: null,
  };

  // -------------------- Helpers --------------------
  const $ = (id) => document.getElementById(id);

  function escapeHtml(s) {
    return String(s ?? "")
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;");
  }

  function formatDuration(totalSecs) {
    const s = Math.max(0, Math.floor(totalSecs || 0));
    const h = String(Math.floor(s / 3600)).padStart(2, "0");
    const m = String(Math.floor((s % 3600) / 60)).padStart(2, "0");
    const sec = String(s % 60).padStart(2, "0");
    return `${h}:${m}:${sec}`;
  }

  function formatPlaytime(mins) {
    if (!mins || mins <= 0) return "Nunca jogado";
    if (mins < 60) return `${mins} min`;
    return `${(mins / 60).toFixed(1)}h`;
  }

  function formatRelativeUnix(ts) {
    if (!ts || ts <= 0) return "Nunca acessada";
    const diffSec = Math.floor(Date.now() / 1000) - ts;
    if (diffSec < 60) return "Agora mesmo";
    if (diffSec < 3600) return `Há ${Math.max(1, Math.floor(diffSec / 60))} min`;
    if (diffSec < 86400) {
      const d = new Date(ts * 1000);
      return `Hoje, ${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
    }
    if (diffSec < 7 * 86400) return `Há ${Math.floor(diffSec / 86400)} dia(s)`;
    return new Date(ts * 1000).toLocaleDateString("pt-BR");
  }

  let toastTimer = null;
  function showToast(msg) {
    $("toastText").textContent = msg;
    $("toastBox").classList.remove("hidden");
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => $("toastBox").classList.add("hidden"), 4200);
  }

  function debounce(fn, ms) {
    let t = null;
    return (...args) => {
      clearTimeout(t);
      t = setTimeout(() => fn(...args), ms);
    };
  }

  // -------------------- Confirm Modal --------------------
  let confirmResolver = null;
  function showConfirm(title, body) {
    $("confirmTitle").textContent = title;
    $("confirmBody").textContent = body;
    $("confirmModal").classList.remove("hidden");
    return new Promise((resolve) => {
      confirmResolver = resolve;
    });
  }
  $("confirmOkBtn").onclick = () => {
    $("confirmModal").classList.add("hidden");
    if (confirmResolver) confirmResolver(true);
    confirmResolver = null;
  };
  $("confirmCancelBtn").onclick = () => {
    $("confirmModal").classList.add("hidden");
    if (confirmResolver) confirmResolver(false);
    confirmResolver = null;
  };

  // -------------------- Window Chrome & Drag --------------------
  document.querySelectorAll(".drag-region").forEach((el) => {
    el.addEventListener("mousedown", (e) => {
      if (e.button !== 0 || e.target.closest(".no-drag")) return;
      if (e.detail === 2) {
        sendWindowCmd("window:maximize");
      } else {
        sendWindowCmd("window:drag");
      }
    });
  });

  $("btnMin").onclick = () => sendWindowCmd("window:minimize");
  $("btnMax").onclick = () => sendWindowCmd("window:maximize");
  $("btnClose").onclick = () => sendWindowCmd("window:close");

  // -------------------- Navigation --------------------
  const pageTitles = {
    library: "Minha biblioteca",
    cards: "Farm de Cartas",
    farm: "Farm de Horas",
    achievements: "Conquistas",
    accounts: "Contas Steam",
    clear: "Limpar Atividade",
    preferences: "Preferências",
  };

  function navigate(page) {
    if (IS_ANDROID && (page === "library" || page === "achievements")) {
      page = "cards";
    }
    state.page = page;
    document.querySelectorAll(".nav-item, .mob-btn").forEach((b) => {
      b.classList.toggle("active", b.dataset.page === page);
    });

    // Achievements shares the library detail panel in full-width mode
    const isLibOrAch = page === "library" || page === "achievements";
    document.querySelectorAll(".page").forEach((s) => s.classList.remove("active"));
    if (isLibOrAch) {
      $("page-library").classList.add("active");
      $("librarySplit").classList.toggle("full-detail", page === "achievements");
    } else {
      const target = $(`page-${page}`);
      if (target) target.classList.add("active");
    }

    $("pageTitle").textContent = pageTitles[page] || "NextSAM";

    if (page === "accounts") refreshAccounts();
    if (page === "farm") renderFarmPicker();
    if (page === "cards") renderCardAuthView();
  }

  document.querySelectorAll(".nav-item[data-page], .mob-btn[data-page]").forEach((btn) => {
    btn.addEventListener("click", () => navigate(btn.dataset.page));
  });
  $("userCardBtn").onclick = () => navigate("accounts");

  // -------------------- Theme & Persona Controls --------------------
  function applyTheme(theme, persist = false) {
    const norm = theme === "light" ? "light" : "oled";
    document.documentElement.setAttribute("data-theme", norm);
    state.settings.theme = norm;
    document.querySelectorAll("#themeSeg .seg-btn").forEach((b) => {
      b.classList.toggle("active", b.dataset.themeVal === norm);
    });
    if (persist) {
      rpc("saveSettings", state.settings).catch(() => {});
    }
  }

  document.querySelectorAll("#themeSeg .seg-btn").forEach((b) => {
    b.onclick = () => applyTheme(b.dataset.themeVal, true);
  });

  // Quick Steam Status Switcher in Sidebar
  document.querySelectorAll("#quickStatusSeg .seg-btn").forEach((b) => {
    b.onclick = async () => {
      const st = b.dataset.status;
      try {
        await rpc("setPersonaStatus", { status: st });
        document.querySelectorAll("#quickStatusSeg .seg-btn").forEach((x) => {
          x.classList.toggle("active", x.dataset.status === st);
        });
        showToast(st === "invisible" ? "Steam definida como Invisível." : "Steam definida como Online.");
      } catch (e) {
        showToast(e.message);
      }
    };
  });

  function syncPersonaSelectors(status) {
    state.settings.farmPersonaStatus = status;
    ["#cardPersonaSeg", "#hoursPersonaSeg", "#prefPersonaSeg"].forEach((sel) => {
      document.querySelectorAll(`${sel} .seg-btn`).forEach((b) => {
        b.classList.toggle("active", b.dataset.persona === status);
      });
    });
  }

  ["#cardPersonaSeg", "#hoursPersonaSeg", "#prefPersonaSeg"].forEach((sel) => {
    document.querySelectorAll(`${sel} .seg-btn`).forEach((b) => {
      b.onclick = () => {
        syncPersonaSelectors(b.dataset.persona);
        rpc("saveSettings", state.settings).catch(() => {});
      };
    });
  });

  // -------------------- Initial Bootstrap & Sync --------------------
  function applySnapshot(data) {
    state.connected = !!data.connected;
    state.connectionError = data.connectionError || null;
    state.env = data.env || null;
    state.games = data.games || [];
    if (!IS_ANDROID && data.accounts) state.accounts = data.accounts;
    state.settings = { ...state.settings, ...(data.settings || {}) };
    state.webAuth = data.webAuth || { authenticated: false };
    state.badgeGames = data.badgeGames || [];
    if (data.hoursFarm) state.hoursFarm = data.hoursFarm;
    if (data.cardFarm) state.cardFarm = data.cardFarm;

    applyTheme(state.settings.theme, false);
    syncPersonaSelectors(state.settings.farmPersonaStatus || "invisible");
    applySettingsToUI();
    renderSteamStatus();
    renderLibrary();
    renderFarmPicker();
    renderAccounts();
    renderHoursFarmState();
    renderCardAuthView();
    renderCardFarmState();
  }

  async function bootstrap(isSync = false) {
    $("syncBtn").disabled = true;
    try {
      const data = await rpc(isSync ? "sync" : "init");
      applySnapshot(data);

      if (IS_ANDROID) {
        $("androidBatteryCard").classList.remove("hidden");
        refreshBatteryStatus();
        await refreshAccounts();
        if (!isSync && !state.connected) {
          // Auto-restore last active Keystore account on Android launch
          try {
            const auto = await rpc("autoConnectVault");
            if (auto && auto.connected) {
              applySnapshot(auto);
              await refreshAccounts();
              scanCardDrops(true);
            }
          } catch (_) {}
        }
        if (!isSync) navigate("cards");
      }

      if (isSync) showToast("Biblioteca sincronizada com a Steam.");

      if (!isSync && state.webAuth.authenticated && state.badgeGames.length === 0) {
        scanCardDrops(true);
      }
    } catch (e) {
      showToast(e.message);
    } finally {
      $("syncBtn").disabled = false;
    }
  }

  async function refreshBatteryStatus() {
    if (!IS_ANDROID) return;
    try {
      const res = await rpc("getBatteryStatus");
      if (res.exempt) {
        $("batteryStatusDesc").textContent = "Otimização de bateria já desativada! O farm pode rodar livremente em segundo plano.";
        $("requestBatteryBtn").textContent = "Ativado";
        $("requestBatteryBtn").disabled = true;
      } else {
        $("batteryStatusDesc").textContent = "Desative a otimização de bateria para o Android não encerrar o farm com a tela desligada.";
        $("requestBatteryBtn").textContent = "Permitir";
        $("requestBatteryBtn").disabled = false;
      }
    } catch (_) {}
  }

  if ($("requestBatteryBtn")) {
    $("requestBatteryBtn").onclick = async () => {
      await rpc("requestBatteryExemption");
      setTimeout(refreshBatteryStatus, 1800);
    };
  }

  $("syncBtn").onclick = () => bootstrap(true);

  function renderSteamStatus() {
    const ok = state.connected;
    $("steamDot").className = `dot ${ok ? "dot-green" : "dot-danger"}`;
    $("steamPillText").textContent = ok ? "Steam conectado" : "Steam desconectado";
    $("sidebarStatusDot").className = `dot ${ok ? "dot-green" : "dot-gray"}`;
    $("sidebarStatusText").textContent = ok ? "Online" : "Offline";

    if (state.env) {
      const name = state.env.personaName || "Jogador";
      $("sidebarUserName").textContent = name;
      const av = $("sidebarAvatar");
      if (state.env.avatarDataUrl) {
        av.innerHTML = `<img src="${state.env.avatarDataUrl}" alt="" />`;
      } else {
        av.innerHTML = `<span>${escapeHtml(name.slice(0, 1).toUpperCase())}</span>`;
      }

      let diag = `Conta detectada: ${name}\n`;
      diag += state.env.installPath
        ? `Pasta da Steam: ${state.env.installPath}`
        : "Pasta da Steam: não localizada";
      if (!ok && state.connectionError) {
        diag += `\nConexão: ${state.connectionError}`;
      }
      $("prefDiagText").textContent = diag;
    }
  }

  // -------------------- Library Rendering (Ultra-fast & Debounced) --------------------
  const sortLabels = ["Ordenar: recentes ▾", "Ordenar: mais jogados ▾", "Ordenar: nome ▾"];

  function getFilteredGames(searchVal, sortMode) {
    const q = (searchVal || "").trim().toLowerCase();
    let list = q ? state.games.filter((g) => g.name.toLowerCase().includes(q) || String(g.appId).includes(q)) : [...state.games];

    if (sortMode === 1) {
      list.sort((a, b) => b.playtimeMinutes - a.playtimeMinutes || a.name.localeCompare(b.name));
    } else if (sortMode === 2) {
      list.sort((a, b) => a.name.localeCompare(b.name));
    } else {
      list.sort((a, b) => b.lastPlayed - a.lastPlayed || a.name.localeCompare(b.name));
    }
    return list;
  }

  function renderLibrary() {
    const list = getFilteredGames($("libSearch").value, state.sortMode);
    $("libCountLabel").textContent = list.length === 1 ? "1 jogo" : `${list.length} jogos`;
    $("libSortBtn").textContent = sortLabels[state.sortMode];

    const container = $("libList");
    if (list.length === 0) {
      container.innerHTML = `<div class="empty-state">${state.connected ? "Nenhum jogo encontrado." : "Abra a Steam e clique em Sincronizar."}</div>`;
      return;
    }

    // Fast document fragment rendering (capped smoothly at 400 visible rows for instant 60fps; search narrows any library)
    const slice = list.slice(0, 400);
    const selId = state.selectedGame?.appId;
    const html = slice
      .map(
        (g) => `
      <button class="game-row ${g.appId === selId ? "selected" : ""}" data-appid="${g.appId}">
        <div class="game-indicator"></div>
        <div class="game-cover"><img src="${escapeHtml(g.coverUrl)}" loading="lazy" onerror="this.style.display='none'" alt="" /></div>
        <div class="game-meta">
          <div class="game-name">${escapeHtml(g.name)}</div>
          <div class="game-sub">
            <span>${formatPlaytime(g.playtimeMinutes)}</span>
            ${g.installed ? `<span class="accent-text">Instalado</span>` : ""}
          </div>
        </div>
      </button>`
      )
      .join("");
    container.innerHTML = html;
  }

  $("libList").addEventListener("click", (e) => {
    const row = e.target.closest(".game-row");
    if (!row) return;
    const appId = Number(row.dataset.appid);
    const game = state.games.find((g) => g.appId === appId);
    if (!game) return;
    openGamePrompt(game);
  });

  $("libSearch").addEventListener("input", debounce(renderLibrary, 80));
  $("libSortBtn").onclick = () => {
    state.sortMode = (state.sortMode + 1) % 3;
    renderLibrary();
  };

  // -------------------- Game Prompt & Achievements --------------------
  function updateHero(game) {
    $("heroAppId").textContent = `APP ID ${game.appId}`;
    $("heroTitle").textContent = game.name;
    $("heroPlaytime").textContent = `${(game.playtimeMinutes / 60).toFixed(1)}h`;
    $("heroBg").style.backgroundImage = `url("${game.heroUrl}")`;
  }

  function openGamePrompt(game) {
    state.promptGame = game;
    updateHero(game);
    $("promptGameTitle").textContent = `Abrir ${game.name}?`;
    $("gamePromptModal").classList.remove("hidden");
  }

  $("promptCancelBtn").onclick = () => $("gamePromptModal").classList.add("hidden");

  $("promptFarmBtn").onclick = () => {
    $("gamePromptModal").classList.add("hidden");
    const g = state.promptGame;
    if (!g) return;
    if (state.farmSelectedIds.size < 32) {
      state.farmSelectedIds.add(g.appId);
    }
    navigate("farm");
    renderFarmPicker();
    showToast(`${g.name} adicionado à fila do farm de horas.`);
  };

  $("promptAchBtn").onclick = async () => {
    $("gamePromptModal").classList.add("hidden");
    const g = state.promptGame;
    if (!g) return;
    state.selectedGame = g;
    renderLibrary();
    updateHero(g);
    await loadAchievements(g);
  };

  async function loadAchievements(game) {
    $("achList").innerHTML = `<div class="empty-state">Carregando conquistas de ${escapeHtml(game.name)}...</div>`;
    $("unlockAllBtn").disabled = true;
    $("lockAllBtn").disabled = true;
    $("applyAchBtn").disabled = true;
    $("heroAchCount").textContent = "—";
    $("heroProgress").textContent = "—";

    try {
      const res = await rpc("getAchievements", { appId: game.appId });
      if (!res.ok) {
        $("achList").innerHTML = `<div class="empty-state">${escapeHtml(res.error || "Não foi possível carregar conquistas.")}</div>`;
        return;
      }

      state.achRarity = res.rarity || {};
      state.achievements = (res.achievements || []).map((a) => ({
        ...a,
        originalAchieved: a.achieved,
      }));

      updateAchHeroStats();
      renderAchievements();
    } catch (e) {
      $("achList").innerHTML = `<div class="empty-state">${escapeHtml(e.message)}</div>`;
    }
  }

  function updateAchHeroStats() {
    const total = state.achievements.length;
    const unlocked = state.achievements.filter((a) => a.achieved).length;
    $("heroAchCount").textContent = total > 0 ? `${unlocked}/${total}` : "0";
    $("heroProgress").textContent = total > 0 ? `${Math.round((100 * unlocked) / total)}%` : "—";
    const modified = state.achievements.filter((a) => a.achieved !== a.originalAchieved).length;
    $("achSummaryText").textContent =
      modified > 0
        ? `${unlocked} de ${total} selecionadas (${modified} alteração(ões) pendente(s))`
        : `${unlocked} de ${total} selecionadas`;
    $("unlockAllBtn").disabled = total === 0;
    $("lockAllBtn").disabled = total === 0;
    $("applyAchBtn").disabled = modified === 0;
  }

  function renderAchievements() {
    const q = $("achSearch").value.trim().toLowerCase();
    const list = state.achievements.filter((a) => {
      if (state.achFilter === "locked" && a.achieved) return false;
      if (state.achFilter === "unlocked" && !a.achieved) return false;
      if (q && !a.name.toLowerCase().includes(q) && !a.description.toLowerCase().includes(q)) return false;
      return true;
    });

    const container = $("achList");
    if (list.length === 0) {
      container.innerHTML = `<div class="empty-state">${
        state.achievements.length === 0
          ? "Este jogo não possui conquistas."
          : "Nenhuma conquista corresponde ao filtro."
      }</div>`;
      return;
    }

    const appId = state.selectedGame?.appId || 0;
    container.innerHTML = list
      .map((a) => {
        const mod = a.achieved !== a.originalAchieved;
        const rarity = state.achRarity[a.id.toLowerCase()];
        const rarityLabel = typeof rarity === "number" ? `${rarity.toFixed(1)}%` : "—";
        const iconUrl = a.icon
          ? `https://cdn.steamstatic.com/steamcommunity/public/images/apps/${appId}/${a.icon.endsWith(".jpg") ? a.icon : a.icon + ".jpg"}`
          : "";
        return `
        <div class="ach-card ${mod ? "modified" : ""}" data-ach-id="${escapeHtml(a.id)}">
          <div class="ach-icon ${a.achieved ? "unlocked" : "locked"}">
            ${iconUrl ? `<img src="${escapeHtml(iconUrl)}" loading="lazy" alt="" />` : "🏆"}
          </div>
          <div class="ach-info">
            <div class="ach-name">${escapeHtml(a.name)}</div>
            <div class="ach-desc">${escapeHtml(a.description || (a.hidden ? "Conquista oculta" : ""))}</div>
          </div>
          <div class="ach-rarity">
            <div class="caps-label">RARIDADE</div>
            <div class="ach-rarity-val">${rarityLabel}</div>
          </div>
          <label class="switch">
            <input type="checkbox" class="ach-toggle" data-ach-id="${escapeHtml(a.id)}" ${a.achieved ? "checked" : ""} />
            <span class="slider"></span>
          </label>
        </div>`;
      })
      .join("");
  }

  $("achList").addEventListener("change", (e) => {
    const inp = e.target.closest(".ach-toggle");
    if (!inp) return;
    const id = inp.dataset.achId;
    const item = state.achievements.find((a) => a.id === id);
    if (!item) return;
    item.achieved = inp.checked;
    const card = inp.closest(".ach-card");
    if (card) {
      card.classList.toggle("modified", item.achieved !== item.originalAchieved);
      const ico = card.querySelector(".ach-icon");
      if (ico) {
        ico.classList.toggle("unlocked", item.achieved);
        ico.classList.toggle("locked", !item.achieved);
      }
    }
    updateAchHeroStats();
  });

  $("achSearch").addEventListener("input", debounce(renderAchievements, 80));
  document.querySelectorAll("#achFilterSeg .seg-btn").forEach((b) => {
    b.onclick = () => {
      state.achFilter = b.dataset.filter;
      document.querySelectorAll("#achFilterSeg .seg-btn").forEach((x) => x.classList.toggle("active", x === b));
      renderAchievements();
    };
  });

  $("unlockAllBtn").onclick = () => {
    state.achievements.forEach((a) => (a.achieved = true));
    renderAchievements();
    updateAchHeroStats();
    showToast("Todas as conquistas marcadas para desbloquear.");
  };

  $("lockAllBtn").onclick = () => {
    state.achievements.forEach((a) => (a.achieved = false));
    renderAchievements();
    updateAchHeroStats();
    showToast("Todas as conquistas marcadas para bloquear.");
  };

  $("applyAchBtn").onclick = async () => {
    if (!state.selectedGame) return;
    const modified = state.achievements.filter((a) => a.achieved !== a.originalAchieved);
    if (modified.length === 0) return;

    $("applyAchBtn").disabled = true;
    $("applyAchBtn").textContent = "Aplicando...";
    try {
      const res = await rpc("applyAchievements", {
        appId: state.selectedGame.appId,
        changes: modified.map((a) => ({ id: a.id, achieved: a.achieved })),
      });
      const failedSet = new Set(res.failed || []);
      modified.forEach((a) => {
        if (!failedSet.has(a.id)) a.originalAchieved = a.achieved;
      });
      renderAchievements();
      updateAchHeroStats();
      showToast(res.ok ? `${res.stored} conquista(s) atualizada(s) na Steam!` : res.error || "Falha ao aplicar.");
    } catch (e) {
      showToast(e.message);
    } finally {
      $("applyAchBtn").textContent = "Aplicar alterações";
      updateAchHeroStats();
    }
  };

  // ==================== CARD FARMING & STEAM QR AUTH ====================
  function renderCardAuthView() {
    const authed = !!state.webAuth?.authenticated;
    $("cardAuthGate").classList.toggle("hidden", authed);
    $("cardFarmDashboard").classList.toggle("hidden", !authed);
    if (authed) {
      renderCardGamesList();
      renderCardFarmState();
    }
  }

  document.querySelectorAll("#authMethodSeg .seg-btn").forEach((b) => {
    b.onclick = () => {
      const tab = b.dataset.authTab;
      document.querySelectorAll("#authMethodSeg .seg-btn").forEach((x) => x.classList.toggle("active", x === b));
      $("authTabQr").classList.toggle("hidden", tab !== "qr");
      $("authTabCreds").classList.toggle("hidden", tab !== "creds");
      $("authTabCookies").classList.toggle("hidden", tab !== "cookies");
    };
  });

  // Default to Login + Steam Guard on Android (single phone cannot scan its own screen!)
  if (IS_ANDROID) {
    const credsTabBtn = document.querySelector('#authMethodSeg .seg-btn[data-auth-tab="creds"]');
    if (credsTabBtn) credsTabBtn.click();
  }

  function stopCredsPolling() {
    if (state.credsTimer) {
      clearInterval(state.credsTimer);
      state.credsTimer = null;
    }
    state.credsSession = null;
  }

  $("loginCredsBtn").onclick = async () => {
    stopCredsPolling();
    const username = $("credUser").value.trim();
    const password = $("credPass").value;
    if (!username || !password) {
      showToast("Informe usuário e senha da Steam.");
      return;
    }
    $("loginCredsBtn").disabled = true;
    $("credsStatusText").textContent = "Autenticando com RSA da Steam...";
    $("guardCodeBox").classList.add("hidden");
    try {
      const res = await rpc("beginCredentialsAuth", { username, password });
      state.credsSession = {
        clientId: res.clientId,
        requestId: res.requestId,
        steamId64: res.steamId64,
        codeType: res.confirmations?.includes("email_code") && !res.confirmations?.includes("device_code")
          ? "email_code"
          : "device_code",
      };

      const confs = res.confirmations || [];
      if (confs.includes("device_confirmation")) {
        $("credsStatusText").textContent = "Aprove a notificação no app Steam Guard (ou digite o código 2FA abaixo).";
        $("guardCodeBox").classList.remove("hidden");
      } else if (confs.includes("device_code")) {
        $("credsStatusText").textContent = "Digite o código do Steam Guard Mobile.";
        $("guardCodeLabel").textContent = "Código Steam Guard (App Mobile)";
        $("guardCodeBox").classList.remove("hidden");
      } else if (confs.includes("email_code")) {
        $("credsStatusText").textContent = "Digite o código enviado para o seu e-mail.";
        $("guardCodeLabel").textContent = "Código Steam Guard (E-mail)";
        $("guardCodeBox").classList.remove("hidden");
      } else {
        $("credsStatusText").textContent = "Finalizando sessão...";
      }

      const pollOnce = async () => {
        if (!state.credsSession) return;
        try {
          const poll = await rpc("pollAuth", {
            clientId: state.credsSession.clientId,
            requestId: state.credsSession.requestId,
          });
          if (poll.status === "authenticated") {
            stopCredsPolling();
            $("credPass").value = "";
            $("credGuardCode").value = "";
            $("guardCodeBox").classList.add("hidden");
            if (poll.snapshot) {
              applySnapshot(poll.snapshot);
            } else {
              state.webAuth = { authenticated: true, steamId64: poll.steamId64, accountName: poll.accountName };
              renderCardAuthView();
            }
            if (IS_ANDROID) await refreshAccounts();
            showToast("Conectado à Steam com sucesso!");
            scanCardDrops(false);
          } else if (poll.status === "expired") {
            stopCredsPolling();
            $("credsStatusText").textContent = poll.error || "Sessão expirou. Tente novamente.";
          }
        } catch (err) {
          stopCredsPolling();
          $("credsStatusText").textContent = err.message;
        }
      };

      await pollOnce();
      if (state.credsSession) {
        state.credsTimer = setInterval(pollOnce, Math.max(3000, Math.round((res.intervalSecs || 4) * 1000)));
      }
    } catch (e) {
      $("credsStatusText").textContent = e.message;
      showToast(e.message);
    } finally {
      $("loginCredsBtn").disabled = false;
    }
  };

  $("submitGuardBtn").onclick = async () => {
    if (!state.credsSession) return;
    const code = $("credGuardCode").value.trim();
    if (!code) {
      showToast("Digite o código do Steam Guard.");
      return;
    }
    $("submitGuardBtn").disabled = true;
    try {
      await rpc("submitSteamGuard", {
        clientId: state.credsSession.clientId,
        steamId64: state.credsSession.steamId64,
        code,
        codeType: state.credsSession.codeType,
      });
      $("credsStatusText").textContent = "Código aceito! Concluindo login...";
    } catch (e) {
      showToast(e.message);
    } finally {
      $("submitGuardBtn").disabled = false;
    }
  };

  function stopQrPolling() {
    if (state.qrTimer) {
      clearInterval(state.qrTimer);
      state.qrTimer = null;
    }
    state.qrSession = null;
  }

  $("startQrBtn").onclick = async () => {
    stopQrPolling();
    $("startQrBtn").disabled = true;
    $("qrStatusText").textContent = "Solicitando QR Code à Steam...";
    try {
      const qr = await rpc("beginQrAuth");
      state.qrSession = { clientId: qr.clientId, requestId: qr.requestId };
      $("qrContainer").innerHTML = qr.qrSvg;
      $("qrStatusText").textContent = "Aguardando leitura no app Steam Mobile...";

      state.qrTimer = setInterval(async () => {
        if (!state.qrSession) return;
        try {
          const poll = await rpc("pollQrAuth", state.qrSession);
          if (poll.status === "authenticated") {
            stopQrPolling();
            if (poll.snapshot) {
              applySnapshot(poll.snapshot);
            } else {
              state.webAuth = {
                authenticated: true,
                steamId64: poll.steamId64,
                accountName: poll.accountName,
              };
              renderCardAuthView();
            }
            if (IS_ANDROID) await refreshAccounts();
            showToast("Conectado à Steam via QR Code!");
            scanCardDrops(false);
          } else if (poll.status === "updated" && poll.newQrSvg) {
            if (poll.newClientId) state.qrSession.clientId = poll.newClientId;
            $("qrContainer").innerHTML = poll.newQrSvg;
          } else if (poll.status === "expired") {
            stopQrPolling();
            $("qrStatusText").textContent = poll.error || "QR Code expirou. Clique para gerar outro.";
          }
        } catch (err) {
          stopQrPolling();
          $("qrStatusText").textContent = err.message;
        }
      }, Math.max(3000, Math.round((qr.intervalSecs || 4) * 1000)));
    } catch (e) {
      $("qrStatusText").textContent = e.message;
      showToast(e.message);
    } finally {
      $("startQrBtn").disabled = false;
    }
  };

  $("loginCookieBtn").onclick = async () => {
    const sls = $("cookieSls").value.trim();
    const sid = $("cookieSid").value.trim();
    if (!sls) {
      showToast("Cole o cookie steamLoginSecure primeiro.");
      return;
    }
    $("loginCookieBtn").disabled = true;
    $("loginCookieBtn").textContent = "Validando...";
    try {
      const res = await rpc("loginWithCookies", { steamLoginSecure: sls, sessionId: sid });
      state.webAuth = {
        authenticated: true,
        steamId64: res.steamId64,
        accountName: res.accountName,
      };
      $("cookieSls").value = "";
      showToast("Sessão Steam Web validada e criptografada com DPAPI!");
      renderCardAuthView();
      scanCardDrops(false);
    } catch (e) {
      showToast(e.message);
    } finally {
      $("loginCookieBtn").disabled = false;
      $("loginCookieBtn").textContent = "Validar e Conectar";
    }
  };

  $("logoutWebBtn").onclick = async () => {
    stopQrPolling();
    await rpc("logoutWebAuth");
    state.webAuth = { authenticated: false };
    state.badgeGames = [];
    renderCardAuthView();
    showToast("Sessão Web removida.");
  };

  async function scanCardDrops(silent = false) {
    $("rescanCardsBtn").disabled = true;
    $("cardQueueSub").textContent = "Escaneando todas as páginas de insígnias da Steam...";
    try {
      const scan = await rpc("scanCardDrops");
      state.badgeGames = scan.games || [];
      if (scan.profilePrivate) {
        showToast("Seu perfil/detalhes de jogos está privado na Steam.");
      } else if (!silent) {
        showToast(
          `${scan.totalCardsRemaining} carta(s) encontrada(s) em ${state.badgeGames.length} jogo(s) (${scan.pagesScanned} pág.).`
        );
      }
      renderCardGamesList();
      renderCardFarmState();
    } catch (e) {
      if (e.message.includes("SESSION_EXPIRED")) {
        state.webAuth = { authenticated: false };
        renderCardAuthView();
      }
      if (!silent) showToast(e.message);
    } finally {
      $("rescanCardsBtn").disabled = false;
    }
  }

  $("rescanCardsBtn").onclick = () => scanCardDrops(false);

  document.querySelectorAll("#cardModeSeg .seg-btn").forEach((b) => {
    b.onclick = () => {
      state.settings.cardFarmMode = b.dataset.mode;
      document.querySelectorAll("#cardModeSeg .seg-btn").forEach((x) => x.classList.toggle("active", x === b));
      rpc("saveSettings", state.settings).catch(() => {});
    };
  });

  function renderCardGamesList() {
    const games = state.badgeGames || [];
    const totalCards = games.reduce((sum, g) => sum + (g.dropsRemaining || 0), 0);
    const bl = new Set(state.settings.cardBlacklist || []);
    const activeIds = new Set(state.cardFarm?.activeAppIds || []);
    const threshold = state.settings.cardThresholdHours || 2.0;

    $("cardRemainingVal").textContent = totalCards;
    $("cardGamesCountPill").textContent = `${games.length} jogo(s)`;
    $("cardQueueSub").textContent =
      games.length > 0
        ? `${totalCards} cartas restantes no total.`
        : "Nenhuma carta restante encontrada nas suas insígnias.";

    const navBadge = $("navCardsBadge");
    if (totalCards > 0) {
      navBadge.textContent = totalCards;
      navBadge.classList.remove("hidden");
    } else {
      navBadge.classList.add("hidden");
    }

    const container = $("cardGamesList");
    if (games.length === 0) {
      container.innerHTML = `<div class="empty-state">Nenhum drop restante! Clique em "Escanear Insígnias" para reavaliar.</div>`;
      return;
    }

    container.innerHTML = games
      .map((g) => {
        const isBlack = bl.has(g.appId);
        const isActive = activeIds.has(g.appId);
        const ready = g.playtimeHours >= threshold;
        return `
        <div class="badge-game-row ${isActive ? "active-now" : ""} ${isBlack ? "blacklisted" : ""}">
          <img class="mini-cover" src="${escapeHtml(g.coverUrl)}" loading="lazy" onerror="this.style.visibility='hidden'" alt="" />
          <div class="game-meta">
            <div class="game-name">${escapeHtml(g.name)}</div>
            <div style="display:flex; gap:6px; margin-top:4px; flex-wrap:wrap;">
              <span class="pill accent">${g.dropsRemaining} carta(s)</span>
              <span class="pill ${ready ? "green" : "amber"}">${g.playtimeHours.toFixed(1)}h ${ready ? "• Pronto p/ Solo" : "• < " + threshold + "h"}</span>
              ${isActive ? `<span class="pill green">● Farmando</span>` : ""}
            </div>
          </div>
          <button class="btn btn-ghost btn-sm" data-farm-only="${g.appId}" ${state.cardFarm.active ? "disabled" : ""}>Farmar</button>
          <button class="btn-subtle" data-bl-toggle="${g.appId}" title="${isBlack ? "Restaurar" : "Ignorar"}">${isBlack ? "Restaurar" : "Ignorar"}</button>
        </div>`;
      })
      .join("");
  }

  $("cardGamesList").addEventListener("click", async (e) => {
    const farmOnly = e.target.closest("[data-farm-only]");
    if (farmOnly) {
      const appId = Number(farmOnly.dataset.farmOnly);
      startCardFarm(appId);
      return;
    }
    const blBtn = e.target.closest("[data-bl-toggle]");
    if (blBtn) {
      const appId = Number(blBtn.dataset.blToggle);
      try {
        const res = await rpc("toggleCardBlacklist", { appId });
        state.settings.cardBlacklist = res.blacklist || [];
        renderCardGamesList();
      } catch (err) {
        showToast(err.message);
      }
    }
  });

  async function startCardFarm(onlyAppId = null) {
    $("cardToggleBtn").disabled = true;
    try {
      await rpc("startCardFarm", {
        onlyAppId,
        personaStatus: state.settings.farmPersonaStatus,
      });
      showToast("Farm de cartas iniciado!");
    } catch (e) {
      showToast(e.message);
    } finally {
      $("cardToggleBtn").disabled = false;
    }
  }

  $("cardToggleBtn").onclick = async () => {
    if (state.cardFarm.active) {
      await rpc("stopCardFarm");
    } else {
      await startCardFarm(null);
    }
  };

  $("cardCheckNowBtn").onclick = async () => {
    await rpc("checkCardsNow");
    showToast("Executando pulso de verificação agora...");
  };

  function renderCardFarmState() {
    const cf = state.cardFarm;
    const active = !!cf.active;

    $("cardPlayBadge").classList.toggle("active", active);
    $("cardPlaySvg").innerHTML = active
      ? `<rect x="6" y="5" width="4" height="14" rx="1"/><rect x="14" y="5" width="4" height="14" rx="1"/>`
      : `<polygon points="6 4 20 12 6 20 6 4"/>`;

    $("cardToggleBtn").textContent = active ? "Parar Farm de Cartas" : "Iniciar Farm de Cartas";
    $("cardToggleBtn").className = active ? "btn btn-danger" : "btn btn-primary";
    $("cardCheckNowBtn").classList.toggle("hidden", !active);

    const phaseText = {
      idle: ["PRONTO PARA FARMAR CARTAS", "Motor Inteligente de Drops"],
      warming_batch: [
        `AQUECENDO ${cf.activeAppIds?.length || 0} JOGOS (< ${state.settings.cardThresholdHours}H)`,
        `Aquecendo em lote (${cf.personaStatus === "invisible" ? "Invisível" : cf.personaStatus === "online" ? "Online" : "Status atual"})`,
      ],
      solo_drop: [
        "MODO SOLO — MÁXIMA VELOCIDADE DE DROP",
        cf.activeGameNames?.[0] || "Farmando jogo...",
      ],
      checking: ["PULSO DE DROP ATIVO", "Verificando novas cartas na Steam..."],
    }[cf.phase || "idle"] || ["FARM DE CARTAS", "Ativo"];

    $("cardPhaseEyebrow").textContent = phaseText[0];
    $("cardHeroTitle").textContent = phaseText[1];
    $("cardTimerVal").textContent = formatDuration(cf.elapsedSecs);
    $("cardNextCheckVal").textContent = active && cf.nextCheckInSecs > 0 ? formatDuration(cf.nextCheckInSecs) : "—";
    $("cardDroppedVal").textContent = `+${cf.cardsDroppedSession || 0}`;

    if (cf.logs && cf.logs.length > 0) {
      const consoleEl = $("cardLogConsole");
      consoleEl.innerHTML = cf.logs
        .map(
          (l) =>
            `<div class="log-line ${escapeHtml(l.level)}"><span class="log-time">[${escapeHtml(l.time)}]</span>${escapeHtml(l.message)}</div>`
        )
        .join("");
      consoleEl.scrollTop = consoleEl.scrollHeight;
    }

    renderCardGamesList();
  }

  // ==================== HOURS FARM ====================
  function renderFarmPicker() {
    const q = $("farmSearch").value.trim().toLowerCase();
    const list = state.games
      .filter((g) => !q || g.name.toLowerCase().includes(q) || String(g.appId).includes(q))
      .slice(0, 350);

    const container = $("farmGamesList");
    if (list.length === 0) {
      container.innerHTML = `<div class="empty-state">Nenhum jogo encontrado.</div>`;
    } else {
      container.innerHTML = list
        .map(
          (g) => `
        <div class="farm-pick-row">
          <div class="game-meta">
            <div class="game-name">${escapeHtml(g.name)}</div>
            <div class="muted-sm">${formatPlaytime(g.playtimeMinutes)} • AppID ${g.appId}</div>
          </div>
          <label class="switch">
            <input type="checkbox" class="farm-pick-toggle" data-appid="${g.appId}" ${state.farmSelectedIds.has(g.appId) ? "checked" : ""} ${state.hoursFarm.active ? "disabled" : ""} />
            <span class="slider"></span>
          </label>
        </div>`
        )
        .join("");
    }
    updateHoursPickCount();
  }

  function updateHoursPickCount() {
    const n = state.farmSelectedIds.size;
    $("hoursPickPill").textContent = `${n} / 32`;
    $("hoursCountVal").textContent = state.hoursFarm.active
      ? `${state.hoursFarm.activeCount} / ${state.hoursFarm.selectedCount}`
      : `${n} / 32`;
  }

  $("farmGamesList").addEventListener("change", (e) => {
    const inp = e.target.closest(".farm-pick-toggle");
    if (!inp) return;
    const id = Number(inp.dataset.appid);
    if (inp.checked) {
      if (state.farmSelectedIds.size >= 32) {
        inp.checked = false;
        showToast("Limite de 32 jogos simultâneos na Steam atingido.");
        return;
      }
      state.farmSelectedIds.add(id);
    } else {
      state.farmSelectedIds.delete(id);
    }
    updateHoursPickCount();
  });

  $("farmSearch").addEventListener("input", debounce(renderFarmPicker, 80));

  $("pick32Btn").onclick = () => {
    if (state.hoursFarm.active) return;
    for (const g of state.games) {
      if (state.farmSelectedIds.size >= 32) break;
      state.farmSelectedIds.add(g.appId);
    }
    renderFarmPicker();
    showToast(`${state.farmSelectedIds.size} jogos selecionados para o farm.`);
  };

  $("clearPickBtn").onclick = () => {
    if (state.hoursFarm.active) return;
    state.farmSelectedIds.clear();
    renderFarmPicker();
  };

  $("hoursToggleBtn").onclick = async () => {
    if (state.hoursFarm.active) {
      await rpc("stopHoursFarm");
      return;
    }
    const ids = Array.from(state.farmSelectedIds);
    if (ids.length === 0) {
      showToast("Selecione pelo menos um jogo para iniciar o farm.");
      return;
    }
    $("hoursToggleBtn").disabled = true;
    $("hoursToggleBtn").textContent = `Iniciando ${ids.length}...`;
    try {
      const res = await rpc("startHoursFarm", {
        appIds: ids,
        personaStatus: state.settings.farmPersonaStatus,
      });
      showToast(`Farm iniciado para ${res.started} de ${res.requested} jogo(s)!`);
    } catch (e) {
      showToast(e.message);
    } finally {
      $("hoursToggleBtn").disabled = false;
      renderHoursFarmState();
    }
  };

  function renderHoursFarmState() {
    const hf = state.hoursFarm;
    const active = !!hf.active;

    $("navHoursDot").classList.toggle("hidden", !active);
    $("hoursPlayBadge").classList.toggle("active", active);
    $("hoursPlaySvg").innerHTML = active
      ? `<rect x="6" y="5" width="4" height="14" rx="1"/><rect x="14" y="5" width="4" height="14" rx="1"/>`
      : `<polygon points="6 4 20 12 6 20 6 4"/>`;

    $("hoursEyebrow").textContent = active ? "FARM EM ANDAMENTO" : "PRONTO PARA INICIAR";
    $("hoursTitle").textContent = active
      ? `Farmando ${hf.activeCount} jogo(s) (${hf.personaStatus === "invisible" ? "Invisível" : hf.personaStatus === "online" ? "Online" : "Status atual"})`
      : "Aumente seu tempo de jogo";
    $("hoursToggleBtn").textContent = active ? "Parar farm" : "Iniciar farm";
    $("hoursToggleBtn").className = active ? "btn btn-danger" : "btn btn-primary";
    $("hoursTimerVal").textContent = formatDuration(hf.elapsedSecs);
    $("hoursSelectionCard").style.opacity = active ? "0.6" : "1";
    updateHoursPickCount();
  }

  // ==================== ACCOUNTS ====================
  async function refreshAccounts() {
    try {
      state.accounts = await rpc("getAccounts");
      renderAccounts();
    } catch (e) {
      showToast(e.message);
    }
  }

  $("refreshAccountsBtn").onclick = async () => {
    await refreshAccounts();
    showToast("Lista de contas atualizada.");
  };

  function renderAccounts() {
    const list = state.accounts || [];
    $("accountsSubtitle").textContent =
      list.length === 0
        ? "Nenhuma conta encontrada no loginusers.vdf."
        : `${list.length} conta(s) encontrada(s) neste computador.`;

    const container = $("accountsList");
    if (list.length === 0) {
      container.innerHTML = `<div class="card empty-state">Nenhuma conta salva encontrada. Abra a Steam e entre em uma conta primeiro.</div>`;
      return;
    }

    container.innerHTML = list
      .map(
        (acc, i) => `
      <div class="account-card ${acc.isActive ? "active-acc" : ""}">
        <div class="avatar-ring account-avatar">
          ${acc.avatarDataUrl ? `<img src="${acc.avatarDataUrl}" alt="" />` : `<span>${escapeHtml(acc.initials)}</span>`}
        </div>
        <div class="game-meta">
          <div style="display:flex; align-items:center; gap:8px;">
            <span style="font-size:15px; font-weight:600;">${escapeHtml(acc.displayName)}</span>
            ${acc.isActive ? `<span class="pill accent">Ativa</span>` : ""}
          </div>
          <div class="muted-sm" style="margin-top:2px;">${escapeHtml(acc.accountName)}</div>
          <div class="muted-sm" style="color:var(--dim);">${formatRelativeUnix(acc.timestamp)}</div>
        </div>
        <div class="account-actions">
          ${IS_ANDROID
            ? `<button class="btn btn-ghost btn-sm danger-text" data-remove-idx="${i}">Remover</button>
               <button class="btn ${acc.isActive && state.connected ? "btn-ghost" : "btn-primary"} btn-sm" data-switch-idx="${i}">${acc.isActive && state.connected ? "Conectada" : "Usar conta"}</button>`
            : `<button class="btn btn-ghost btn-sm" data-shortcut-idx="${i}">Criar atalho</button>
               <button class="btn ${acc.isActive ? "btn-ghost" : "btn-primary"} btn-sm" data-switch-idx="${i}" ${acc.isActive ? "disabled" : ""}>Trocar conta</button>`
          }
        </div>
      </div>`
      )
      .join("");
  }

  $("accountsList").addEventListener("click", async (e) => {
    const scBtn = e.target.closest("[data-shortcut-idx]");
    if (scBtn) {
      const acc = state.accounts[Number(scBtn.dataset.shortcutIdx)];
      if (!acc) return;
      try {
        const res = await rpc("createShortcut", { account: acc });
        showToast(`Atalho criado na Área de Trabalho: ${res.fileName}`);
      } catch (err) {
        showToast(err.message);
      }
      return;
    }

    const rmBtn = e.target.closest("[data-remove-idx]");
    if (rmBtn && IS_ANDROID) {
      const acc = state.accounts[Number(rmBtn.dataset.removeIdx)];
      if (!acc) return;
      state.accounts = await rpc("removeVaultAccount", { steamId64: acc.steamId64 });
      renderAccounts();
      showToast(`Conta ${acc.displayName} removida do cofre.`);
      return;
    }

    const swBtn = e.target.closest("[data-switch-idx]");
    if (swBtn) {
      const acc = state.accounts[Number(swBtn.dataset.switchIdx)];
      if (!acc) return;
      if (IS_ANDROID) {
        showToast(`Conectando ${acc.displayName}...`);
        try {
          const snap = await rpc("switchAccount", { steamId64: acc.steamId64 });
          applySnapshot(snap);
          await refreshAccounts();
          showToast(`Conta ativa: ${acc.displayName}!`);
          scanCardDrops(true);
        } catch (err) {
          showToast(err.message);
        }
        return;
      }
      const ok = await showConfirm(
        "Trocar de conta",
        `Entrar na Steam como "${acc.displayName}"?\n\nA Steam será encerrada e iniciada novamente automaticamente.`
      );
      if (!ok) return;
      showToast(`Trocando para ${acc.displayName}...`);
      try {
        await rpc("switchAccount", { accountName: acc.accountName, silent: false });
        showToast(`Steam iniciada com a conta ${acc.displayName}!`);
        setTimeout(() => bootstrap(true), 2000);
      } catch (err) {
        showToast(err.message);
      }
    }
  });

  // ==================== CLEAR RECENT ACTIVITY ====================
  $("clearActivityBtn").onclick = async () => {
    $("clearActivityBtn").disabled = true;
    $("clearStatusText").textContent = "Iniciando 3 sessões ocultas na Steam...";
    try {
      const res = await rpc("clearActivity");
      if (res.successes === 3) {
        $("clearStatusText").textContent = "Atividade limpa! O perfil atualiza em alguns instantes.";
        $("clearStatusText").className = "muted-sm accent-text";
        showToast("Atividade recente removida do perfil!");
      } else {
        $("clearStatusText").textContent = `${res.successes} de 3 sessões concluídas. Verifique se a Steam está aberta.`;
        $("clearStatusText").className = "muted-sm danger-text";
        showToast("Não foi possível limpar toda a atividade recente.");
      }
    } catch (e) {
      $("clearStatusText").textContent = e.message;
      showToast(e.message);
    } finally {
      $("clearActivityBtn").disabled = false;
    }
  };

  // ==================== PREFERENCES ====================
  function applySettingsToUI() {
    const s = state.settings;
    $("prefTargetHours").value = s.farmTargetHours;
    $("prefDailyLimit").value = s.farmDailyLimitHours;
    $("prefSafeMode").checked = !!s.safeMode;
    $("prefRestoreOnline").checked = !!s.restoreOnlineAfterFarm;
    $("prefCardCheckMin").value = s.cardCheckMinutes || 10;
    $("prefCardThreshold").value = s.cardThresholdHours || 2;

    $("hoursGoalVal").textContent = `${s.farmTargetHours} ${s.farmTargetHours === 1 ? "hora" : "horas"}`;
    $("hoursLimitVal").textContent = `${s.farmDailyLimitHours} ${s.farmDailyLimitHours === 1 ? "hora" : "horas"}`;
    $("hoursSafeTitle").textContent = s.safeMode ? "Modo seguro ativado" : "Modo seguro desativado";
    $("hoursSafeDesc").textContent = s.safeMode
      ? "Pausa automaticamente se você abrir um dos jogos."
      : "O farm continuará ativo mesmo com jogos abertos.";

    document.querySelectorAll("#cardModeSeg .seg-btn").forEach((b) => {
      b.classList.toggle("active", b.dataset.mode === (s.cardFarmMode || "smart"));
    });
    document.querySelectorAll("#prefLangSeg .seg-btn").forEach((b) => {
      b.classList.toggle("active", b.dataset.lang === (s.language || "pt-BR"));
    });
  }

  document.querySelectorAll("#prefLangSeg .seg-btn").forEach((b) => {
    b.onclick = () => {
      state.settings.language = b.dataset.lang;
      document.querySelectorAll("#prefLangSeg .seg-btn").forEach((x) => x.classList.toggle("active", x === b));
      rpc("saveSettings", state.settings).catch(() => {});
      showToast("Preferência de idioma salva.");
    };
  });

  $("savePrefsBtn").onclick = async () => {
    const target = parseFloat($("prefTargetHours").value);
    const limit = parseFloat($("prefDailyLimit").value);
    const checkMin = parseInt($("prefCardCheckMin").value, 10);
    const threshold = parseFloat($("prefCardThreshold").value);

    if (isNaN(target) || target <= 0 || target > 24) {
      $("prefStatusText").textContent = "Informe uma meta entre 0.1 e 24 horas.";
      return;
    }
    if (isNaN(limit) || limit < 0.5 || limit > 24) {
      $("prefStatusText").textContent = "Informe um limite diário entre 0.5 e 24 horas.";
      return;
    }

    state.settings.farmTargetHours = target;
    state.settings.farmDailyLimitHours = limit;
    state.settings.safeMode = $("prefSafeMode").checked;
    state.settings.restoreOnlineAfterFarm = $("prefRestoreOnline").checked;
    state.settings.cardCheckMinutes = isNaN(checkMin) ? 10 : Math.min(30, Math.max(3, checkMin));
    state.settings.cardThresholdHours = isNaN(threshold) ? 2 : Math.min(5, Math.max(0.5, threshold));

    try {
      await rpc("saveSettings", state.settings);
      applySettingsToUI();
      $("prefStatusText").textContent = "Preferências salvas!";
      showToast("Preferências atualizadas.");
    } catch (e) {
      showToast(e.message);
    }
  };

  // Start!
  bootstrap(false);
})();
