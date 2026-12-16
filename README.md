# NextSAM — Modern Cross-Platform Steam Utility Suite (Windows & Android)

🌐 **Language:** **English** | [Português (Brasil)](./README.pt-BR.md)

A complete architectural rewrite in **Rust** and visual/functional evolution inspired by the classic **Steam Achievement Manager (SAM)** by [gibbed](https://github.com/gibbed/SteamAchievementManager). Powered by a high-performance **shared Rust core (`crates/core`)**, **NextSAM** runs natively on both **Windows (Desktop)** and **Android (APK)** with near-zero memory and battery overhead, combining achievement management, a **multi-game background hour booster (up to 32 titles)**, a **smart Trading Card Farmer**, **Persona Status control (Online / Invisible / Offline)**, a **fast Steam Account Switcher**, a **one-click Recent Activity Cleaner**, and an **Apple-inspired dual-theme UI (OLED Dark & Clean Light)**.

![License](https://img.shields.io/badge/license-Zlib-0A84FF?style=flat-square)
![Written in Rust](https://img.shields.io/badge/written_in-Rust-DEA584?style=flat-square&logo=rust)
![Platforms](https://img.shields.io/badge/platforms-Windows%20%7C%20Android-18181B?style=flat-square)
![Inspired By](https://img.shields.io/badge/inspired_by-gibbed%2FSAM%20%26%20UpdogFarmer-18181B?style=flat-square)

---

## 🔥 Feature Parity Matrix (Windows vs. Android APK)

Rebuilt from the ground up in **Rust** with a shared protocol engine (`crates/core`), **NextSAM** brings desktop-grade features to mobile while respecting platform boundaries:

| Feature | Classic SAM | Desktop (Windows) | Android (APK) | Technical Notes |
| :--- | :---: | :---: | :---: | :--- |
| **Card Farmer (Smart Auto / Solo / `<2h`)** | ❌ | ✅ | ✅ | Shared `crates/core` engine; uses `CMsgClientGamesPlayed` over CM WebSocket on Android |
| **Hour Booster (Up to 32 Simultaneous Games)** | ❌ | ✅ | ✅ | Single `CMsgClientGamesPlayed` packet on Android (zero child processes, minimal battery drain) |
| **Persona Status (Online / Invisible / Offline)** | ❌ | ✅ | ✅ | Direct `CMsgClientChangeStatus` (`EPersonaState`) over Steam CM on Android |
| **Safe Mode (Auto-Pause on Remote Play)** | ❌ | ✅ | ✅ | Listens to `ClientPlayingSessionState` / `LoggedInElsewhere` with exponential backoff resume |
| **QR Code + Credentials / Steam Guard Login** | ❌ | ✅ | ✅ | Supports username/password + Steam Guard and QR Code scanning |
| **Fast Account Switcher (Multi-Account)** | ❌ | ✅ *(`loginusers.vdf`)* | ✅ *(Keystore AES-GCM)* | Encrypted session/refresh tokens saved locally on Android for one-tap switching |
| **Achievement Manager (SAM)** | ✅ | ✅ *(Unlock / Lock)* | 👁️ *Read-Only / Hidden* | Achievement writes require local `steamclient.dll` on Windows (Valve blocks Web API writes) |
| **One-Click Recent Activity Cleaner** | ❌ | ✅ | ✅ | Sends AppIDs `635240`, `635241`, `635242` for `4s` via `CMsgClientGamesPlayed` |
| **Background Execution (`ForegroundService`)** | — | — | ✅ | `specialUse` service with `WakeLock`, battery exemption prompt & live notification controls |

---

## ✨ Key Features

### 🦀 Shared Rust Core Architecture (`crates/core`)
* **Blazing Fast & Ultra-Light:** Built completely in Rust with async networking (`tokio`), sending lightweight Steam CM protobuf packets instead of spawning heavy background processes.
* **Unified Experience:** Both the Windows desktop executable and the Android APK share the same core logic and sleek **OLED Dark / Clean Light** interface design.

### ⏱️ Multi-Game Smart Hour Booster (Up to 32 Games)
* **Parallel Idling:** Select up to **32 games** from your library to idle simultaneously in the background—no need to install or launch games on PC, and runs via a single `CMsgClientGamesPlayed` packet on Android.
* **Session & Daily Guardrails:** Set custom session goals (e.g., `2 hours`) and maximum daily limits (e.g., `8 hours`) tracked by a live session timer.
* **Safe Mode Protection:** Monitors `ClientPlayingSessionState` / `LoggedInElsewhere` to pause idling immediately when you play on another device, resuming automatically with smart backoff once you finish.

### 🃏 Smart Trading Card Farmer *(Smart Auto / Solo / `<2h`)*
* **Flexible Farming Modes:** Automatically prioritizes games with remaining card drops using **Smart Auto**, **Solo**, or **`<2h` threshold** strategies.
* **Persona Status Control:** Switch your Steam presence between **Online**, **Invisible**, or **Offline** (`CMsgClientChangeStatus`) directly from the app while farming.

### 🧹 One-Click Recent Activity Cleaner *(Windows & Android)*
* **Clean Profile Showcase:** Removes the 3 titles displayed under the *"Recent Activity"* section on your public Steam profile without altering total playtime, unlocked achievements, or account standing.
* **4-Second AppID Overwrite:** Temporarily idles placeholder AppIDs (`635240`, `635241`, `635242`) for 4 seconds via `CMsgClientGamesPlayed` to clear the showcase cleanly.

### 🔄 Fast Account Switcher & Secure Token Vault
* **On Windows:** Reads local accounts from `loginusers.vdf`, updates the Windows Registry (`AutoLoginUser`), restarts Steam seamlessly without password prompts, and creates custom `.lnk` Desktop shortcuts with each account's avatar (`NextSAM.exe --switch <AccountName>`).
* **On Android:** Stores multiple session/refresh tokens encrypted with **Android Keystore (AES-GCM)**, allowing instant one-tap account switching and login via **QR Code** or **Steam Guard**.

### 🏆 Achievement Manager & Library Sync
* **Windows Full Read/Write:** Browse achievements with global unlock rarity percentages, toggle individual switches, or use **Unlock All** + **Apply Changes** via local Steamworks IPC.
* **Android Clean UX:** Because Valve restricts achievement modifications to local `steamclient.dll` sessions on desktop, the Android app gracefully hides the achievement editor to keep the interface clean and honest.

### 📱 Android Background Service & Controls
* **Uninterrupted Idling:** Runs as an Android `specialUse` `ForegroundService` backed by a `WakeLock` and battery optimization exemption request.
* **Interactive Notification:** Displays active games, remaining card drops, and live session timer with quick **Pause / Stop** action buttons right from the notification shade.

### 🎨 Dual Theme System (OLED Dark & Clean Light)
* **True OLED Black (`#000000`):** Designed for high-contrast, low-glare desktop and mobile AMOLED screens with subtle hairline borders and Apple-inspired typography.
* **Clean Light (`#F5F5F7`):** Crisp macOS/iOS-style light mode toggleable anytime directly from the app.

---

## 📸 Screenshots

| Library & Multi-Game Idler | Account Switcher & Shortcuts |
| :---: | :---: |
| ![Library and Idler](./screenshots/library.png) | ![Account Switcher](./screenshots/accounts.png) |

| Recent Activity Cleaner | OLED Dark / Clean Light Themes |
| :---: | :---: |
| ![Recent Activity Cleaner](./screenshots/clear-activity.png) | ![Themes and Preferences](./screenshots/preferences.png) |

---

## 🙏 Credits & Acknowledgments

* **Original Inspiration:** Inspired by [**SteamAchievementManager**](https://github.com/gibbed/SteamAchievementManager) by **Rick ([@gibbed](https://github.com/gibbed))** for desktop achievement management, and [**UpdogFarmer**](https://github.com/LossyDragon/UpdogFarmer) by **[@LossyDragon](https://github.com/LossyDragon)** for Android background card/hour farming concepts.
* **NextSAM (Rust Rewrite & Mobile Port):** Complete Rust architecture, shared `crates/core` engine, UI/UX redesign, multi-game hour booster, recent activity cleaner, and multi-account switcher developed by **[@wn0t](https://github.com/wn0t)**.

---

## ⚠️ Disclaimer

This software is an independent open-source utility provided for educational and personal account-management purposes. **NextSAM** is not affiliated with or endorsed by Valve Corporation or Steam. Use responsibly and avoid running third-party Steam tools while playing games protected by active anti-cheat systems (such as VAC).

---

## 📦 Download & Building from Source

### Ready-to-Use Binaries (Recommended)
Pre-built packages for both **Windows (`.zip` / `.exe`)** and **Android (`.apk`)** are available directly on the [**Releases**](../../releases) page:
1. Go to [**Releases**](../../releases) and download the latest release for your platform:
   * **Windows:** Download `NextSAM-windows-x64.zip`, extract it, ensure the **Steam Client** is running, and launch `NextSAM.exe`.
   * **Android:** Download `NextSAM-android.apk`, install it on your device, sign in via **QR Code** or **Steam Guard**, and grant battery optimization exemption for uninterrupted background farming.

### Building from Source (Rust Workspace)

1. **Prerequisites:**
   * **Rust Toolchain** (`rustup`, `cargo` stable)
   * **For Windows Desktop:** Windows 10/11 + MSVC Build Tools
   * **For Android APK:** Android SDK, Android NDK, `cargo-ndk`, and Android Rust targets (`aarch64-linux-android`, `armv7-linux-androideabi`)

2. **Clone the Repository:**
   ```bash
   git clone https://github.com/wn0t/NextSAM.git
   cd NextSAM
   ```

3. **Build for Windows (Release):**
   ```bash
   cargo build --release
   ```

4. **Build Android Native Core & APK:**
   ```bash
   # Compile the shared Rust core for Android architectures
   cargo ndk -t arm64-v8a -t armeabi-v7a -o ./android/app/src/main/jniLibs build --release

   # Build the Android APK via Gradle
   cd android
   ./gradlew assembleRelease
   ```