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
      const wasActive = !!state.hoursFarm?.active;
      const prevElapsed = state.hoursFarm?.elapsedSecs || 0;
      const prevSelected = state.hoursFarm?.selectedCount || 0;
      state.hoursFarm = payload;
      if (typeof payload?.totalFarmedSecs === "number" && payload.totalFarmedSecs > (state.settings.totalFarmedSeconds || 0)) {
        state.settings.totalFarmedSeconds = payload.totalFarmedSecs;
      }
      if (typeof payload?.dailyUsedSecs === "number" && payload.dailyUsedSecs > (state.settings.farmUsageSeconds || 0)) {
        state.settings.farmUsageSeconds = payload.dailyUsedSecs;
      }
      if (wasActive && !payload?.active && prevElapsed > 0) {
        state.settings.lastSessionSeconds = prevElapsed;
        state.settings.lastSessionGamesCount = prevSelected;
      }
      renderHoursFarmState();
    } else if (event === "cardFarmUpdate") {
      state.cardFarm = payload;
      renderCardFarmState();
    } else if (event === "badgeGamesUpdate") {
      state.badgeGames = payload || [];
      renderCardGamesList();
    } else if (event === "authCompleted" && payload?.snapshot) {
      stopQrPolling();
      stopCredsPolling();
      state.showAddAccount = false;
      if ($("credPass")) $("credPass").value = "";
      if ($("credGuardCode")) $("credGuardCode").value = "";
      if ($("guardCodeBox")) $("guardCodeBox").classList.add("hidden");
      applySnapshot(payload.snapshot);
      if (IS_ANDROID) refreshAccounts();
      showToast("Conectado à Steam com sucesso!");
      scanCardDrops(false);
    } else if (event === "snapshotUpdated" && payload) {
      applySnapshot(payload);
      if (IS_ANDROID) refreshAccounts();
    } else if (event === "qrUpdated" && payload?.qrSvg) {
      if (state.qrSession && payload.clientId) state.qrSession.clientId = payload.clientId;
      if ($("qrContainer")) $("qrContainer").innerHTML = payload.qrSvg;
    } else if (event === "authExpired") {
      stopQrPolling();
      stopCredsPolling();
      const msg = payload?.error || "Sessão de login expirou. Tente novamente.";
      if ($("qrStatusText")) $("qrStatusText").textContent = msg;
      if ($("credsStatusText")) $("credsStatusText").textContent = msg;
    } else if (event === "profileUpdated" && payload) {
      if (!state.env) state.env = {};
      if (payload.personaName) state.env.personaName = payload.personaName;
      if (payload.avatarDataUrl) state.env.avatarDataUrl = payload.avatarDataUrl;
      renderSteamStatus();
      if (IS_ANDROID) refreshAccounts();
    } else if (event === "batteryStatusChanged" && payload) {
      applyBatteryUi(!!payload.exempt);
    } else if (event === "cmStateChanged" && payload) {
      state.connected = !!payload.connected;
      if (payload.networkType && state.hoursFarm) {
        state.hoursFarm.networkType = payload.networkType;
      }
      if (typeof payload.reconnectCount === "number" && state.hoursFarm) {
        state.hoursFarm.reconnectCount = payload.reconnectCount;
      }
      renderSteamStatus();
      renderHoursFarmState();
    } else if (event === "toast" && payload?.message) {
      showToast(payload.message);
    }
  };

  // -------------------- Application State --------------------
  const state = {
    page: "library",
    connected: false,
    connectionError: null,
    accountKey: "default",
    showAddAccount: false,
    env: null,
    settings: {
      farmTargetHours: 2,
      farmDailyLimitHours: 8,
      safeMode: true,
      autoPauseResume: true,
      theme: "oled",
      language: "pt-BR",
      farmPersonaStatus: "invisible",
      restoreOnlineAfterFarm: true,
      cardFarmMode: "smart",
      cardThresholdHours: 2,
      cardCheckMinutes: 10,
      cardBlacklist: [],
      savedHoursApps: {},
      customGameEnabled: false,
      customGameName: "",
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

  // -------------------- Full Live Localization (PT-BR & EN-US) --------------------
  const I18N = {
    "pt-BR": {
      "nav.library": "Biblioteca",
      "nav.cards": "Farm de Cartas",
      "nav.farm": "Farm de Horas",
      "nav.achievements": "Conquistas",
      "nav.accounts": "Contas",
      "nav.clear": "Limpar Atividade",
      "nav.appearance": "APARÊNCIA",
      "nav.preferences": "Preferências",
      "mob.achievements": "Conquistas",
      "mob.cards": "Cartas",
      "mob.farm": "Horas",
      "mob.accounts": "Contas",
      "mob.clear": "Limpar",
      "mob.prefs": "Ajustes",
      "battery.banner": "Permita rodar fora da otimização de energia para o farm não pausar em 2º plano.",
      "battery.allowBtn": "Permitir",
      "sidebar.steamStatus": "STATUS NA STEAM",
      "status.online": "Online",
      "status.invisible": "Invisível",
      "status.keep": "Manter",
      "status.keepCurrent": "Manter atual",
      "theme.light": "Claro",
      "header.eyebrow": "NEXTSAM SUITE",
      "header.library": "Minha biblioteca",
      "header.cards": "Farm de Cartas",
      "header.farm": "Farm de Horas",
      "header.achievements": "Conquistas",
      "header.accounts": "Contas Steam",
      "header.clear": "Limpar Atividade",
      "header.preferences": "Preferências",
      "steam.connecting": "Conectando à Steam...",
      "steam.connected": "Steam conectado",
      "steam.disconnected": "Steam desconectado",
      "common.sync": "Sincronizar",
      "common.refresh": "Atualizar",
      "common.cancel": "Cancelar",
      "common.confirm": "Confirmar",
      "lib.search": "Buscar na biblioteca...",
      "lib.sort0": "Ordenar: recentes ▾",
      "lib.sort1": "Ordenar: mais jogados ▾",
      "lib.sort2": "Ordenar: nome ▾",
      "lib.countOne": "1 jogo",
      "lib.countMany": "{0} jogos",
      "lib.installed": "Instalado",
      "lib.neverPlayed": "Nunca jogado",
      "lib.empty": "Nenhum jogo encontrado.",
      "lib.openSteam": "Abra a Steam e clique em Sincronizar.",
      "hero.selectGame": "Selecione um jogo",
      "hero.playtime": "TEMPO DE JOGO",
      "hero.achievements": "CONQUISTAS",
      "hero.progress": "PROGRESSO",
      "ach.search": "Filtrar conquistas...",
      "ach.filterAll": "Todas",
      "ach.filterLocked": "Bloqueadas",
      "ach.filterUnlocked": "Desbloqueadas",
      "ach.lockAll": "Bloquear todas",
      "ach.unlockAll": "✦ Desbloquear todas",
      "ach.emptyPrompt": "Clique em um jogo na biblioteca para gerenciar conquistas ou farmar horas.",
      "ach.apply": "Aplicar alterações",
      "ach.backToGames": "Voltar aos jogos",
      "ach.applying": "Aplicando...",
      "ach.rarity": "RARIDADE",
      "ach.none": "Este jogo não possui conquistas.",
      "ach.noMatch": "Nenhuma conquista corresponde ao filtro.",
      "ach.selected": "{0} de {1} selecionadas",
      "ach.selectedMod": "{0} de {1} selecionadas ({2} pendente(s))",
      "cards.authTitle": "Conectar Conta Steam",
      "cards.authDesc": "Entre na sua conta Steam para farmar horas, cartas e gerenciar conquistas. Suas credenciais ficam criptografadas localmente.",
      "cards.needLoginTitle": "Conecte sua conta Steam na aba Contas",
      "cards.needLoginDesc": "Faça login via QR Code, Login + Steam Guard ou Cookies na aba Contas para detectar seus drops e farmar cartas automaticamente.",
      "cards.goToAccounts": "Ir para Contas e Conectar",
      "acc.addAccount": "+ Adicionar conta",
      "acc.hideAddAccount": "Fechar login",
      "acc.vaultEmpty": "Nenhuma conta salva no cofre ainda. Faça login acima.",
      "acc.vaultCount": "{0} conta(s) salva(s) no cofre seguro.",
      "acc.localEmpty": "Nenhuma conta encontrada no loginusers.vdf.",
      "acc.localCount": "{0} conta(s) encontrada(s) neste computador.",
      "cards.tabQr": "QR Code Steam",
      "cards.tabCreds": "Login + Guard",
      "cards.tabCookies": "Cookies",
      "auth.userLabel": "Usuário Steam",
      "auth.userPlaceholder": "Nome de login da Steam",
      "auth.passLabel": "Senha",
      "auth.passPlaceholder": "Sua senha (criptografada com RSA da Steam)",
      "auth.guardLabel": "Código Steam Guard (2FA ou Email)",
      "auth.submitGuard": "Enviar Código",
      "auth.signIn": "Entrar na Steam",
      "cards.qrPlaceholder": "Clique em \"Gerar QR Code\"",
      "cards.qrStep1": "Clique em Gerar QR Code abaixo.",
      "cards.qrStep2": "Abra o app Steam Mobile no celular → aba Steam Guard.",
      "cards.qrStep3": "Escaneie o código e aprove o login. O NextSAM detecta automaticamente!",
      "cards.genQr": "Gerar QR Code",
      "cards.cookieOptional": "(opcional — gerado se vazio)",
      "cards.cookieHelp": "No navegador logado em steamcommunity.com, aperte F12 → Application → Cookies → copie o valor de steamLoginSecure.",
      "cards.validateCookies": "Validar e Conectar",
      "cards.ready": "PRONTO PARA FARMAR CARTAS",
      "cards.heroTitle": "Motor Inteligente de Drops",
      "cards.heroDesc": "Aquece jogos abaixo de 2h juntos e muda automaticamente para modo Solo (1 por vez) para drops rápidos com pulso limpo.",
      "cards.checkNow": "Verificar Drops Agora",
      "cards.start": "Iniciar Farm de Cartas",
      "cards.stop": "Parar Farm de Cartas",
      "cards.nextPulse": "Próximo Pulso de Drop",
      "cards.remaining": "Cartas Restantes",
      "cards.dropped": "Dropadas na Sessão",
      "cards.statusWhileFarming": "STATUS AO FARMAR",
      "cards.algorithm": "ALGORITMO DE DROP",
      "cards.modeSmart": "Auto Inteligente",
      "cards.modeSolo": "Solo Apenas",
      "cards.modeBatch": "Aquecer <2h",
      "cards.rescan": "Escanear Insígnias",
      "cards.logout": "Sair Web",
      "cards.queueTitle": "Jogos com Cartas Disponíveis",
      "cards.queueEmpty": "Escaneie suas insígnias para carregar a fila.",
      "cards.scanHint": "Clique em \"Escanear Insígnias\" para detectar seus drops.",
      "cards.liveTitle": "Atividade em Tempo Real",
      "cards.liveSub": "Acompanhe pulsos, status e cartas dropadas.",
      "cards.waiting": "Aguardando início do farm de cartas...",
      "farm.ready": "PRONTO PARA INICIAR",
      "farm.running": "FARM EM ANDAMENTO",
      "farm.heroTitle": "Aumente seu tempo de jogo",
      "farm.heroDesc": "Selecione até 32 jogos e mantenha todos ativos em segundo plano com motor Rust ultraleve.",
      "farm.start": "Iniciar farm",
      "farm.stop": "Parar farm",
      "farm.session": "Sessão atual",
      "farm.goal": "Meta da sessão",
      "farm.dailyLimit": "Limite diário",
      "farm.gamesCount": "Jogos no farm",
      "farm.statusWhileFarming": "STATUS NA STEAM DURANTE O FARM",
      "farm.safeOn": "Modo seguro (Limites ativos)",
      "farm.safeOff": "Farm Infinito ativado (∞)",
      "farm.safeDescOn": "Respeita a meta de sessão e limite diário configurados.",
      "farm.safeDescOff": "Boost contínuo sem limite de tempo ou pausa diária.",
      "farm.customLabel": "CAMUFLAGEM (JOGO NÃO-STEAM)",
      "farm.customTitle": "Nome de jogo customizado",
      "farm.customPlaceholder": "Ex.: Assistindo Filme / NextSAM",
      "farm.customHint": "Exibe este nome personalizado no seu perfil Steam durante o idle.",
      "farm.sleepLabel": "AGENDAMENTO · SLEEP TIMER",
      "farm.sleepTitle": "Parada automática",
      "farm.sleepOff": "Off",
      "farm.sleepSet": "Definir",
      "farm.statsLabel": "HISTÓRICO & MONITORAMENTO 24/7",
      "farm.statsTitle": "Horas farmadas usando o NextSAM",
      "farm.statsReset": "Zerar",
      "farm.statsLifetime": "Total no app",
      "farm.statsToday": "Hoje",
      "farm.statsLastSession": "Última sessão",
      "farm.statsHealth": "Conexão 24/7",
      "pref.autoPause": "Pausar e retomar automaticamente ao jogar",
      "pref.autoPauseDesc": "Independente do Modo Seguro: pausa o farm ao detectar um jogo aberto no PC e retoma sozinho ao fechar.",
      "farm.pickTitle": "Jogos para farmar",
      "farm.pickDesc": "Escolha até 32 jogos da sua biblioteca para farmar simultaneamente.",
      "farm.pick32": "Escolher 32",
      "farm.clear": "Limpar",
      "farm.search": "Buscar jogo...",
      "acc.title": "Contas Steam",
      "acc.subtitle": "Alterne entre contas com sessão salva sem digitar senha novamente.",
      "acc.howTitle": "✦ Como funciona",
      "acc.howDesc": "Alterne rapidamente entre suas sessões salvas. No PC usa o registro da Steam + atalhos .lnk; no Android usa um cofre criptografado via Android Keystore.",
      "acc.active": "Ativa",
      "acc.shortcut": "Criar atalho",
      "acc.switch": "Trocar conta",
      "acc.use": "Usar conta",
      "acc.connected": "Conectada",
      "acc.remove": "Remover",
      "clear.title": "Limpe sua atividade recente",
      "clear.desc": "Remove os jogos exibidos na aba \"Atividade Recente\" do seu perfil público da Steam sem alterar conquistas, horas jogadas ou qualquer outro dado da conta.",
      "clear.step1": "Abre três sessões ocultas simultâneas na Steam (AppIDs 635240–635242).",
      "clear.step2": "As sessões sobrescrevem os três jogos mais recentes da vitrine.",
      "clear.step3": "Fecha de forma limpa após alguns segundos; o perfil atualiza em instantes.",
      "clear.button": "Limpar atividade recente",
      "clear.recTitle": "✦ Recomendado",
      "clear.recDesc": "Feche qualquer jogo aberto antes de limpar a atividade. A sessão Steam precisa estar conectada.",
      "pref.language": "Idioma",
      "pref.languageDesc": "Escolha o idioma da interface.",
      "pref.farmSection": "Status & Farm Automático",
      "pref.farmSectionDesc": "Defina limites, proteção e comportamento de status Online/Invisível.",
      "pref.defaultStatus": "Status padrão ao farmar",
      "pref.defaultStatusDesc": "Aplicado automaticamente antes de iniciar farm de horas ou cartas.",
      "pref.restoreOnline": "Restaurar para Online ao encerrar farm",
      "pref.restoreOnlineDesc": "Se iniciou em Invisível, volta automaticamente para Online quando parar.",
      "pref.goal": "Meta da sessão de horas (h)",
      "pref.goalDesc": "O farm de horas para automaticamente ao atingir a meta.",
      "pref.daily": "Limite diário de horas (h)",
      "pref.dailyDesc": "Tempo máximo total de farm de horas permitido por dia.",
      "pref.cardPulse": "Intervalo de pulso do Farm de Cartas (min)",
      "pref.cardPulseDesc": "Tempo entre pausas limpas para a Steam processar e confirmar drops (recomendado: 10 min).",
      "pref.cardThreshold": "Limite de aquecimento de cartas (horas)",
      "pref.cardThresholdDesc": "Jogos abaixo desse tempo são aquecidos juntos; acima disso, farmam em Solo (padrão: 2h).",
      "pref.safe": "Modo seguro (Safe Mode)",
      "pref.safeDesc": "Pausa o farm instantaneamente se você abrir um dos jogos monitorados.",
      "pref.save": "Salvar preferências",
      "pref.saved": "Preferências salvas!",
      "pref.batteryTitle": "Execução em Segundo Plano (Bateria Android)",
      "pref.batteryDesc": "Desative a otimização de bateria para o Android não pausar o farm com a tela desligada.",
      "pref.batteryBtn": "Permitir",
      "pref.batteryOn": "Ativado",
      "pref.diagTitle": "Diagnóstico Steam",
      "prompt.eyebrow": "SESSÃO DA STEAM",
      "prompt.desc": "Escolha como deseja usar este jogo. Nenhuma sessão da Steam é aberta antes da sua confirmação.",
      "prompt.ach": "Gerenciar conquistas",
      "prompt.farm": "Adicionar ao farm de horas",
      "toast.langSaved": "Idioma alterado para Português (Brasil).",
      "toast.syncDone": "Biblioteca sincronizada com a Steam.",
    },
    "en-US": {
      "nav.library": "Library",
      "nav.cards": "Card Farm",
      "nav.farm": "Hour Farm",
      "nav.achievements": "Achievements",
      "nav.accounts": "Accounts",
      "nav.clear": "Clear Activity",
      "nav.appearance": "APPEARANCE",
      "nav.preferences": "Preferences",
      "mob.achievements": "Trophies",
      "mob.cards": "Cards",
      "mob.farm": "Hours",
      "mob.accounts": "Accounts",
      "mob.clear": "Clear",
      "mob.prefs": "Settings",
      "battery.banner": "Allow unrestricted battery usage so Android won't pause background farming.",
      "battery.allowBtn": "Allow",
      "sidebar.steamStatus": "STEAM STATUS",
      "status.online": "Online",
      "status.invisible": "Invisible",
      "status.keep": "Keep",
      "status.keepCurrent": "Keep current",
      "theme.light": "Light",
      "header.eyebrow": "NEXTSAM SUITE",
      "header.library": "My Library",
      "header.cards": "Card Farm",
      "header.farm": "Hour Farm",
      "header.achievements": "Achievements",
      "header.accounts": "Steam Accounts",
      "header.clear": "Clear Activity",
      "header.preferences": "Preferences",
      "steam.connecting": "Connecting to Steam...",
      "steam.connected": "Steam connected",
      "steam.disconnected": "Steam disconnected",
      "common.sync": "Sync",
      "common.refresh": "Refresh",
      "common.cancel": "Cancel",
      "common.confirm": "Confirm",
      "lib.search": "Search library...",
      "lib.sort0": "Sort: recent ▾",
      "lib.sort1": "Sort: playtime ▾",
      "lib.sort2": "Sort: name ▾",
      "lib.countOne": "1 game",
      "lib.countMany": "{0} games",
      "lib.installed": "Installed",
      "lib.neverPlayed": "Never played",
      "lib.empty": "No games found.",
      "lib.openSteam": "Open Steam and click Sync.",
      "hero.selectGame": "Select a game",
      "hero.playtime": "PLAYTIME",
      "hero.achievements": "ACHIEVEMENTS",
      "hero.progress": "PROGRESS",
      "ach.search": "Filter achievements...",
      "ach.filterAll": "All",
      "ach.filterLocked": "Locked",
      "ach.filterUnlocked": "Unlocked",
      "ach.lockAll": "Lock all",
      "ach.unlockAll": "✦ Unlock all",
      "ach.emptyPrompt": "Click a game in your library to manage achievements or farm hours.",
      "ach.apply": "Apply changes",
      "ach.applying": "Applying...",
      "ach.rarity": "RARITY",
      "ach.none": "This game has no achievements.",
      "ach.noMatch": "No achievements match your filter.",
      "ach.selected": "{0} of {1} selected",
      "ach.selectedMod": "{0} of {1} selected ({2} pending)",
      "ach.backToGames": "Back to games",
      "cards.authTitle": "Connect Steam Account",
      "cards.authDesc": "Sign in to your Steam account to boost hours, farm cards, and manage achievements. Credentials are encrypted locally.",
      "cards.needLoginTitle": "Connect your Steam account in the Accounts tab",
      "cards.needLoginDesc": "Sign in via QR Code, Login + Steam Guard, or Cookies in the Accounts tab to scan badges and farm cards automatically.",
      "cards.goToAccounts": "Go to Accounts & Sign In",
      "acc.addAccount": "+ Add account",
      "acc.hideAddAccount": "Close sign in",
      "acc.vaultEmpty": "No saved accounts in vault yet. Sign in above.",
      "acc.vaultCount": "{0} saved account(s) in secure vault.",
      "acc.localEmpty": "No accounts found in loginusers.vdf.",
      "acc.localCount": "{0} account(s) found on this PC.",
      "cards.tabQr": "Steam QR Code",
      "cards.tabCreds": "Login + Guard",
      "cards.tabCookies": "Cookies",
      "auth.userLabel": "Steam Username",
      "auth.userPlaceholder": "Your Steam login name",
      "auth.passLabel": "Password",
      "auth.passPlaceholder": "Your password (encrypted with Steam RSA)",
      "auth.guardLabel": "Steam Guard Code (2FA or Email)",
      "auth.submitGuard": "Submit Code",
      "auth.signIn": "Sign in to Steam",
      "cards.qrPlaceholder": "Click \"Generate QR Code\"",
      "cards.qrStep1": "Click Generate QR Code below.",
      "cards.qrStep2": "Open the Steam Mobile app → Steam Guard tab.",
      "cards.qrStep3": "Scan the code and approve sign-in. NextSAM detects it automatically!",
      "cards.genQr": "Generate QR Code",
      "cards.cookieOptional": "(optional — auto-generated if blank)",
      "cards.cookieHelp": "In your browser signed in at steamcommunity.com, press F12 → Application → Cookies → copy the steamLoginSecure value.",
      "cards.validateCookies": "Validate & Connect",
      "cards.ready": "READY TO FARM CARDS",
      "cards.heroTitle": "Smart Card Drop Engine",
      "cards.heroDesc": "Warms games under 2h together in parallel, then switches to Solo mode (1 at a time) for maximum drop speed with clean pulses.",
      "cards.checkNow": "Check Drops Now",
      "cards.start": "Start Card Farm",
      "cards.stop": "Stop Card Farm",
      "cards.nextPulse": "Next Drop Pulse",
      "cards.remaining": "Cards Remaining",
      "cards.dropped": "Dropped This Session",
      "cards.statusWhileFarming": "STEAM STATUS WHILE FARMING",
      "cards.algorithm": "DROP ALGORITHM",
      "cards.modeSmart": "Smart Auto",
      "cards.modeSolo": "Solo Only",
      "cards.modeBatch": "Warm <2h",
      "cards.rescan": "Scan Badges",
      "cards.logout": "Sign Out",
      "cards.queueTitle": "Games with Card Drops",
      "cards.queueEmpty": "Scan your badges to load the queue.",
      "cards.scanHint": "Click \"Scan Badges\" to detect remaining drops.",
      "cards.liveTitle": "Live Activity",
      "cards.liveSub": "Track drop pulses, status changes and dropped cards.",
      "cards.waiting": "Waiting for card farm to start...",
      "farm.ready": "READY TO START",
      "farm.running": "FARMING IN PROGRESS",
      "farm.heroTitle": "Boost your playtime",
      "farm.heroDesc": "Pick up to 32 games and keep them all idling in the background with our ultra-light Rust engine.",
      "farm.start": "Start farm",
      "farm.stop": "Stop farm",
      "farm.session": "Current session",
      "farm.goal": "Session goal",
      "farm.dailyLimit": "Daily limit",
      "farm.gamesCount": "Games idling",
      "farm.statusWhileFarming": "STEAM STATUS WHILE FARMING",
      "farm.safeOn": "Safe mode (Limits active)",
      "farm.safeOff": "Infinite Farm enabled (∞)",
      "farm.safeDescOn": "Enforces configured session goal and daily limit.",
      "farm.safeDescOff": "Continuous idling with no time cap or forced daily pause.",
      "farm.customLabel": "CAMOUFLAGE (NON-STEAM GAME)",
      "farm.customTitle": "Custom game name",
      "farm.customPlaceholder": "e.g. Watching Movie / NextSAM",
      "farm.customHint": "Displays this custom title on your Steam profile while idling.",
      "farm.sleepLabel": "SCHEDULE · SLEEP TIMER",
      "farm.sleepTitle": "Auto-stop timer",
      "farm.sleepOff": "Off",
      "farm.sleepSet": "Set",
      "farm.statsLabel": "HISTORY & 24/7 MONITOR",
      "farm.statsTitle": "Hours farmed using NextSAM",
      "farm.statsReset": "Reset",
      "farm.statsLifetime": "Lifetime in app",
      "farm.statsToday": "Today",
      "farm.statsLastSession": "Last session",
      "farm.statsHealth": "24/7 Connection",
      "pref.autoPause": "Auto-pause & auto-resume when playing",
      "pref.autoPauseDesc": "Independent of Safe Mode: pauses farming when you launch a PC game and resumes automatically when closed.",
      "farm.pickTitle": "Games to farm",
      "farm.pickDesc": "Pick up to 32 games from your library to idle simultaneously.",
      "farm.pick32": "Pick 32",
      "farm.clear": "Clear",
      "farm.search": "Search game...",
      "acc.title": "Steam Accounts",
      "acc.subtitle": "Switch between saved Steam accounts without re-entering your password.",
      "acc.howTitle": "✦ How it works",
      "acc.howDesc": "Switch seamlessly between saved sessions. On PC uses Steam Registry + .lnk shortcuts; on Android uses an Android Keystore encrypted vault.",
      "acc.active": "Active",
      "acc.shortcut": "Create shortcut",
      "acc.switch": "Switch account",
      "acc.use": "Use account",
      "acc.connected": "Connected",
      "acc.remove": "Remove",
      "clear.title": "Clear recent activity",
      "clear.desc": "Removes the 3 games shown under \"Recent Activity\" on your public Steam profile without touching achievements or playtime.",
      "clear.step1": "Opens three hidden Steam sessions simultaneously (AppIDs 635240–635242).",
      "clear.step2": "These sessions push your three recent games off the profile showcase.",
      "clear.step3": "Closes cleanly after a few seconds; your profile updates shortly after.",
      "clear.button": "Clear recent activity",
      "clear.recTitle": "✦ Recommended",
      "clear.recDesc": "Close any running game before clearing activity. Your Steam session must be connected.",
      "pref.language": "Language",
      "pref.languageDesc": "Choose the interface language.",
      "pref.farmSection": "Status & Auto Farm",
      "pref.farmSectionDesc": "Configure session limits, Safe Mode and Online/Invisible behavior.",
      "pref.defaultStatus": "Default status while farming",
      "pref.defaultStatusDesc": "Applied automatically before starting hour or card farming.",
      "pref.restoreOnline": "Restore to Online when farming stops",
      "pref.restoreOnlineDesc": "If started Invisible, automatically switches back to Online on stop.",
      "pref.goal": "Hour session goal (h)",
      "pref.goalDesc": "Hour farm stops automatically when the goal is reached.",
      "pref.daily": "Daily hour limit (h)",
      "pref.dailyDesc": "Maximum total hour farming time allowed per day.",
      "pref.cardPulse": "Card Farm pulse interval (min)",
      "pref.cardPulseDesc": "Time between clean pauses so Steam flushes card drops (recommended: 10 min).",
      "pref.cardThreshold": "Card warm-up threshold (hours)",
      "pref.cardThresholdDesc": "Games under this playtime warm up together; above it they farm Solo (default: 2h).",
      "pref.safe": "Safe Mode",
      "pref.safeDesc": "Immediately pauses farming if you open one of the watched games.",
      "pref.save": "Save preferences",
      "pref.saved": "Preferences saved!",
      "pref.batteryTitle": "Background Execution (Android Battery)",
      "pref.batteryDesc": "Disable battery optimization so Android does not stop farming with the screen off.",
      "pref.batteryBtn": "Allow",
      "pref.batteryOn": "Enabled",
      "pref.diagTitle": "Steam Diagnostics",
      "prompt.eyebrow": "STEAM SESSION",
      "prompt.desc": "Choose how you want to use this game. No Steam session is started until you confirm.",
      "prompt.ach": "Manage achievements",
      "prompt.farm": "Add to hour farm",
      "toast.langSaved": "Language switched to English.",
      "toast.syncDone": "Library synced with Steam.",
    },
  };

  function currentLang() {
    return state.settings.language === "en-US" ? "en-US" : "pt-BR";
  }

  function t(key, ...args) {
    const dict = I18N[currentLang()] || I18N["pt-BR"];
    let text = dict[key] ?? I18N["pt-BR"][key] ?? key;
    args.forEach((a, i) => {
      text = text.replace(`{${i}}`, String(a));
    });
    return text;
  }

  function applyLanguageToDom() {
    document.documentElement.lang = currentLang();
    document.querySelectorAll("[data-i18n]").forEach((el) => {
      const k = el.getAttribute("data-i18n");
      if (k) el.textContent = t(k);
    });
    document.querySelectorAll("[data-i18n-placeholder]").forEach((el) => {
      const k = el.getAttribute("data-i18n-placeholder");
      if (k) el.setAttribute("placeholder", t(k));
    });
    $("pageTitle").textContent = t(`header.${state.page}`);
    renderSteamStatus();
    renderLibrary();
    renderAchievements();
    updateAchHeroStats();
    renderFarmPicker();
    renderHoursFarmState();
    renderCardFarmState();
    renderAccounts();
    applySettingsToUI();
  }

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
    if (!mins || mins <= 0) return t("lib.neverPlayed");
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
    state.page = page;
    document.querySelectorAll(".nav-item, .mob-btn").forEach((b) => {
      b.classList.toggle("active", b.dataset.page === page);
    });

    const isLibOrAch = page === "library" || page === "achievements";
    document.querySelectorAll(".page").forEach((s) => s.classList.remove("active"));
    if (isLibOrAch) {
      $("page-library").classList.add("active");
      $("librarySplit").classList.toggle("full-detail", !IS_ANDROID && page === "achievements");
    } else {
      const target = $(`page-${page}`);
      if (target) target.classList.add("active");
    }

    $("pageTitle").textContent = t(`header.${page}`);

    if (page === "accounts") refreshAccounts();
    if (page === "farm") renderFarmPicker();
    if (page === "cards") renderCardAuthView();
  }

  document.querySelectorAll(".nav-item[data-page], .mob-btn[data-page]").forEach((btn) => {
    btn.addEventListener("click", () => navigate(btn.dataset.page));
  });
  $("userCardBtn").onclick = () => navigate("accounts");
  if ($("mobileProfileBtn")) $("mobileProfileBtn").onclick = () => navigate("accounts");

  async function persistSettings(showFeedback = false) {
    try {
      const saved = await rpc("saveSettings", state.settings);
      if (saved && typeof saved === "object") {
        state.settings = { ...state.settings, ...saved };
      }
      applySettingsToUI();
      if (showFeedback) {
        if ($("prefStatusText")) $("prefStatusText").textContent = t("pref.saved");
        showToast(t("pref.saved"));
      }
      return true;
    } catch (e) {
      if (showFeedback && $("prefStatusText")) $("prefStatusText").textContent = e.message;
      showToast(e.message || "Falha ao salvar preferências.");
      return false;
    }
  }

  // -------------------- Theme & Persona Controls --------------------
  function applyTheme(theme, persist = false) {
    const norm = theme === "light" ? "light" : "oled";
    document.documentElement.setAttribute("data-theme", norm);
    state.settings.theme = norm;
    document.querySelectorAll("#themeSeg .seg-btn").forEach((b) => {
      b.classList.toggle("active", b.dataset.themeVal === norm);
    });
    if (persist) {
      persistSettings(false);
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
        persistSettings(false);
      };
    });
  });

  // -------------------- Initial Bootstrap & Sync --------------------
  function currentAccountKey() {
    if (state.accountKey && state.accountKey !== "0") return String(state.accountKey);
    if (state.webAuth?.steamId64 && String(state.webAuth.steamId64) !== "0") {
      return String(state.webAuth.steamId64);
    }
    const envSid = state.env?.steamId64;
    if (typeof envSid === "string" && envSid && envSid !== "0") return envSid;
    return "default";
  }

  function restoreSavedHoursSelection() {
    if (state.hoursFarm?.active && Array.isArray(state.hoursFarm.activeAppIds) && state.hoursFarm.activeAppIds.length > 0) {
      state.farmSelectedIds = new Set(state.hoursFarm.activeAppIds.slice(0, 32).map(Number));
      return;
    }
    const map = state.settings.savedHoursApps || {};
    const key = currentAccountKey();
    let saved = null;
    if (Array.isArray(map[key])) {
      saved = map[key];
    } else if (Array.isArray(map["default"]) && map["default"].length > 0) {
      saved = map["default"];
    } else if (key !== "default") {
      // Fallback: if an older build saved under a JS-rounded SteamID64 key, recover it once!
      const prefix = key.slice(0, 12);
      const nearKey = Object.keys(map).find((k) => k.startsWith(prefix) && Array.isArray(map[k]) && map[k].length > 0);
      if (nearKey) saved = map[nearKey];
    }

    if (Array.isArray(saved)) {
      state.farmSelectedIds = new Set(saved.slice(0, 32).map(Number));
    } else if (key === "default" && state.farmSelectedIds.size > 0) {
      // Keep selection until account finishes connecting
    } else {
      state.farmSelectedIds = new Set();
    }
  }

  function persistHoursSelection() {
    const ids = Array.from(state.farmSelectedIds).slice(0, 32);
    const key = currentAccountKey();
    if (!state.settings.savedHoursApps) state.settings.savedHoursApps = {};
    state.settings.savedHoursApps[key] = ids;
    rpc("saveHoursSelection", { appIds: ids })
      .then((res) => {
        if (res && res.savedHoursApps) {
          state.settings.savedHoursApps = res.savedHoursApps;
        }
      })
      .catch((err) => {
        showToast(err?.message || "Erro ao salvar jogos selecionados.");
      });
  }

  function applySnapshot(data) {
    state.connected = !!data.connected;
    state.connectionError = data.connectionError || null;
    if (data.accountKey) {
      state.accountKey = String(data.accountKey);
    } else if (data.webAuth?.steamId64 && String(data.webAuth.steamId64) !== "0") {
      state.accountKey = String(data.webAuth.steamId64);
    } else if (typeof data.env?.steamId64 === "string" && data.env.steamId64 !== "0") {
      state.accountKey = data.env.steamId64;
    }
    state.env = data.env || null;
    state.games = data.games || [];
    if (!IS_ANDROID && data.accounts) state.accounts = data.accounts;
    state.settings = { ...state.settings, ...(data.settings || {}) };
    state.webAuth = data.webAuth || { authenticated: false };
    state.badgeGames = data.badgeGames || [];
    if (data.hoursFarm) state.hoursFarm = data.hoursFarm;
    if (data.cardFarm) state.cardFarm = data.cardFarm;

    restoreSavedHoursSelection();
    applyTheme(state.settings.theme, false);
    syncPersonaSelectors(state.settings.farmPersonaStatus || "invisible");
    applyLanguageToDom();
    renderCardAuthView();

    // Restore in-progress QR or Steam Guard auth if Android recreated the WebView while switching apps
    if (!state.webAuth?.authenticated && data.pendingAuth) {
      const p = data.pendingAuth;
      if (p.kind === "qr" && p.qrSvg) {
        state.qrSession = { clientId: p.clientId, requestId: p.requestId };
        $("qrContainer").innerHTML = p.qrSvg;
        $("qrStatusText").textContent = "Aguardando aprovação no app Steam Mobile...";
      } else if (p.kind === "creds") {
        state.credsSession = {
          clientId: p.clientId,
          requestId: p.requestId,
          steamId64: p.steamId64,
          codeType: p.codeType || "device_code",
        };
        $("guardCodeBox").classList.remove("hidden");
        $("credsStatusText").textContent = "Digite o código do Steam Guard ou aprove no app Steam.";
      }
    }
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
            if (auto && (auto.connected || auto.webAuth?.authenticated)) {
              applySnapshot(auto);
              await refreshAccounts();
              if (auto.connected) scanCardDrops(true);
            }
          } catch (_) {}
        }
        // First login lives in Accounts tab; once logged in, land on Cards (or stay on current tab on sync)
        if (!isSync) {
          const isAuthed = state.connected || !!state.webAuth?.authenticated;
          navigate(isAuthed ? "cards" : "accounts");
        }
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

  function applyBatteryUi(exempt) {
    if (!IS_ANDROID) return;
    if ($("androidBatteryBanner")) {
      $("androidBatteryBanner").classList.toggle("hidden", !!exempt);
    }
    if (exempt) {
      $("batteryStatusDesc").textContent = "Otimização de bateria já desativada! O farm pode rodar livremente em segundo plano.";
      $("requestBatteryBtn").textContent = t("pref.batteryOn");
      $("requestBatteryBtn").disabled = true;
    } else {
      $("batteryStatusDesc").textContent = t("pref.batteryDesc");
      $("requestBatteryBtn").textContent = t("pref.batteryBtn");
      $("requestBatteryBtn").disabled = false;
    }
  }

  async function refreshBatteryStatus() {
    if (!IS_ANDROID) return;
    try {
      const res = await rpc("getBatteryStatus");
      applyBatteryUi(!!res.exempt);
    } catch (_) {}
  }

  async function requestBatteryPermission() {
    await rpc("requestBatteryExemption");
    setTimeout(refreshBatteryStatus, 1800);
  }

  if ($("requestBatteryBtn")) {
    $("requestBatteryBtn").onclick = requestBatteryPermission;
  }
  if ($("bannerBatteryBtn")) {
    $("bannerBatteryBtn").onclick = requestBatteryPermission;
  }

  $("syncBtn").onclick = () => bootstrap(true);

  function renderSteamStatus() {
    const ok = state.connected;
    $("steamDot").className = `dot ${ok ? "dot-green" : "dot-danger"}`;
    $("steamPillText").textContent = ok ? t("steam.connected") : t("steam.disconnected");
    $("sidebarStatusDot").className = `dot ${ok ? "dot-green" : "dot-gray"}`;
    $("sidebarStatusText").textContent = ok ? t("status.online") : "Offline";

    if (state.env) {
      const name = state.env.personaName || "Jogador";
      $("sidebarUserName").textContent = name;
      const avHtml = state.env.avatarDataUrl
        ? `<img src="${state.env.avatarDataUrl}" alt="" />`
        : `<span>${escapeHtml(name.slice(0, 1).toUpperCase())}</span>`;
      $("sidebarAvatar").innerHTML = avHtml;
      if ($("mobileAvatar")) $("mobileAvatar").innerHTML = avHtml;
      if ($("mobileUserName")) $("mobileUserName").textContent = name;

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
    $("libCountLabel").textContent = list.length === 1 ? t("lib.countOne") : t("lib.countMany", list.length);
    $("libSortBtn").textContent = t(`lib.sort${state.sortMode}`);

    const container = $("libList");
    if (list.length === 0) {
      container.innerHTML = `<div class="empty-state">${state.connected ? t("lib.empty") : t("lib.openSteam")}</div>`;
      return;
    }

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
            ${g.installed ? `<span class="accent-text">${t("lib.installed")}</span>` : ""}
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
      persistHoursSelection();
    }
    navigate("farm");
    renderFarmPicker();
    showToast(`${g.name} adicionado e salvo na fila do farm de horas.`);
  };

  $("promptAchBtn").onclick = async () => {
    $("gamePromptModal").classList.add("hidden");
    const g = state.promptGame;
    if (!g) return;
    state.selectedGame = g;
    renderLibrary();
    updateHero(g);
    if ($("librarySplit")) $("librarySplit").classList.add("mobile-show-detail");
    if ($("mobileDetailGameName")) $("mobileDetailGameName").textContent = g.name;
    await loadAchievements(g);
  };

  if ($("mobileAchBackBtn")) {
    $("mobileAchBackBtn").onclick = () => {
      if ($("librarySplit")) $("librarySplit").classList.remove("mobile-show-detail");
    };
  }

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
        ? t("ach.selectedMod", unlocked, total, modified)
        : t("ach.selected", unlocked, total);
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

  // ==================== CARD FARMING & STEAM AUTH (IN ACCOUNTS TAB) ====================
  function renderCardAuthView() {
    const authed = !!state.webAuth?.authenticated;
    if ($("cardAuthPrompt")) $("cardAuthPrompt").classList.toggle("hidden", authed);
    if ($("cardFarmDashboard")) $("cardFarmDashboard").classList.toggle("hidden", !authed);

    // Login form now lives in the Accounts tab: visible whenever not logged in OR when user clicks "+ Adicionar conta"
    const showLoginCard = !authed || !!state.showAddAccount;
    if ($("cardAuthGate")) $("cardAuthGate").classList.toggle("hidden", !showLoginCard);
    if ($("toggleAddAccountBtn")) {
      $("toggleAddAccountBtn").classList.toggle("hidden", !authed);
      $("toggleAddAccountBtn").textContent = state.showAddAccount ? t("acc.hideAddAccount") : t("acc.addAccount");
    }

    if (authed) {
      renderCardGamesList();
      renderCardFarmState();
    }
  }

  if ($("goToAccountsLoginBtn")) {
    $("goToAccountsLoginBtn").onclick = () => {
      state.showAddAccount = true;
      navigate("accounts");
      renderCardAuthView();
    };
  }

  if ($("toggleAddAccountBtn")) {
    $("toggleAddAccountBtn").onclick = () => {
      state.showAddAccount = !state.showAddAccount;
      renderCardAuthView();
    };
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
            state.showAddAccount = false;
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
          // Do NOT clear credsSession on transient network errors (e.g. switching to Steam app to copy code)
          $("credsStatusText").textContent = "Aguardando código Steam Guard ou confirmação...";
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
    const code = $("credGuardCode").value.trim().toUpperCase();
    if (!code) {
      showToast("Digite o código do Steam Guard.");
      return;
    }
    if (!state.credsSession && !IS_ANDROID) {
      showToast("Sessão de login expirou. Clique em Entrar novamente.");
      return;
    }
    $("submitGuardBtn").disabled = true;
    $("credsStatusText").textContent = "Enviando código Steam Guard...";
    try {
      const res = await rpc("submitSteamGuard", {
        clientId: state.credsSession?.clientId || "",
        requestId: state.credsSession?.requestId || "",
        steamId64: state.credsSession?.steamId64 || "",
        code,
        codeType: state.credsSession?.codeType || "device_code",
      });
      if (res && res.status === "authenticated") {
        stopCredsPolling();
        state.showAddAccount = false;
        $("credPass").value = "";
        $("credGuardCode").value = "";
        $("guardCodeBox").classList.add("hidden");
        if (res.snapshot) {
          applySnapshot(res.snapshot);
        } else {
          state.webAuth = { authenticated: true, steamId64: res.steamId64, accountName: res.accountName };
          renderCardAuthView();
        }
        if (IS_ANDROID) await refreshAccounts();
        showToast("Conectado à Steam com sucesso!");
        scanCardDrops(false);
      } else {
        $("credsStatusText").textContent = "Código aceito! Concluindo login...";
        // Immediately trigger a poll so the user doesn't wait for the next interval
        if (state.credsSession) {
          try {
            const poll = await rpc("pollAuth", {
              clientId: state.credsSession.clientId,
              requestId: state.credsSession.requestId,
            });
            if (poll.status === "authenticated") {
              stopCredsPolling();
              state.showAddAccount = false;
              $("credPass").value = "";
              $("credGuardCode").value = "";
              $("guardCodeBox").classList.add("hidden");
              if (poll.snapshot) applySnapshot(poll.snapshot);
              if (IS_ANDROID) await refreshAccounts();
              showToast("Conectado à Steam com sucesso!");
              scanCardDrops(false);
            }
          } catch (_) {}
        }
      }
    } catch (e) {
      $("credsStatusText").textContent = e.message;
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

  async function pollQrOnce() {
    if (!state.qrSession) return;
    try {
      const poll = await rpc("pollQrAuth", state.qrSession);
      if (poll.status === "authenticated") {
        stopQrPolling();
        state.showAddAccount = false;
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
    } catch (_) {
      // Ignore transient network pause when switching between Steam Mobile & NextSAM
    }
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

      state.qrTimer = setInterval(pollQrOnce, Math.max(3000, Math.round((qr.intervalSecs || 4) * 1000)));
    } catch (e) {
      $("qrStatusText").textContent = e.message;
      showToast(e.message);
    } finally {
      $("startQrBtn").disabled = false;
    }
  };

  // When returning from the Steam Mobile app (QR/Guard), immediately check auth completion!
  document.addEventListener("visibilitychange", async () => {
    if (document.visibilityState !== "visible") return;
    if (state.qrSession) {
      pollQrOnce();
    } else if (IS_ANDROID && !state.webAuth?.authenticated) {
      try {
        const snap = await rpc("init");
        if (snap && snap.webAuth?.authenticated) {
          applySnapshot(snap);
          await refreshAccounts();
          showToast("Conectado à Steam com sucesso!");
          scanCardDrops(false);
        }
      } catch (_) {}
    }
  });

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
      state.showAddAccount = false;
      if (res.snapshot) {
        applySnapshot(res.snapshot);
      } else {
        state.webAuth = {
          authenticated: true,
          steamId64: res.steamId64,
          accountName: res.accountName,
        };
        renderCardAuthView();
      }
      if (IS_ANDROID) await refreshAccounts();
      $("cookieSls").value = "";
      showToast("Sessão Steam Web validada e salva!");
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
    stopCredsPolling();
    await rpc("logoutWebAuth");
    state.webAuth = { authenticated: false };
    state.badgeGames = [];
    if (IS_ANDROID) {
      state.connected = false;
      renderSteamStatus();
      navigate("accounts");
    }
    renderCardAuthView();
    showToast("Sessão encerrada.");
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
      if (e.message.includes("SESSION_EXPIRED") && !(IS_ANDROID && state.connected)) {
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
      persistSettings(false);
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

    $("cardToggleBtn").textContent = active ? t("cards.stop") : t("cards.start");
    $("cardToggleBtn").className = active ? "btn btn-danger" : "btn btn-primary";
    $("cardCheckNowBtn").classList.toggle("hidden", !active);

    const phaseText = {
      idle: [t("cards.ready"), t("cards.heroTitle")],
      warming_batch: [
        `BATCH < ${state.settings.cardThresholdHours}H (${cf.activeAppIds?.length || 0})`,
        `${t("cards.modeBatch")} (${cf.personaStatus === "invisible" ? t("status.invisible") : cf.personaStatus === "online" ? t("status.online") : t("status.keep")})`,
      ],
      solo_drop: [
        t("cards.modeSolo").toUpperCase(),
        cf.activeGameNames?.[0] || "...",
      ],
      checking: [t("cards.checkNow").toUpperCase(), "..."],
    }[cf.phase || "idle"] || [t("nav.cards"), "..."];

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
    persistHoursSelection();
  });

  $("farmSearch").addEventListener("input", debounce(renderFarmPicker, 80));

  $("pick32Btn").onclick = () => {
    if (state.hoursFarm.active) return;
    for (const g of state.games) {
      if (state.farmSelectedIds.size >= 32) break;
      state.farmSelectedIds.add(g.appId);
    }
    renderFarmPicker();
    persistHoursSelection();
    showToast(`${state.farmSelectedIds.size} jogos selecionados e salvos!`);
  };

  $("clearPickBtn").onclick = () => {
    if (state.hoursFarm.active) return;
    state.farmSelectedIds.clear();
    renderFarmPicker();
    persistHoursSelection();
  };

  // Custom Non-Steam Game controls
  if ($("customGameToggle")) {
    $("customGameToggle").onchange = () => {
      state.settings.customGameEnabled = $("customGameToggle").checked;
      persistSettings(false);
    };
  }
  if ($("customGameInput")) {
    $("customGameInput").addEventListener(
      "input",
      debounce(() => {
        state.settings.customGameName = $("customGameInput").value.trim();
        persistSettings(false);
      }, 350)
    );
  }

  // Sleep Timer controls
  async function applySleepTimer(minutes) {
    try {
      await rpc("setSleepTimer", { minutes: Number(minutes) || 0 });
      document.querySelectorAll("#sleepPresets .sleep-btn").forEach((b) => {
        b.classList.toggle("active", Number(b.dataset.sleepMin) === Number(minutes));
      });
      if (minutes > 0) {
        const h = Math.floor(minutes / 60);
        const m = minutes % 60;
        showToast(h > 0 ? `Sleep Timer ativado: ${h}h${m > 0 ? m + "m" : ""}` : `Sleep Timer ativado: ${m} min`);
      } else {
        showToast("Sleep Timer cancelado.");
      }
    } catch (e) {
      showToast(e.message);
    }
  }

  document.querySelectorAll("#sleepPresets .sleep-btn").forEach((b) => {
    b.onclick = () => applySleepTimer(Number(b.dataset.sleepMin));
  });
  if ($("sleepCustomApplyBtn")) {
    $("sleepCustomApplyBtn").onclick = () => {
      const mins = parseInt($("sleepCustomMin").value, 10);
      if (isNaN(mins) || mins <= 0 || mins > 1440) {
        showToast("Informe um tempo entre 1 e 1440 minutos.");
        return;
      }
      applySleepTimer(mins);
    };
  }
  if ($("sleepCancelBtn")) {
    $("sleepCancelBtn").onclick = () => applySleepTimer(0);
  }

  if ($("resetFarmStatsBtn")) {
    $("resetFarmStatsBtn").onclick = async () => {
      const ok = await showConfirm(
        "Zerar histórico",
        "Deseja zerar o contador de horas farmadas no NextSAM? (Isso não afeta suas horas na Steam.)"
      );
      if (!ok) return;
      try {
        const updated = await rpc("resetFarmStats");
        state.settings = { ...state.settings, ...updated };
        state.hoursFarm.totalFarmedSecs = 0;
        renderHoursFarmState();
        showToast("Histórico de horas zerado.");
      } catch (e) {
        showToast(e.message);
      }
    };
  }

  function formatHoursMinutes(totalSecs) {
    const s = Math.max(0, Math.floor(totalSecs || 0));
    if (s > 0 && s < 60) return `${s}s`;
    const h = Math.floor(s / 3600);
    const m = Math.floor((s % 3600) / 60);
    return `${h}h ${String(m).padStart(2, "0")}m`;
  }

  $("hoursToggleBtn").onclick = async () => {
    if (state.hoursFarm.active) {
      await rpc("stopHoursFarm");
      return;
    }
    const ids = Array.from(state.farmSelectedIds);
    const customEnabled = $("customGameToggle") ? $("customGameToggle").checked : !!state.settings.customGameEnabled;
    const customName = $("customGameInput") ? $("customGameInput").value.trim() : (state.settings.customGameName || "").trim();
    if (ids.length === 0 && !(customEnabled && customName)) {
      showToast("Selecione pelo menos um jogo ou ative um Nome Customizado.");
      return;
    }
    $("hoursToggleBtn").disabled = true;
    $("hoursToggleBtn").textContent = `Iniciando...`;
    try {
      const res = await rpc("startHoursFarm", {
        appIds: ids,
        personaStatus: state.settings.farmPersonaStatus,
        customGameEnabled: customEnabled,
        customGameName: customName,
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
    const paused = !!hf.paused;

    $("navHoursDot").classList.toggle("hidden", !active);
    $("hoursPlayBadge").classList.toggle("active", active && !paused);
    $("hoursPlaySvg").innerHTML = active
      ? `<rect x="6" y="5" width="4" height="14" rx="1"/><rect x="14" y="5" width="4" height="14" rx="1"/>`
      : `<polygon points="6 4 20 12 6 20 6 4"/>`;

    const infBadge = hf.infiniteMode || !state.settings.safeMode ? " • ∞" : "";
    $("hoursEyebrow").textContent = active
      ? (paused ? "PAUSADO / AUTO-PAUSE" : `${t("farm.running")}${infBadge}`)
      : t("farm.ready");
    $("hoursTitle").textContent = active
      ? (hf.customGameName
          ? `${hf.customGameName}${hf.activeCount > 1 ? ` (+${hf.activeCount - 1})` : ""}`
          : `${t("nav.farm")} (${hf.activeCount} • ${hf.personaStatus === "invisible" ? t("status.invisible") : hf.personaStatus === "online" ? t("status.online") : t("status.keep")})`)
      : t("farm.heroTitle");
    if (active && paused && hf.pauseReason) {
      $("hoursDesc").textContent = hf.pauseReason;
    } else {
      $("hoursDesc").textContent = t("farm.heroDesc");
    }

    $("hoursToggleBtn").textContent = active ? t("farm.stop") : t("farm.start");
    $("hoursToggleBtn").className = active ? "btn btn-danger" : "btn btn-primary";
    $("hoursTimerVal").textContent = formatDuration(hf.elapsedSecs);
    $("hoursSelectionCard").style.opacity = active ? "0.6" : "1";

    const sleepRem = hf.sleepTimerRemainingSecs ?? state.cardFarm?.sleepTimerRemainingSecs ?? null;
    if ($("sleepTimerPill")) {
      if (typeof sleepRem === "number" && sleepRem > 0) {
        $("sleepTimerPill").textContent = `⏱ ${formatDuration(sleepRem)}`;
        $("sleepTimerPill").classList.remove("hidden");
        if ($("sleepCancelBtn")) $("sleepCancelBtn").classList.remove("hidden");
      } else {
        $("sleepTimerPill").classList.add("hidden");
        if ($("sleepCancelBtn")) $("sleepCancelBtn").classList.add("hidden");
      }
    }

    // Lifetime farmed hours & 24/7 health monitor
    const totalSecs = Math.max(hf.totalFarmedSecs || 0, state.settings.totalFarmedSeconds || 0);
    const todaySecs = Math.max(hf.dailyUsedSecs || 0, state.settings.farmUsageSeconds || 0);
    if ($("statsLifetimeVal")) $("statsLifetimeVal").textContent = formatHoursMinutes(totalSecs);
    if ($("statsTodayVal")) $("statsTodayVal").textContent = formatHoursMinutes(todaySecs);
    if ($("statsLastSessionVal")) {
      const lastSec = active ? hf.elapsedSecs : (state.settings.lastSessionSeconds || 0);
      const lastGames = active ? hf.selectedCount : (state.settings.lastSessionGamesCount || 0);
      $("statsLastSessionVal").textContent =
        lastSec > 0
          ? `${formatHoursMinutes(lastSec)}${lastGames > 0 ? ` · ${lastGames}j` : ""}`
          : "—";
    }
    if ($("statsHealthVal")) {
      const net = hf.networkType || (state.connected ? "Online" : "Offline");
      const rec = hf.reconnectCount || 0;
      $("statsHealthVal").textContent = rec > 0 ? `${net} (${rec}x rec)` : net;
      $("statsHealthVal").className = state.connected ? "green-text" : "danger-text";
    }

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
    if (IS_ANDROID) {
      $("accountsSubtitle").textContent =
        list.length === 0 ? t("acc.vaultEmpty") : t("acc.vaultCount", list.length);
    } else {
      $("accountsSubtitle").textContent =
        list.length === 0 ? t("acc.localEmpty") : t("acc.localCount", list.length);
    }

    const container = $("accountsList");
    if (list.length === 0) {
      container.innerHTML = IS_ANDROID
        ? ""
        : `<div class="card empty-state">Nenhuma conta salva encontrada. Abra a Steam e entre em uma conta primeiro.</div>`;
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
    if ($("prefAutoPauseResume")) $("prefAutoPauseResume").checked = s.autoPauseResume !== false;
    $("prefRestoreOnline").checked = !!s.restoreOnlineAfterFarm;
    $("prefCardCheckMin").value = s.cardCheckMinutes || 10;
    $("prefCardThreshold").value = s.cardThresholdHours || 2;
    if ($("customGameToggle")) $("customGameToggle").checked = !!s.customGameEnabled;
    if ($("customGameInput") && document.activeElement !== $("customGameInput")) {
      $("customGameInput").value = s.customGameName || "";
    }

    $("hoursGoalVal").textContent = s.safeMode ? `${s.farmTargetHours}h` : "∞";
    $("hoursLimitVal").textContent = s.safeMode ? `${s.farmDailyLimitHours}h` : "∞";
    $("hoursSafeTitle").textContent = s.safeMode ? t("farm.safeOn") : t("farm.safeOff");
    $("hoursSafeDesc").textContent = s.safeMode ? t("farm.safeDescOn") : t("farm.safeDescOff");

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
      applyLanguageToDom();
      persistSettings(false);
      showToast(t("toast.langSaved"));
    };
  });

  function readAndSavePreferences(showFeedback = true) {
    const target = parseFloat($("prefTargetHours").value);
    const limit = parseFloat($("prefDailyLimit").value);
    const checkMin = parseInt($("prefCardCheckMin").value, 10);
    const threshold = parseFloat($("prefCardThreshold").value);

    if (isNaN(target) || target <= 0 || target > 24) {
      if (showFeedback) $("prefStatusText").textContent = "Informe uma meta entre 0.1 e 24 horas.";
      return;
    }
    if (isNaN(limit) || limit < 0.5 || limit > 24) {
      if (showFeedback) $("prefStatusText").textContent = "Informe um limite diário entre 0.5 e 24 horas.";
      return;
    }

    state.settings.farmTargetHours = target;
    state.settings.farmDailyLimitHours = limit;
    state.settings.safeMode = $("prefSafeMode").checked;
    if ($("prefAutoPauseResume")) {
      state.settings.autoPauseResume = $("prefAutoPauseResume").checked;
    }
    state.settings.restoreOnlineAfterFarm = $("prefRestoreOnline").checked;
    state.settings.cardCheckMinutes = isNaN(checkMin) ? 10 : Math.min(30, Math.max(3, checkMin));
    state.settings.cardThresholdHours = isNaN(threshold) ? 2 : Math.min(5, Math.max(0.5, threshold));

    return persistSettings(showFeedback);
  }

  $("savePrefsBtn").onclick = () => readAndSavePreferences(true);

  // Also auto-save immediately whenever any preference toggle or number changes!
  ["prefSafeMode", "prefAutoPauseResume", "prefRestoreOnline"].forEach((id) => {
    const el = $(id);
    if (el) el.addEventListener("change", () => readAndSavePreferences(false));
  });
  ["prefTargetHours", "prefDailyLimit", "prefCardCheckMin", "prefCardThreshold"].forEach((id) => {
    const el = $(id);
    if (el) el.addEventListener("change", () => readAndSavePreferences(false));
  });

  // Start!
  bootstrap(false);
})();
