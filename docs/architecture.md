# Architecture

```mermaid
flowchart LR
  subgraph User["Signed-in user, normal rights"]
    App["App and tray\nTauri, React"]
    Cli["sluice.exe"]
  end
  subgraph System["Local System"]
    Service["sluice-service.exe"]
    Db[("sluice.db")]
  end
  subgraph Windows
    Wfp["Windows Filtering Platform"]
    Etw["Kernel network events"]
  end
  App -- named pipe --> Service
  Cli -- named pipe --> Service
  Service --> Db
  Service -- filters --> Wfp
  Wfp -- blocked attempts --> Service
  Etw -- allowed traffic --> Service
  Rescue["sluice-rescue.exe\nadministrator"] -- removes filters --> Wfp
```

## Crates

| Crate | What it does |
| --- | --- |
| `core` | Rules, modes, and the compiler that turns them into filters. No Windows calls. |
| `platform` | Every call into Windows. The only crate that may contain `unsafe`. |
| `firewall` | Keeps the filters in Windows equal to the compiled plan. |
| `storage` | The SQLite database and its migrations. |
| `ipc` | Messages, framing, client. The TypeScript types are generated from it. |
| `service` | Puts these together. The only part that changes filters or opens the database. |
| `cli`, `rescue`, `app/src-tauri` | The programs a person starts. |
| `service`, module `demo` | Made-up traffic without filters, to test and photograph the app. Only with the feature `dev`, never in a release. |
| `testkit` | Test programs, watchdog and filter tests. Not shipped. |

## From a rule to a filter

`core::plan::compile` turns the mode, the rules, the blocklists, the active profile and the
time into a list of filters. That list goes to Windows, and the rule simulator reads the same
list, so both always give the same answer.

Order, first match decides. Within a group, block comes before allow, and allow before ask.

1. Connections inside this PC, and DHCP
2. Windows components for networking, sign-in, updates and time
3. Rules for a program with an address, port or protocol
4. Blocklists
5. Rules for an address, port or protocol without a program
6. Temporary rules for a program
7. Lasting rules for a program
8. The mode

Filters are added at the four ALE layers `AUTH_CONNECT` and `AUTH_RECV_ACCEPT`, for IPv4 and
IPv6. A program is recognised by its app id, which is its full path on the disk device. All
filters carry our provider and live in our sublayer. A change is one WFP transaction: Windows
takes all of it or none. Only what differs is changed.

The WFP session is **dynamic**. Windows deletes the filters when the session ends, also when
the process is killed. No filter is persistent or active during boot.

A rule can name several addresses and ports. Addresses of one rule share a filter, and each port
range gets its own. "Internet" is every address that is not private, link-local or multicast.

Times and data limits decide whether a rule is in the list at all. The service looks at the clock
every second. A data limit counts what its program sent and received since local midnight, Monday
or the first of the month, also from before the rule was made.

The preview in the rule builder compiles only that rule and asks the resulting filters about each
connection in the history. So it uses the same code as Windows' filters and the simulator.

## Together with Windows Firewall

Each firewall has its own sublayer, and Windows asks both.

- If either blocks, the connection is blocked. Our block cannot be lifted by a rule in
  Windows Firewall.
- Our "allow" only means that Sluice has no objection. Windows Firewall can still block it.
- Sluice never reads or changes the settings of Windows Firewall.

## What the service sees

- **Blocked attempts** come from WFP net events. The filter id leads back to the rule. The
  events carry the program but no process id, so the parent process is the one that started
  the program last.
- **Allowed traffic and bytes** come from the `Microsoft-Windows-Kernel-Network` event
  provider, and program starts from `Microsoft-Windows-Kernel-Process`.
- **Names of addresses** come from the answers that `Microsoft-Windows-DNS-Client` reports, if
  this is switched on. Programs with a name service of their own, such as some browsers, do not
  appear there. A name is kept only for an address that a program contacted.
- **Speed** is counted in steps of two seconds for the last five minutes, in memory only.
- **Open connections** come from the same tables that `netstat` reads, only when somebody
  looks at them.

## The account of the service

Adding filters needs write access to the filter engine. By default Windows gives that to
administrators, network configuration operators and a few of its own services. `LocalService`
and `NetworkService` do not have it. Sluice runs as Local System and gives up every privilege
except `SeChangeNotifyPrivilege` and `SeImpersonatePrivilege`. A smaller account would need a
lasting change to the access rules of the filter engine or to a Windows group, plus rights to
see the programs of other users. That was judged worse than a trimmed Local System.

## Start and stop

- The service depends on the Base Filtering Engine and starts with Windows, before anyone
  signs in. **Until it has started, for a few seconds during boot, nothing is blocked.** Only
  boot-time or persistent filters could close this gap. Sluice does not use them, because a
  mistake in one could cut off the PC for good.
- After a crash, Windows starts it again after 5, 30 and 120 seconds. After a fourth crash
  within an hour it stays stopped. The reason is in
  `C:\ProgramData\Sluice\status\last-error.txt`, and the app shows it.
- A damaged database is kept under another name, and the service starts in mode "Off".
- If somebody runs the rescue tool, the service does not put the filters back on its own.

## Updates

The installer stops the service, copies the old programs to `previous`, installs the new ones
and starts them. If the new service does not answer within 20 seconds, the old programs are
put back. Rules and settings are in `C:\ProgramData\Sluice` and are not touched. Version 0.2 stores
data use by the hour and has a table for names. Both were added in a way that version 0.1 can still
open the database. The same holds for
version 0.3, as long as no rule uses several addresses, several times, a data limit or a name.
