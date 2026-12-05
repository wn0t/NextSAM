# NextSAM — Modern All-in-One Steam Utility Suite

🌐 **Language:** **English** | [Português (Brasil)](./README.pt-BR.md)

A next-generation fork and complete visual/functional evolution of the classic **Steam Achievement Manager (SAM)** by [gibbed](https://github.com/gibbed/SteamAchievementManager). Built in **C# (.NET)** on top of `NextSAM.API` / Steamworks, **NextSAM** combines achievement management with a **multi-game background hour booster (up to 32 titles)**, a **fast Steam Account Switcher with custom desktop shortcuts**, a **one-click Recent Activity Cleaner**, and an **Apple-inspired dual-theme UI (OLED Dark & Clean Light)**.

![License](https://img.shields.io/badge/license-Zlib-0A84FF?style=flat-square)
![Platform](https://img.shields.io/badge/platform-Windows-18181B?style=flat-square)
![Fork](https://img.shields.io/badge/fork_of-gibbed%2FSteamAchievementManager-18181B?style=flat-square)

---

## 🔥 NextSAM vs. Classic Steam Achievement Manager

While the original *Steam Achievement Manager* focuses solely on unlocking/locking achievements and stats through a legacy WinForms interface, **NextSAM** expands the original codebase (`NextSAM.API`, `NextSAM.Game`, `NextSAM.Picker`) into a complete desktop utility suite:

| Feature | Classic SAM | NextSAM |
| :--- | :---: | :---: |
| **Achievement Unlock / Lock & Bulk Actions** | ✅ | ✅ |
| **Modern UI (OLED Dark & Clean Light Themes)** | ❌ | ✅ |
| **Multi-Game Hour Booster (Up to 32 Simultaneous Games)** | ❌ | ✅ |
| **Session Targets, Daily Caps & Safe Mode Auto-Pause** | ❌ | ✅ |
| **Fast Steam Account Switcher (Passwordless Local Switching)** | ❌ | ✅ |
| **Custom Avatar Desktop Shortcuts (`.lnk` + CLI `--switch`)** | ❌ | ✅ |
| **One-Click Recent Activity Cleaner (Multi-Process Orchestrator)** | ❌ | ✅ |
| **Automatic Steam Account & Install Path Detection** | ❌ | ✅ |

---

## ✨ Key Features

### 🔄 Fast Account Switcher & Desktop Shortcuts *(New)*
* **Instant Account Switching:** Reads local accounts from `loginusers.vdf`, updates the Windows Registry (`AutoLoginUser`), and restarts Steam seamlessly without requiring password re-entry or Steam Guard codes for saved sessions.
* **Custom Avatar Desktop Shortcuts:** Generates a `.lnk` shortcut directly on your Desktop using each account's cached Steam avatar converted to `.ico`, letting you switch accounts in one click via headless CLI (`NextSAM.exe --switch <AccountName>`).

### ⏱️ Multi-Game Smart Hour Booster (Up to 32 Games)
* **Parallel Idling:** Select up to **32 games** from your library to idle simultaneously in the background with near-zero system overhead—no need to launch or even install the games.
* **Session & Daily Guardrails:** Set custom session goals (e.g., `2 hours`) and maximum daily limits (e.g., `8 hours`) tracked by a live session timer.
* **Safe Mode Protection:** Automatically detects when you launch a real game on Steam and pauses background farming immediately to prevent session conflicts.

### 🧹 One-Click Recent Activity Cleaner
* **Clean Profile Showcase:** Removes the 3 titles displayed under the *"Recent Activity"* section on your public Steam profile without altering total playtime, unlocked achievements, or account standing.
* **Multi-Process Orchestration:** Spawns three isolated hidden sessions (`AppIDs 635240, 635241, 635242`) simultaneously to overwrite recent session history and cleanly terminates them seconds later.

### 🎨 Dual Theme System (OLED Dark & Clean Light)
* **True OLED Black (`#000000`):** Designed for high-contrast, low-glare desktop setups with subtle hairline borders and Apple-inspired typography.
* **Clean Light (`#F5F5F7`):** Crisp macOS-style light mode toggleable anytime directly from the sidebar footer.

### 🏆 Modern Achievement Manager & Library Sync
* **Granular & Bulk Controls:** Browse achievements with descriptions and global unlock rarity percentages, toggle individual switches, or use **Unlock All** + **Apply Changes**.
* **Auto-Detection & Live Search:** Automatically detects your active Steam profile and installation path (`C:\Program Files (x86)\Steam`), with instant library filtering and sorting.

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

* **Original Project:** This repository is a fork of [**SteamAchievementManager**](https://github.com/gibbed/SteamAchievementManager) created by **Rick ([@gibbed](https://github.com/gibbed))**. All core Steamworks interop foundations (`NextSAM.API`, originally `SAM.API`) owe their existence to his pioneering reverse-engineering work.
* **NextSAM:** UI/UX redesign, multi-game hour booster, recent activity cleaner, and account switcher developed by **[@wn0t](https://github.com/wn0t)**.

---

## ⚠️ Disclaimer

This software is an independent open-source utility provided for educational and personal account-management purposes. **NextSAM** is not affiliated with or endorsed by Valve Corporation or Steam. Use responsibly and avoid running third-party Steamworks tools while playing games protected by active anti-cheat systems (such as VAC).

---

## 📦 Download & Building from Source

### Ready-to-Use Binary (Recommended)
If you don't want to compile the project manually, pre-built `.zip` packages are available directly on the [**Releases**](../../releases) page:
1. Go to [**Releases**](../../releases) and download the latest `NextSAM-vX.X.X.zip` archive.
2. Extract all files into a dedicated folder (keep `NextSAM.API.dll` and all dependencies together).
3. Make sure the **Steam Client** is running and logged in, then launch `NextSAM.exe`.

### Building from Source
To compile **NextSAM** yourself on Windows:

1. **Prerequisites:**
   * **Windows 10 / 11**
   * **.NET SDK / Visual Studio 2022** (with `.NET desktop development` workload installed)
   * **Git**

2. **Clone and Build via CLI:**
   ```bash
   git clone [https://github.com/wn0t/NextSAM.git](https://github.com/wn0t/NextSAM.git)
   cd NextSAM
   dotnet restore NextSAM.sln
   dotnet build NextSAM.sln -c Release
