# NextSAM — Modern Cross-Platform Steam Utility Suite (Windows & Android)

🌐 **Language:** **English** | [Português (Brasil)](./README.md) · 🌍 **Official Website:** [wn0t.github.io/NextSAM](https://wn0t.github.io/NextSAM/)

A complete architectural rewrite in **Rust** and visual/functional evolution inspired by the classic **Steam Achievement Manager (SAM)** by [gibbed](https://github.com/gibbed/SteamAchievementManager). Powered by a high-performance **shared Rust core (`crates/core`)**, **NextSAM** runs natively on both **Windows (Desktop)** and **Android (APK)** with minimal memory and battery overhead — combining full achievement management (PC & Android), a **24/7 multi-game Hour Booster (up to 32 simultaneous titles, infinite mode & per-account saved lists)**, a **smart Trading Card Farmer**, **Custom Non-Steam Game camouflage**, **Sleep Timer**, **independent Auto-Pause & Auto-Resume**, **Persona Status control (Online / Invisible / Offline)**, **Multi-Account switching with cached avatars**, a **one-click Recent Activity Cleaner**, and an **Apple-inspired dual-theme UI (OLED Dark & Clean Light) with live PT-BR / EN-US language switching**.

[![Website](https://img.shields.io/badge/website-wn0t.github.io%2FNextSAM-0A84FF?style=flat-square)](https://wn0t.github.io/NextSAM/)
[![Releases](https://img.shields.io/github/v/release/wn0t/NextSAM?style=flat-square&color=30D158&label=download)](../../releases)
![License](https://img.shields.io/badge/license-Zlib-0A84FF?style=flat-square)
![Written in Rust](https://img.shields.io/badge/written_in-Rust-DEA584?style=flat-square&logo=rust)
![Platforms](https://img.shields.io/badge/platforms-Windows%20%7C%20Android-18181B?style=flat-square)

---

## 📸 Screenshots

### 🖥️ Desktop (Windows)

| Library & Achievement Manager (SAM) | Smart Trading Card Farmer (Invisible Mode) |
| :---: | :---: |
| ![Desktop — Library & Achievements](./screenshots/desktop-library.png) | ![Desktop — Card Farmer](./screenshots/desktop-cards.png) |

### 📱 Android (Native APK Powered by Rust Core)

| 24/7 Hour Booster, History & Monitor | Achievement Manager via Steam3 CM |
| :---: | :---: |
| <img src="./screenshots/android-hours.png" width="270" alt="Android — 24/7 Hour Booster and History" /> | <img src="./screenshots/android-achievements.png" width="270" alt="Android — Achievement Manager" /> |

---

## 🔥 Feature Parity Matrix (Windows vs. Android APK)

Rebuilt from the ground up in **Rust** with a shared protocol engine (`crates/core`), **NextSAM** delivers true cross-platform parity between Desktop and Android:

| Feature | Classic SAM | Desktop (Windows) | Android (APK) | Technical Notes |
| :--- | :---: | :---: | :---: | :--- |
| **Achievement Manager (SAM)** | ✅ | ✅ *(Unlock / Lock)* | ✅ *(Unlock / Lock)* | Local Steamworks IPC on Windows; direct Steam3 CM WebSocket (`EMsg 818/819/5466/821` + Binary VDF parser) on Android. Valve Game Server (`GS`) protected achievements remain read-only on both platforms. |
| **Hour Booster (Up to 32 Games + Infinite Mode)** | ❌ | ✅ | ✅ | Selections persisted per account; infinite `∞` idling when Safe Mode is disabled; single `CMsgClientGamesPlayed` packet on Android. |
| **Card Farmer (Smart Auto / Solo / `<2h`)** | ❌ | ✅ | ✅ | Shared `crates/core` engine with CM-derived web cookies for reliable badge/drop detection. |
| **Auto-Pause & Auto-Resume (Independent)** | ❌ | ✅ | ✅ | Independent of Safe Mode; pauses on `ClientPlayingSessionState` / `LoggedInElsewhere` and resumes with safe backoff once you stop playing. |
| **Custom Non-Steam Game Name** | ❌ | ✅ | ✅ | Displays any custom game title on your Steam profile via `game_extra_info` + `CRC32` custom game ID in `CMsgClientGamesPlayed`. |
| **Sleep Timer (Auto-Stop)** | ❌ | ✅ | ✅ | Presets (`1h`, `2h`, `4h`, `8h`) or custom minutes with live countdown in the UI and Android notification. |
| **Persona Status (Online / Invisible / Offline)** | ❌ | ✅ | ✅ | Direct `CMsgClientChangeStatus` (`EPersonaState`) over Steam CM. |
| **QR Code + Credentials / Steam Guard Login** | ❌ | ✅ | ✅ | Persistent refresh tokens + native web cookie derivation via `Authentication.GenerateAccessTokenForApp#1`. |
| **Multi-Account Switcher + Cached Avatars** | ❌ | ✅ *(`loginusers.vdf`)* | ✅ *(Keystore AES-GCM)* | One-tap switching, locally cached Steam avatars & persona names (with offline fallback), and Windows `.lnk` shortcuts. |
| **One-Click Recent Activity Cleaner** | ❌ | ✅ | ✅ | Sends AppIDs `635240`, `635241`, `635242` for `4s` via `CMsgClientGamesPlayed`. |
| **24/7 Background Resilience & Hours History** | — | ✅ *(History)* | ✅ *(Full 24/7)* | `ForegroundService`, `WifiLock` + `PARTIAL_WAKE_LOCK`, CM dead-peer watchdog, Wi-Fi ↔ 4G/5G active reconnect, `START_STICKY` state recovery & 60s disk checkpoints. |
| **Dual Themes (OLED Dark / Light) & PT/EN UI** | ❌ | ✅ | ✅ | Instant live switching for both theme and language (`EN-US` / `PT-BR`). |

---

## ✨ Key Features

### 🦀 Shared Rust Core Architecture (`crates/core`)
* **Blazing Fast & Ultra-Light:** Written in Rust with async networking (`tokio`), talking directly to Steam CM servers over Protobuf + WebSocket without spawning heavy child processes.
* **Unified Cross-Platform Design:** Both the Windows desktop executable and the Android APK share the same core logic and sleek **OLED Dark / Clean Light** interface.

### ⏱️ 24/7 Hour Booster & Infinite Farm (Up to 32 Games)
* **Per-Account Saved Selection:** Selected Hour Booster AppIDs are automatically saved per Steam account and restored whenever the app or background service restarts.
* **Infinite Farm (`∞`) vs. Safe Mode:** Turn off Safe Mode for continuous, unrestricted idling, or enable session/daily caps whenever you want guardrails.
* **Independent Auto-Pause & Auto-Resume:** Toggle automatic pause/resume when launching a real game on PC — even while Safe Mode is disabled.
* **Custom Game Camouflage:** Show any custom title on your Steam profile during idle using Steam's native non-Steam game mechanism (`game_extra_info`).
* **Sleep Timer:** Schedule automatic stop after `1h`, `2h`, `4h`, `8h`, or a custom duration with a live countdown.
* **Persistent Farmed Hours History:** 60-second disk checkpoints track total lifetime hours farmed in the app, today's hours, and your last session.

### 🃏 Smart Trading Card Farmer *(Smart Auto / Solo / `<2h`)*
* **Flexible Drop Strategies:** Automatically prioritizes eligible games with remaining card drops using **Smart Auto**, **Solo**, or **`<2h` threshold** modes.
* **Stealth Persona Status:** Farm cards or hours while appearing **Invisible**, **Online**, or **Offline**.

### 🏆 Achievement Manager (Windows & Android)
* **On Windows:** Full read/write via local Steamworks IPC with instant search, rarity filters, individual toggles, and **Unlock All / Apply Changes**.
* **On Android:** Full read/write directly over the **Steam3 CM WebSocket** (`CMsgClientGetUserStats` / `CMsgClientStoreUserStats2` + Binary VDF schema parser in `crates/core/src/binary_vdf.rs`), featuring a spacious full-screen *Master → Detail* mobile layout. Only Valve server-protected (`GS`) achievements remain read-only (same as PC).

### 📱 Rock-Solid 24/7 Android Background Service
* **Seamless Network Handoff:** Monitors **Wi-Fi ↔ 4G/5G** transitions via `NetworkCallback`, actively probes the socket, and auto-reconnects with exponential backoff — re-sending active games automatically.
* **Watchdog & Crash Recovery:** 24s CM heartbeats, dead-peer watchdog, `WifiLock` + `PARTIAL_WAKE_LOCK`, `START_STICKY` automatic farm state recovery if Android restarts the process, and a proactive battery optimization exemption banner.
* **Interactive Persistent Notification:** Shows active games, network status, remaining drops, session/sleep timers, and quick **Pause**, **Resume**, and **Stop** actions.

### 🔄 Multi-Account Switcher & Recent Activity Cleaner
* **Windows:** Reads `loginusers.vdf`, switches `AutoLoginUser` without password prompts, and creates custom `.lnk` Desktop shortcuts (`NextSAM.exe --switch <AccountName>`).
* **Android:** Encrypted **Android Keystore (AES-GCM)** token vault with **QR Code** or **Steam Guard** sign-in, cached Steam avatars/names, and one-tap switching.
* **One-Click Activity Cleaner:** Clears the *"Recent Activity"* showcase on your profile in 4 seconds via AppIDs `635240`, `635241`, and `635242`, leaving total playtime and achievements untouched.

---

## 📦 Download & Building from Source

### Ready-to-Use Binaries (Recommended)
Download pre-built binaries from the [**Official Website**](https://wn0t.github.io/NextSAM/) or the [**Releases**](../../releases) page:
* **Windows:** Download `NextSAM.Windows.zip`, extract it, ensure the **Steam Client** is running, and launch `NextSAM.exe`.
* **Android:** Download `NextSAM.apk`, install it on your device, sign in via **QR Code** or **Steam Guard**, and enable battery optimization exemption from the top banner.

### Building from Source (Rust Workspace)

1. **Prerequisites:**
   * **Rust Toolchain** (`rustup`, `cargo` stable)
   * **Windows Desktop:** Windows 10/11 + MSVC Build Tools
   * **Android APK:** Android SDK, Android NDK, `cargo-ndk`, JDK 17+, and Rust targets `aarch64-linux-android` + `armv7-linux-androideabi`

2. **Clone the Repository:**
   ```bash
   git clone https://github.com/wn0t/NextSAM.git
   cd NextSAM
   ```

3. **Build for Windows (Release):**
   ```bash
   cargo build --release -p nextsam-desktop
   ```

4. **Build Android Native Core & APK:**
   ```powershell
   # Automated build script on Windows (builds .so libs + signed Release APK)
   .\scripts\build-android.ps1
   ```
   Or manually:
   ```bash
   cargo ndk -t arm64-v8a -t armeabi-v7a -o ./android/app/src/main/jniLibs build --release -p nextsam-android
   cd android
   ./gradlew assembleRelease
   ```

---

## 🙏 Credits & Acknowledgments

* **Original Inspiration:** Inspired by [**SteamAchievementManager**](https://github.com/gibbed/SteamAchievementManager) by **Rick ([@gibbed](https://github.com/gibbed))** and [**UpdogFarmer**](https://github.com/LossyDragon/UpdogFarmer) by **[@LossyDragon](https://github.com/LossyDragon)**.
* **NextSAM (Rust Rewrite & Android Port):** Shared `crates/core` engine, Steam3 CM protocol implementation, OLED Dark & Clean Light UI/UX, 24/7 Hour Booster, Card Farmer, Android Achievements, and Multi-Account Switcher developed by **[@wn0t](https://github.com/wn0t)**.

## ⚠️ Disclaimer

This software is an independent open-source utility provided for educational and personal account-management purposes. **NextSAM** is not affiliated with or endorsed by Valve Corporation or Steam. Use responsibly and avoid running third-party Steam tools while playing games protected by active anti-cheat systems (such as VAC).
