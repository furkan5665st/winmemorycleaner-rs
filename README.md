<div align="center">

<img src="assets/win-memory-cleaner.png" width="76" alt="Windows Memory Cleaner Logo" />

# Windows Memory Cleaner — Rust

**Native Rust rewrite of [WinMemoryCleaner](https://github.com/IgorMundstein/WinMemoryCleaner)**
8 memory areas · 30 languages · tray icon · global hotkey · CLI & service modes

![Rust](https://img.shields.io/badge/Rust-2024-000?logo=rust&logoColor=white)
![Platform](https://img.shields.io/badge/Windows-XP_%E2%86%92_11-0078D4?logo=windows)
![License](https://img.shields.io/badge/License-GPL--3.0-2ea44f)
![Size](https://img.shields.io/badge/Binary-7.7_MB-lightgrey)

<br />

<img src="docs/images/main-window.png" width="720" alt="Main Window (Dark Theme)" />

</div>

---

## Screenshots

| Dark Theme | Light Theme | Compact Mode |
| :---: | :---: | :---: |
| <img src="docs/images/main-window.png" width="320" alt="Main Window Dark" /> | <img src="docs/images/main-window-light.png" width="320" alt="Main Window Light" /> | <img src="docs/images/compact-mode.png" width="240" alt="Compact Mode" /> |

## What it does

Windows caches RAM aggressively — closed apps leave pages in the standby list, and running
processes hold working sets they never release. This tool calls the documented Win32/NT
memory APIs directly to reclaim that RAM on demand, without hacks or "RAM booster" snake oil.

Single portable `.exe`, no installer, no telemetry, requires Administrator (UAC manifest embedded).

## Memory areas

| Area | API | Min. Windows |
| :--- | :--- | :--- |
| Combined Page List | `NtSetSystemInformation(130)` | 8 / 2012 |
| Modified File Cache | `FSCTL_RESET_WRITE_ORDER`, `FlushFileBuffers` | XP / 2003 |
| Modified Page List | `NtSetSystemInformation(80, 3)` | Vista / 2008 |
| Registry Cache | `NtSetSystemInformation(155)` | 8.1 / 2012 |
| Standby List | `NtSetSystemInformation(80, 4)` | Vista / 2008 |
| Standby List (low priority) | `NtSetSystemInformation(80, 5)` | Vista / 2008 |
| System File Cache | `NtSetSystemInformation(21)` + `SetSystemFileCacheSize` | XP / 2003 |
| Working Set | `EmptyWorkingSet` per process, or `MemoryEmptyWorkingSets` | XP / 2003 |

Areas are auto-gated by the detected OS version (`RtlGetVersion`), matching upstream behaviour.

## Features

- **GUI** — `eframe`/`egui`, dark & light theme, compact mode, resizable window
- **30 languages** — embedded, switchable at runtime; drop `<Language>.json` next to the exe to override
- **Tray icon** — live 16×16 RAM-% badge, custom/transparent colours, warning & danger thresholds, rotating progress icon, balloon notifications, middle-click optimize
- **Global hotkey** — `CTRL/ALT/SHIFT` + `A–Z` / `F1–F12`, re-registered after sleep/resume
- **Automation** — interval (`0–168 h`) and low-memory (`< N %` free) triggers with 5-minute cooldown
- **Process exclusion list** — protects chosen processes from Working Set trimming
- **Settings** — `HKLM\SOFTWARE\WinMemoryCleaner` (compatible with the C# original)
- **Logging** — Windows Event Log, source `Windows Memory Cleaner`

## CLI & service

Flags are case-insensitive and take `/` or `-`.

```cmd
WinMemoryCleaner.exe                                  :: GUI (or focus running instance)
WinMemoryCleaner.exe /StandbyList /WorkingSet         :: silent optimize, print summary, exit
WinMemoryCleaner.exe /Reset                           :: reset settings (keeps language)
WinMemoryCleaner.exe /Install                         :: install + start Windows Service
WinMemoryCleaner.exe /Uninstall                       :: remove Windows Service
WinMemoryCleaner.exe /Service                         :: run as service
WinMemoryCleaner.exe /?                               :: help
```

## Build

```powershell
cargo test                              # unit tests (no UAC prompt)
cargo clippy --all-targets -- -D warnings
cargo build --release                   # → target\release\WinMemoryCleaner.exe
```

Requires Rust 2024 edition. MSVC or `x86_64-pc-windows-gnu` both work.
The `requireAdministrator` manifest is embedded in release builds only, so tests run unelevated.

## Project layout

```
src/main.rs          CLI parsing, service loop, entry point
src/gui.rs           eframe app: layout, monitor thread, optimization worker
src/memory_win32.rs  all Win32/NT FFI: memory, privileges, service, startup task
src/tray_hotkey.rs   hidden message window: tray icon, popup menu, global hotkey
src/settings.rs      registry persistence
src/i18n_theme.rs    localization + theme palettes
src/types.rs         shared types, constants, bitflags
```

## Credits & license

Original C# application by [Igor Mundstein](https://github.com/IgorMundstein/WinMemoryCleaner) —
this is an independent Rust reimplementation of the same documented Windows APIs.

**GPL-3.0** — see [LICENSE](LICENSE).