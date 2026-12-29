# Threat model

Sluice controls ordinary programs that run without administrator rights.

## What it cannot stop

- Programs with administrator rights
- A blocked program that uses an allowed one, such as a browser
- Windows components like `svchost.exe`, which are always allowed
- A renamed copy of a blocked program, in the mode "Block chosen programs"
- Anything in the first seconds after boot
- Protocols other than TCP and UDP, unless a rule blocks the program

## Protecting the service

| Attack | Defence |
| --- | --- |
| Over the network | The pipe refuses remote clients |
| Broken or huge messages | Size and time limits, strict parsing, fuzz tests |
| Too many connections | 24 per user, 96 in total |
| A fake service | Clients check the process behind the pipe |
| Planted files | Data folder for administrators only, libraries from System32 only |

## Who can do what

| Action | Needs |
| --- | --- |
| View programs, history and rules | Any signed-in user |
| Start the service | Any signed-in user |
| Change rules, answer popups | An administrator account |
| Change the mode, pause, import, settings | An administrator account, in the Sluice app. Other programs also need the Windows prompt |

**If you use an administrator account,** any program you run can add or remove rules. Malware written for Sluice could also take over its window. To be asked every time, switch on **Ask me each time in this app too** in Settings.

## Good to know

- Data limits are checked about once a second, so a program can go slightly over.
- If an allowed program changes its signer, Sluice asks again. The first connections may get through.
- A block follows a program to a new version folder. An allow rule does not.
- Names of addresses are off by default, because every user of the PC could see visited sites. They are hints, not proof.
