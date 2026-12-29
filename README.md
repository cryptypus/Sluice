<div align="center">

<img src="docs/images/banner.png" alt="Sluice, noun, pronounced sloos. A gate that controls the flow of water through a channel." width="100%" />

<br />
<br />

<img src="docs/images/icon.svg" alt="Sluice icon" width="84" />

# Sluice

**A Windows firewall that shows which programs use your network and lets you decide, built in Rust.**

![Version](https://img.shields.io/badge/VERSION-1.0.0-f2a65a?style=for-the-badge&labelColor=2b313a)
![Platform](https://img.shields.io/badge/PLATFORM-WINDOWS%20X64-2563eb?style=for-the-badge&labelColor=2b313a)
[![License](https://img.shields.io/badge/LICENSE-MIT-64748b?style=for-the-badge&labelColor=2b313a)](LICENSE)

![Rust](https://img.shields.io/badge/Rust-2024-b7410e?style=flat-square&logo=rust&logoColor=white&labelColor=1c2026)
![Tauri](https://img.shields.io/badge/Tauri-2-24C8D8?style=flat-square&logo=tauri&logoColor=24C8D8&labelColor=1c2026)
![React](https://img.shields.io/badge/React-19-087ea4?style=flat-square&logo=react&logoColor=61DAFB&labelColor=1c2026)
![TypeScript](https://img.shields.io/badge/TypeScript-5-3178C6?style=flat-square&logo=typescript&logoColor=white&labelColor=1c2026)
![SQLite](https://img.shields.io/badge/SQLite-WAL-003B57?style=flat-square&logo=sqlite&logoColor=white&labelColor=1c2026)

[Install](#install) • [Screenshots](#screenshots) • [Features](#features) • [How it works](#how-it-works) • [Limits](#limits) • [Build](#build-from-source) • [Privacy](#privacy) • [Docs](#docs)

</div>

---

## Install

There is no download yet. [Build it from source](#build-from-source), then run `Sluice_1.0.0_x64-setup.exe` from the `dist` folder. It asks for administrator rights once, to install a Windows service. After that the app does not ask again.

The first start opens a short setup: how Sluice should protect the PC, which programs to block, and when. Until you finish it, nothing is blocked.

The file is not signed, so Windows may show a warning. Installing and updating earlier versions have worked on one PC. Uninstalling has not been tried yet.

---

## Screenshots

<p align="center">
  <img src="docs/images/overview.png" alt="Overview page with the live speed, totals and charts of the day" width="100%" />
</p>
<p align="center"><strong>Overview</strong>: the speed right now, and today, 7 or 30 days in charts</p>

<table>
  <tr>
    <td width="50%">
      <img src="docs/images/programs-dark.png" alt="Programs page with the details of a program" width="100%" />
      <p align="center"><strong>Programs</strong>: who connects, and the last 60 minutes of each. A blocked attempt is a marked gap in the line</p>
    </td>
    <td width="50%">
      <img src="docs/images/history.png" alt="Activity page with connections and blocked attempts" width="100%" />
      <p align="center"><strong>Activity</strong>: open connections, blocked attempts and history. A click on an hour shows only that hour</p>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="docs/images/builder.png" alt="Rule builder with a preview of what the rule covers" width="100%" />
      <p align="center"><strong>Rule builder</strong>: what a rule means, and what it would have covered</p>
    </td>
    <td width="50%">
      <img src="docs/images/programs-light.png" alt="Programs page in the light theme" width="100%" />
      <p align="center"><strong>Themes</strong>: dark, light and high contrast</p>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="docs/images/setup.png" alt="Setup, choosing programs to block" width="100%" />
      <p align="center"><strong>Setup</strong>: which programs to block, and when</p>
    </td>
    <td width="50%">
      <img src="docs/images/rules.png" alt="Rules page" width="100%" />
      <p align="center"><strong>Rules</strong>: all of them in one list, with undo</p>
    </td>
  </tr>
</table>

<p align="center">
  <img src="docs/images/popup.png" alt="Popup for a new program" width="384" />
</p>
<p align="center"><strong>Popup</strong>: blocked first, then you decide</p>

The pictures show the real app and service with made-up traffic. All addresses are reserved for examples.

---

## Features

| | |
| --- | --- |
| **Programs** | Allow, block or ask, separately for outgoing and incoming, on IPv4 and IPv6 |
| **Overview** | Live speed per program, connections, blocked attempts and data use as charts, the busiest programs and addresses, and new programs. Every chart is also a table |
| **Popups** | Allow once, for an hour or always. Closing the popup keeps blocking |
| **Rules** | For one, several or all programs. By place (internet, local network, addresses), ports, protocol, direction, any number of times, a data limit per day, week or month, and an end date. Or allow only this and block the rest |
| **Rule builder** | Says in one sentence what a rule does, and shows what it would have covered in the last 7 days before you save it. With undo, snapshots and a simulator that names the rule that decides |
| **Profiles and blocklists** | Rules and a mode per network, and lists of addresses from a file |
| **Activity** | Open connections, blocked attempts and history, with CSV and JSON export, and data use per program and day. Names of addresses if you switch them on |
| **Modes** | Off, block chosen programs, ask for new ones, or block everything except allowed |
| **Service** | Protects without the window open and before anyone signs in |
| **Command line** | The same control as the app, with JSON output |

---

## How it works

```mermaid
flowchart LR
    A["App, tray and<br/>command line"] <-- named pipe --> S[Sluice service]
    S --> D[("Rules and history")]
    S -- filters --> W[Windows Filtering Platform]
    P[Program] --> W
    W -- allowed --> N[Network]
    W -. blocked attempts .-> S
```

Only the service changes filters. If it stops, normal internet returns and the app says that protection is off.

---

## Limits

- There is no kernel driver, so a connection cannot be paused. After you allow a program, it has to try again.
- Windows Firewall still applies: Sluice cannot allow what Windows Firewall blocks.
- For a few seconds during boot, before the service runs, nothing is blocked.
- A renamed copy of a blocked program counts as a new program.
- A program with administrator rights can remove any firewall's filters.

More in the [threat model](docs/threat-model.md).

---

## Build from source

Built and tested on Windows 11 (x64) with Rust 1.101 (MSVC), Node 24 and the Visual Studio C++ build tools.

```powershell
git clone https://github.com/cryptypus/Sluice.git
cd Sluice
scripts\build.ps1
```

The installer is then in `dist`.

<details>
<summary><strong>Tests</strong></summary>

Build the interface once, then run the tests that need no special rights:

```powershell
cd app; npm ci; npm run build; npm run typecheck; npm run lint; npm test; cd ..
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

The real app can be tried with made-up traffic, without filters or administrator rights. Build with the feature `dev` and see `app/e2e/demo.mjs`.

Tests that add real filters need administrator rights. They only block small test programs, and a watchdog removes the filters after 60 seconds, whatever happens.

```powershell
cargo build --workspace
target\debug\filter-tests.exe run
scripts\service-tests.ps1 -Bin target\debug
```

If something goes wrong, `target\debug\sluice-rescue.exe --stop-service` removes every filter.

</details>

---

## Privacy

Sluice has no account or telemetry and makes no connections of its own. Rules and history stay on this PC.

## Docs

[Architecture](docs/architecture.md) · [Threat model](docs/threat-model.md) · [Troubleshooting](docs/troubleshooting.md)

## License

[MIT](LICENSE). IBM Plex is under the SIL Open Font License, Lucide under the ISC License.
