# Architecture

```mermaid
flowchart LR
  subgraph User["Signed-in user"]
    App["App and tray\nTauri, React"]
    Cli["sluice.exe"]
  end
  subgraph System["Local System"]
    Service["sluice-service.exe"]
    Db[("sluice.db")]
  end
  subgraph Windows
    Wfp["Windows Filtering Platform"]
    Etw["Event tracing"]
  end
  App -- named pipe --> Service
  Cli -- named pipe --> Service
  Service --> Db
  Service -- filters --> Wfp
  Wfp -- blocked attempts --> Service
  Etw -- allowed traffic --> Service
  Rescue["sluice-rescue.exe"] -- removes filters --> Wfp
```

## Crates

| Crate | Job |
| --- | --- |
| `core` | Rules, and the compiler that turns them into filters |
| `platform` | All Windows calls. The only crate with `unsafe` |
| `firewall` | Keeps Windows' filters equal to the plan |
| `storage` | SQLite |
| `ipc` | Messages between service and clients. Generates the TypeScript types |
| `service` | Puts it together |
| `cli`, `rescue`, `app/src-tauri` | What you start |
| `testkit` | Test programs, not shipped |

## Rule order

The first match decides. At the same level: block, then allow, then ask.

1. Traffic inside this PC, and DHCP
2. Windows components
3. Program rules with an address, port or protocol
4. Blocklists
5. Rules for every program
6. Temporary program rules
7. Program rules
8. The mode

Windows, the rule preview and the simulator all use the same compiled plan.

## Filters

- Four ALE layers: connect and accept, IPv4 and IPv6.
- Programs are matched by full path.
- One transaction per change, all or nothing.
- The session is dynamic: if the service ends, Windows removes the filters.
- Windows Firewall is separate and never changed. If either blocks, the connection is blocked.

## Data sources

| What | From |
| --- | --- |
| Blocked attempts | WFP net events |
| Allowed traffic, data use | `Microsoft-Windows-Kernel-Network` |
| Program starts | `Microsoft-Windows-Kernel-Process` |
| Names of addresses (optional) | `Microsoft-Windows-DNS-Client` |

## Service

- Runs as Local System, because adding filters needs it, with only two privileges.
- Restarts after a crash, up to three times an hour.
- A damaged database is set aside, and the mode becomes "Off".
- Updates keep the old version and restore it if the new one does not start.
