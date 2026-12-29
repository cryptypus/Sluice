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

Download from [Releases](https://github.com/cryptypus/Sluice/releases/latest) and run. Needs administrator rights once.

| File | Use |
| --- | --- |
| `Sluice_x64-setup.exe` | Installer, for every user of the PC |
| `SHA256SUMS.txt` | Checksum of the installer |

<details>
<summary><strong>Verify the download</strong></summary>

```powershell
Get-FileHash .\Sluice_x64-setup.exe -Algorithm SHA256
```

Compare the result with `SHA256SUMS.txt`.

</details>

The installer is not signed, so Windows may show a warning.

---

## Screenshots

<p align="center">
  <img src="docs/images/overview.png" alt="Overview page with the live speed, totals and charts of the day" width="100%" />
</p>
<p align="center"><strong>Overview</strong></p>

<table>
  <tr>
    <td width="50%">
      <img src="docs/images/programs-dark.png" alt="Programs page with the details of a program" width="100%" />
      <p align="center"><strong>Programs</strong></p>
    </td>
    <td width="50%">
      <img src="docs/images/history.png" alt="Activity page with connections and blocked attempts" width="100%" />
      <p align="center"><strong>Activity</strong></p>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="docs/images/builder.png" alt="Rule builder with a preview of what the rule covers" width="100%" />
      <p align="center"><strong>Rule builder</strong></p>
    </td>
    <td width="50%">
      <img src="docs/images/programs-light.png" alt="Programs page in the light theme" width="100%" />
      <p align="center"><strong>Themes</strong></p>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="docs/images/setup.png" alt="Setup, choosing programs to block" width="100%" />
      <p align="center"><strong>Setup</strong></p>
    </td>
    <td width="50%">
      <img src="docs/images/rules.png" alt="Rules page" width="100%" />
      <p align="center"><strong>Rules</strong></p>
    </td>
  </tr>
</table>

<p align="center">
  <img src="docs/images/popup.png" alt="Popup for a new program" width="384" />
</p>
<p align="center"><strong>Popup</strong></p>

---

## Features

- **Block, allow or ask** per program, for incoming and outgoing traffic
- **Rules** by address, port, protocol, time or data limit, with a preview before you save
- **Live charts** of speed, data use and blocked attempts
- **History** with search and export to CSV or JSON
- **Popups** for new programs: allow once, for an hour or always
- **Profiles** per network, blocklists, snapshots and undo
- **Command line** with JSON output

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

If the service stops, all programs can connect again.

---

## Limits

- After you allow a program, it has to try again.
- Sluice cannot allow what Windows Firewall blocks.
- Nothing is blocked for a few seconds during boot.
- A renamed copy of a blocked program counts as a new one.
- Programs with administrator rights can get around it.

More: [threat model](docs/threat-model.md)

---

## Build from source

Needs Rust (MSVC), Node 24 and the Visual Studio C++ build tools.

```powershell
git clone https://github.com/cryptypus/Sluice.git
cd Sluice
scripts\build.ps1
```

The installer ends up in `dist`.

<details>
<summary><strong>Tests</strong></summary>

```powershell
cd app; npm ci; npm run build; npm run typecheck; npm run lint; npm test; cd ..
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

With real filters, as administrator. Only small test programs are blocked:

```powershell
cargo build --workspace
target\debug\filter-tests.exe run
scripts\service-tests.ps1 -Bin target\debug
```

To remove every filter: `target\debug\sluice-rescue.exe --stop-service`

</details>

---

## Privacy

Everything is local so everything is on your pc. We don't collect anything.

## Docs

[Architecture](docs/architecture.md) · [Threat model](docs/threat-model.md) · [Troubleshooting](docs/troubleshooting.md)

## License

[MIT](LICENSE). IBM Plex is under the SIL Open Font License, Lucide under the ISC License.
