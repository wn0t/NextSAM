# SAM Manager — Next-Gen Steam Utility Suite

A modern, full-featured evolution of the classic **Steam Achievement Manager**, built in **C# (.NET)** on top of **Steamworks.NET**. While preserving reliable achievement management, **SAM Manager** goes far beyond the original tool by introducing **automated background hour farming with safety guardrails**, a **one-click Recent Activity Cleaner**, and a **redesigned dark-mode desktop UI**.

![License](https://img.shields.io/badge/license-MIT-84cc16?style=flat-square)
![Platform](https://img.shields.io/badge/platform-Windows-18181b?style=flat-square)
![Steamworks](https://img.shields.io/badge/API-Steamworks.NET-18181b?style=flat-square)

---

## 🔥 What Makes It Different from Classic SAM?

Standard *Steam Achievement Manager* only handles unlocking/locking achievements and stats through an outdated WinForms interface. **SAM Manager** turns that foundation into an all-in-one profile & library utility:

| Feature | Classic SAM | SAM Manager |
| :--- | :---: | :---: |
| **Achievement Unlock / Lock & Bulk Actions** | ✅ | ✅ |
| **Modern Dark UI with Library Search & Sorting** | ❌ | ✅ |
| **Background Hour Booster (Idler) with Session & Daily Caps** | ❌ | ✅ |
| **Safe Mode (Auto-Pause When Real Game Launches)** | ❌ | ✅ |
| **One-Click Recent Activity Cleaner (Multi-Process Orchestrator)** | ❌ | ✅ |
| **Automatic Steam Account & Install Path Detection** | ❌ | ✅ |

---

## ✨ Key Features

### 🧹 Recent Activity Cleaner *(Exclusive)*
* **Wipe Profile Showcase Traces:** Clears the 3 games displayed under the *"Recent Activity"* section on your public Steam profile without affecting your total playtime, unlocked achievements, or account standing.
* **Multi-Process Orchestration:** Simultaneously spawns three isolated hidden sessions (`AppIDs 635240, 635241, 635242`) via `Steamworks.NET` to overwrite your recent session history and cleanly shuts them down seconds later.

### ⏱️ Smart Hour Booster / Idler *(Exclusive)*
* **Zero-Overhead Playtime Farming:** Idle any game in your library in the background without keeping the actual game running or even installed.
* **Session & Daily Limits:** Configure custom session targets (e.g., `2 hours`) and maximum daily caps (e.g., `8 hours`) with a live session timer.
* **Safe Mode Protection:** Automatically detects if you launch the real game on Steam and pauses the background idler immediately to prevent session conflicts.

### 🏆 Modern Achievement Manager
* **Granular Control:** Browse every achievement for a selected `AppID` alongside its description and global unlock rarity percentage.
* **Individual or Bulk Toggling:** Toggle achievements one by one using quick switches or click **Unlock All** and commit changes cleanly with **Apply Changes**.

### 📚 Library Browser & Live Sync
* **Automatic Detection:** Automatically detects your active Steam profile and local Steam installation directory (`C:\Program Files (x86)\Steam`).
* **Fast Filtering & Sorting:** Search your entire library instantly or sort by recently played titles with real-time playtime and completion metrics.

---

## 📸 Screenshots

| Library & Achievements | Hour Booster (Idler) |
| :---: | :---: |
| ![Library and Achievements](./docs/screenshots/library.png) | ![Hour Booster](./docs/screenshots/hour-booster.png) |

| Recent Activity Cleaner | Preferences & Safe Mode |
| :---: | :---: |
| ![Recent Activity Cleaner](./docs/screenshots/clear-activity.png) | ![Preferences](./docs/screenshots/preferences.png) |

---

## 🚀 Getting Started

### Prerequisites
* **Windows 10 / 11**
* **Steam Client** running and logged into your account
* **.NET Runtime** matching the project's target framework

### Installation & Usage
1. Download the latest release from the [**Releases**](../../releases) tab or clone the repository:
   ```bash
   git clone [https://github.com/wn0t/SAM-Manager.git](https://github.com/wn0t/SAM-Manager.git)
  dotnet build -c Release
