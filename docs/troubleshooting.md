# Troubleshooting

## No internet

1. Tray menu: **Allow everything**.
2. If that fails, run this as administrator:

   ```powershell
   & "C:\Program Files\Sluice\sluice-rescue.exe" --stop-service
   ```

Still no internet? Then it is not Sluice.

## An allowed program cannot connect

- Let it try again.
- **Rules**, **Try out a connection** shows which rule decides.
- Windows Firewall may block it.

## A blocked program still connects

- It may use a second program, such as an updater. Look in **Activity**.
- A copy in another folder counts as another program.
- Windows components are never blocked.

## The service is not running

Press **Start service**. The reason is shown there and in `C:\ProgramData\Sluice\status\last-error.txt`.

## The rules were damaged

Sluice kept the old file and blocks nothing. Choose a mode, or import an export in **Settings**.

## A program is missing from the list

It appears once it uses the network. In a rule, use **Choose file**.

## Only numbers, no names

Switch on **Remember the names of addresses** in **Settings**. Browsers with secure DNS stay unnamed.

## Log

**Settings**, **Show log**, or `sluice log 200`.
