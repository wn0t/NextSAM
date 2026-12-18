# NextSAM — Suíte Moderna e Multiplataforma de Utilitários para Steam (Windows & Android)

🌐 **Idioma:** [English](./README-english.md) | **Português (Brasil)** · 🌍 **Site Oficial:** [wn0t.github.io/NextSAM](https://wn0t.github.io/NextSAM/)

Uma reescrita arquitetural completa em **Rust** e evolução visual/funcional inspirada no clássico **Steam Achievement Manager (SAM)** de [gibbed](https://github.com/gibbed/SteamAchievementManager). Alimentado por um **core compartilhado em Rust (`crates/core`)** de alta performance, o **NextSAM** roda nativamente tanto no **Windows (Desktop)** quanto no **Android (APK)** com consumo mínimo de memória e bateria — reunindo gerenciamento de conquistas (PC & Android), **Hour Booster 24/7 (até 32 jogos simultâneos, farm infinito e lista salva por conta)**, **farm inteligente de cartas**, **nome de jogo customizado (Non-Steam)**, **Sleep Timer**, **auto-pause/resume independente**, **controle de status (Online / Invisível / Offline)**, **multi-contas com avatar em cache**, **limpador de atividade recente em um clique** e **interface inspirada na Apple com dois temas (OLED Dark & Clean Light) e troca de idioma ao vivo (PT-BR / EN-US)**.

[![Site Oficial](https://img.shields.io/badge/site-wn0t.github.io%2FNextSAM-0A84FF?style=flat-square)](https://wn0t.github.io/NextSAM/)
[![Releases](https://img.shields.io/github/v/release/wn0t/NextSAM?style=flat-square&color=30D158&label=download)](../../releases)
![Licença](https://img.shields.io/badge/licen%C3%A7a-Zlib-0A84FF?style=flat-square)
![Feito em Rust](https://img.shields.io/badge/feito_em-Rust-DEA584?style=flat-square&logo=rust)
![Plataformas](https://img.shields.io/badge/plataformas-Windows%20%7C%20Android-18181B?style=flat-square)

---

## 📸 Capturas de Tela

### 🖥️ Desktop (Windows)

| Biblioteca & Gerenciador de Conquistas (SAM) | Farm Inteligente de Cartas (Status Invisível) |
| :---: | :---: |
| ![Desktop — Biblioteca e Conquistas](./screenshots/desktop-library.png) | ![Desktop — Farm de Cartas](./screenshots/desktop-cards.png) |

### 📱 Android (APK Nativo com Core Rust)

| Hour Booster 24/7, Histórico & Monitor | Gerenciador de Conquistas via Steam3 CM |
| :---: | :---: |
| <img src="./screenshots/android-hours.png" width="270" alt="Android — Hour Booster 24/7 e Histórico" /> | <img src="./screenshots/android-achievements.png" width="270" alt="Android — Gerenciador de Conquistas" /> |

---

## 🔥 Matriz de Paridade de Recursos (PC vs. Android APK)

Reconstruído do zero em **Rust** com um motor de protocolo compartilhado (`crates/core`), o **NextSAM** entrega paridade real entre Desktop e Android:

| Recurso | SAM Clássico | Desktop (Windows) | Android (APK) | Observação Técnica |
| :--- | :---: | :---: | :---: | :--- |
| **Gerenciador de Conquistas (SAM)** | ✅ | ✅ *(Desbloquear / Bloquear)* | ✅ *(Desbloquear / Bloquear)* | No Windows via Steamworks IPC; no Android direto via Steam3 CM WebSocket (`EMsg 818/819/5466/821` + Binary VDF). Conquistas `GS` (Game Server) permanecem somente leitura em ambos. |
| **Hour Booster (até 32 jogos + Farm Infinito)** | ❌ | ✅ | ✅ | Seleções salvas automaticamente por conta; farm infinito `∞` ao desligar o Modo Seguro; 1 pacote `CMsgClientGamesPlayed` no Android. |
| **Farm de Cartas (Auto Inteligente / Solo / `<2h`)** | ❌ | ✅ | ✅ | Mesmo motor em `crates/core` com detecção de drops via cookies derivados do CM. |
| **Auto-Pause & Auto-Resume (Independente)** | ❌ | ✅ | ✅ | Toggle independente do Modo Seguro; pausa ao detectar jogo real (`ClientPlayingSessionState` / `LoggedInElsewhere`) e retoma com *backoff* ao fechar. |
| **Nome de Jogo Customizado (Non-Steam)** | ❌ | ✅ | ✅ | Camuflagem de idle via `game_extra_info` + AppID customizado (`CRC32`) no pacote `CMsgClientGamesPlayed`. |
| **Sleep Timer (Parada Automática)** | ❌ | ✅ | ✅ | Presets de `1h`, `2h`, `4h`, `8h` ou minutos customizados com contagem regressiva na UI e na notificação do Android. |
| **Status Online / Invisível / Offline** | ❌ | ✅ | ✅ | Controle direto via `CMsgClientChangeStatus` (`EPersonaState`) no CM da Steam. |
| **Login QR Code + Credenciais / Steam Guard** | ❌ | ✅ | ✅ | Sessões persistidas + derivação nativa de cookies web via `Authentication.GenerateAccessTokenForApp#1`. |
| **Multi-Contas com Avatar & Nome em Cache** | ❌ | ✅ *(`loginusers.vdf`)* | ✅ *(Keystore AES-GCM)* | Troca rápida com 1 toque, avatares salvos localmente em cache (com fallback offline) e atalhos `.lnk` no Windows. |
| **Limpar Atividade Recente** | ❌ | ✅ | ✅ | Envia AppIDs `635240`, `635241`, `635242` por `4s` via `CMsgClientGamesPlayed`. |
| **Motor 24/7 em Segundo Plano & Histórico** | — | ✅ *(Histórico)* | ✅ *(24/7 Completo)* | `ForegroundService`, `WifiLock` + `PARTIAL_WAKE_LOCK`, watchdog CM, reconexão automática Wi-Fi ↔ 4G/5G, recuperação `START_STICKY` e histórico salvo a cada 60s. |
| **Temas (OLED Dark / Light) & Idioma (PT/EN)** | ❌ | ✅ | ✅ | Troca instantânea de tema e idioma (`PT-BR` / `EN-US`) sem reiniciar o app. |

---

## ✨ Principais Recursos

### 🦀 Arquitetura Compartilhada em Rust (`crates/core`)
* **Rápido e Ultraleve:** Escrito em Rust com rede assíncrona (`tokio`), comunicando-se direto com os servidores CM da Steam via Protobuf + WebSocket sem processos pesados.
* **Experiência Unificada:** O binário Windows e o APK Android compartilham o mesmo motor (`crates/core`) e a mesma UI responsiva com temas **OLED Dark** e **Clean Light**.

### ⏱️ Hour Booster 24/7 & Farm Infinito (Até 32 Jogos)
* **Lista Persistida por Conta:** Os AppIDs selecionados para o Hour Booster são salvos automaticamente por conta e restaurados ao reabrir o app ou reiniciar o serviço.
* **Farm Infinito (`∞`) vs. Modo Seguro:** Desative o Modo Seguro para farmar continuamente sem bloqueios de tempo, ou ative limites de sessão/diários quando quiser.
* **Auto-Pause & Auto-Resume Independente:** Ative ou desative a pausa automática quando você abrir um jogo real no PC — funcionando inclusive com o Modo Seguro desligado.
* **Nome de Jogo Customizado:** Exiba qualquer nome personalizado no seu perfil da Steam durante o idle usando o mecanismo nativo de jogo não-Steam (`game_extra_info`).
* **Sleep Timer:** Agende a parada automática do farm (`1h`, `2h`, `4h`, `8h` ou tempo customizado) com contagem regressiva ao vivo.
* **Histórico Persistente de Horas:** Checkpoints salvos em disco a cada `60s` mostram o total de horas farmadas no app (hoje, última sessão e acumulado total).

### 🃏 Farm Inteligente de Cartas *(Auto Inteligente / Solo / `<2h`)*
* **Estratégias Inteligentes:** Prioriza automaticamente jogos elegíveis com cartas restantes nos modos **Auto Inteligente**, **Solo** ou **limite `<2h`**.
* **Status Invisível / Online / Offline:** Escolha exatamente como aparecer para seus amigos enquanto farma cartas ou horas.

### 🏆 Gerenciador de Conquistas (Windows & Android)
* **No Windows:** Leitura e escrita completas via integração local com o Steamworks, com busca, filtros, raridade global e **Desbloquear Tudo / Aplicar**.
* **No Android:** Leitura e escrita completas diretamente pelo protocolo **Steam3 CM WebSocket** (`CMsgClientGetUserStats` / `CMsgClientStoreUserStats2` + parser Binary VDF em `crates/core/src/binary_vdf.rs`), com layout mobile dedicado em tela cheia (*Master → Detail*). Apenas conquistas protegidas por servidor (`GS`) são bloqueadas pela própria Valve (mesma regra do PC).

### 📱 Robustez 24/7 no Android
* **Reconexão Automática em Troca de Rede:** Monitora transições entre **Wi-Fi e 4G/5G** via `NetworkCallback`, faz sonda ativa do socket e reconecta com *backoff* exponencial reenviando automaticamente os jogos ativos.
* **Watchdog & Recuperação Automática:** Heartbeat CM a cada 24s, detecção de conexão morta (*dead-peer watchdog*), `WifiLock` + `PARTIAL_WAKE_LOCK`, `START_STICKY` com retomada automática de estado em caso de reinício pelo sistema e banner proativo para ignorar otimização de bateria.
* **Notificação Persistente Interativa:** Mostra jogos ativos, status da rede, cartas restantes, timer/sleep timer e botões rápidos de **Pausar**, **Continuar** e **Parar**.

### 🔄 Multi-Contas & Limpador de Atividade Recente
* **Windows:** Lê `loginusers.vdf`, alterna `AutoLoginUser` sem pedir senha e gera atalhos `.lnk` na Área de Trabalho (`NextSAM.exe --switch <Conta>`).
* **Android:** Cofre criptografado via **Android Keystore (AES-GCM)** com login por **QR Code** ou **Steam Guard**, avatares e nomes de perfil em cache local e troca em 1 toque.
* **Limpador de Atividade em 1 Clique:** Sobrescreve a vitrine *"Atividade recente"* em 4 segundos via AppIDs `635240`, `635241` e `635242`, sem alterar horas nem conquistas.

---

## 📦 Download e Compilação (Build)

### Binários Prontos para Uso (Recomendado)
Baixe os pacotes pré-compilados no [**Site Oficial**](https://wn0t.github.io/NextSAM/) ou na aba [**Releases**](../../releases):
* **Windows:** Baixe `NextSAM.Windows.zip`, extraia os arquivos, certifique-se de que o **Cliente Steam** esteja aberto e execute `NextSAM.exe`.
* **Android:** Baixe `NextSAM.apk`, instale no aparelho, faça login via **QR Code** ou **Steam Guard** e ative a exceção de otimização de bateria pelo banner no topo do app.

### Compilando a partir do Código-Fonte (Workspace Rust)

1. **Pré-requisitos:**
   * **Rust Toolchain** (`rustup`, `cargo` stable)
   * **Windows Desktop:** Windows 10/11 + MSVC Build Tools
   * **Android APK:** Android SDK, Android NDK, `cargo-ndk`, JDK 17+ e targets `aarch64-linux-android` + `armv7-linux-androideabi`

2. **Clonar o Repositório:**
   ```bash
   git clone https://github.com/wn0t/NextSAM.git
   cd NextSAM
   ```

3. **Compilar para Windows (Release):**
   ```bash
   cargo build --release -p nextsam-desktop
   ```

4. **Compilar Core Nativo e APK Android:**
   ```powershell
   # Pelo script automatizado no Windows (compila .so + assina APK Release)
   .\scripts\build-android.ps1
   ```
   Ou manualmente:
   ```bash
   cargo ndk -t arm64-v8a -t armeabi-v7a -o ./android/app/src/main/jniLibs build --release -p nextsam-android
   cd android
   ./gradlew assembleRelease
   ```

---

## 🙏 Créditos e Agradecimentos

* **Inspiração Original:** Inspirado no [**SteamAchievementManager**](https://github.com/gibbed/SteamAchievementManager) de **Rick ([@gibbed](https://github.com/gibbed))** e no [**UpdogFarmer**](https://github.com/LossyDragon/UpdogFarmer) de **[@LossyDragon](https://github.com/LossyDragon)**.
* **NextSAM (Reescrita em Rust & Versão Android):** Arquitetura compartilhada `crates/core`, protocolo Steam3 CM, UI/UX OLED Dark & Clean Light, Hour Booster 24/7, Card Farmer, Conquistas no Android e Multi-Contas desenvolvidos por **[@wn0t](https://github.com/wn0t)**.

## ⚠️ Aviso Legal

Este software é um utilitário independente de código aberto fornecido para fins educacionais e gerenciamento pessoal de conta. O **NextSAM** não é afiliado nem endossado pela Valve Corporation ou pela Steam. Use com responsabilidade e evite executar ferramentas de terceiros enquanto joga títulos protegidos por anti-cheat ativo (como VAC).
