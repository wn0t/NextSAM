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

### ⏱️ Smart
