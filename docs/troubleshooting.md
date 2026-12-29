# Troubleshooting

## The internet does not work

1. Open the tray menu and choose **Allow everything**.
2. If that does not help, open a terminal as administrator and run:

   ```powershell
   & "C:\Program Files\Sluice\sluice-rescue.exe" --stop-service
   ```

   This removes every Sluice filter without needing the app, the service or its database.
3. Restarting Windows removes the filters too, until the service starts again.

If it still does not work, Sluice is not the cause. `sluice-rescue --check` shows how many of
its filters are active.

## A program I allowed still cannot connect

- It may have to try again. Sluice cannot hold a connection while you decide.
- Open **Rules** and choose **Try out a connection**. It names the rule that decides.
- Windows Firewall or another security program may block it. Sluice cannot overrule them.

## A program I blocked still connects

- It may use a second program for its connections, such as an updater. Look for it in
  **Activity**.
- A program that runs from another folder is another program to Sluice.
- `svchost.exe` and other Windows components are never blocked.

## "The service is not running"

Press **Start service** in the line below the title bar. If it stops again, the reason is
shown there and in `C:\ProgramData\Sluice\status\last-error.txt`. After four crashes within an
hour Windows stops trying, until you start it by hand.

## "The rules were damaged"

The database could not be read, for example after a disk error. Sluice kept the old file next
to the new one in `C:\ProgramData\Sluice` and blocks nothing until you choose a mode. If you
have an export, import it in **Settings**.

## A program is missing in the setup or the rule builder

The list holds programs that used the network and those in the Start menu or on the desktop. Use
**Choose file** for any other. Apps from the Microsoft Store appear once they use the network.

## Only numbers are shown, no names

Switch on **Remember the names of addresses** in **Settings**. Names appear for connections made
from then on. Browsers with "secure DNS" look up names on their own, so theirs stay unknown.

## A program is missing from the list

Programs are listed once they use the network. Connections inside this PC do not count.

## Reading the log

**Settings**, **Show log**, or `sluice log 200`. The full file is
`C:\ProgramData\Sluice\service.log`, at most 1 MB plus one older file.
