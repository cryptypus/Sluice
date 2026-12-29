# Threat model

## What Sluice is for

It lets you decide which programs on this PC may use the network, and shows what they do. It
stops ordinary programs, including ones that you do not trust, as long as they run without
administrator rights.

## What it cannot stop

- **Programs with administrator rights.** They can stop the service, delete filters or change
  Windows itself.
- **Another program as a courier.** A blocked program can start or remote-control an allowed
  one, such as a browser, or hand data to a Windows service.
- **Windows' own components.** `svchost.exe` and a few others are always allowed, or the
  network, sign-in and updates would break. Data can leave through them, for example inside
  DNS questions.
- **A copy with another name.** Rules follow the file's path. In the mode "Block chosen
  programs" a renamed copy of a blocked program is a new program and can connect. "Ask" and
  "Block everything except allowed" stop it.
- **The first seconds after boot**, before the service has started.
- **Protocols other than TCP and UDP**, such as ICMP, when only the mode decides. A block
  rule for a program covers all of them.
- **What is inside a connection.** Sluice does not look into it.

## Who can attack the service

| Attacker | Way in | Defence |
| --- | --- | --- |
| Another PC | The pipe over the network | Remote clients are refused, and the pipe denies network logons |
| A program of a signed-in user | Broken or huge messages | Size limits, time limits, unknown fields refused, no rule changes from a message that is not fully valid. Fuzzed in tests |
| | Taking all connections | At most 24 connections per user and 96 in total |
| | Answering in place of the service | The first instance of the pipe name is claimed. Clients compare the process that serves the pipe with the process that Windows knows as the service |
| | A planted `ProgramData\Sluice` folder | A folder that does not belong to administrators is moved aside |
| | A planted DLL | Libraries are loaded from System32 only. The programs are in Program Files |
| A user without administrator rights | Changing rules | Rules apply to everyone, so only administrators change them |

## Rights

| Action | Needs |
| --- | --- |
| Look at programs, activity and rules | Any user who is signed in to this PC |
| Change rules, answer questions | Member of the Administrators group, elevated or not |
| Change the mode, pause, allow everything, switch profiles, import, restore, settings, allow an address for every program | An administrator. The Sluice app needs no further prompt, because installing it was the approval. Every other program needs the Windows prompt. Both can be changed in Settings |
| Start the service if it is stopped | Any user who is signed in. Stopping it needs an administrator |

Undo needs approval if it would bring back something that needed approval.

## What other programs of the same user can still do

Windows does not separate the programs of one user from each other. If you are a member of
the Administrators group, any program that you run can connect to the pipe as you. It can:

- add an allow rule for itself, or remove a block rule
- read the list of programs and the history, also of other users of this PC
- answer or close a question

It cannot simply ask the service to change the mode, pause or remove the filters: without the
Windows prompt the service only accepts that from `sluice-app.exe` in its own folder in Program
Files, started before it connected. Only administrators can replace that file. This stops scripts
and ordinary programs. It does not stop malware that is written against Sluice: a program of the
same user can take over the app's window or memory, or click in it. Switch on **Ask me each time in
this app too** if you want the prompt for every such change.

That prompt
names `sluice.exe`, but not what the request will do. If the prompt appears without you having
clicked something, say no. Every change is written to the log and can be undone. Use a standard
account for everyday work if this matters to you.

## Data limits and new versions

A data limit is noticed about a second after it is reached, so a fast program can go over it. It
needs the traffic events of Windows. If those are missing, the app says so and limits do nothing.

Some programs, such as chat apps, put every version in a new folder. A block goes over to the new
version when it first uses the network, so its first connection can get through. An allow rule
never goes over by itself, because any program could create such a folder.

## Changed files

Sluice compares size and time of a program's file when it starts or uses the network, and its
SHA-256 and signer if these differ. A block stays. An allow turns into "ask" if the signer is
another one. If an unsigned program is replaced by another unsigned one, it stays allowed and
the change is listed. The first connections of a replaced program can get through before the
check is done.

## Data

Everything stays on this PC. Sluice makes no connections of its own. The database is readable
for administrators only, but every user who is signed in can see the history through the app.

The history holds addresses and no content. Names such as `www.example.com` are only kept if
somebody switches on **Remember the names of addresses**. They show which sites were visited, to all
users of this PC. Switching it off deletes them, and so does the end of the history.

A name is a hint, not proof: many sites share one address, and a program can make Windows look up
a name that leads to an address of its choice. So the app always shows the address too, and rules
never use names.
