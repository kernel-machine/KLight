---
description: "What the crash report badge in KLight means, what a report holds and how to send it. Nothing leaves your computer unless you choose to."
---

# Report a crash

When KLight fails, it keeps what you need to report it. Nothing leaves your
computer unless you choose to send it: there is no automatic upload and no
tracking.

## What the badge means

A **Crash report** badge appears in the status bar, on the computer that runs
KLight, when the engine that drives the lights:

- hit an internal error (a *panic*),
- stopped with an error, or was ended by the system, or
- stopped answering and was restarted.

The lights keep going: the engine is restarted within a few seconds with the
cues that were playing (see [Built to never go dark](/concepts/safety)). The
badge only tells you that a report is waiting. Other devices on the network
(a tablet, a phone) never show it.

The next time you open KLight, a banner at the top also says that a report is
ready, with **View report** and **Later**. It appears once for each new
report, and never in the middle of a show: a crash while you are using KLight
only lights the badge.

## Read and send a report

1. Click the badge. The reports are listed, newest first. The same failure
   seen more than once is one row, with how many times it happened.
2. Pick one to read it.
3. Send it in one of these ways:
   - **Report on GitHub** copies the whole report to the clipboard and opens
     a new issue with a summary and the last log lines already filled in.
     Read it, paste the clipboard under it if you can, and submit it.
   - **Download** saves the report as a text file, to attach to an issue or an
     email.
   - **Copy** puts the report on the clipboard.
4. **Dismiss** deletes the report and its repeats (**Dismiss all** deletes
   them all).

You see everything on the GitHub page before you submit it. The issue title
ends with a code in brackets, such as `[a3f9c1d2]`: the same failure always
gets the same code. Search the issues for it first: if someone already
reported it, add a comment there instead of opening a new issue.

## What the report contains

- the KLight version, the operating system and the processor type,
- what failed: the error message and where it happened, or the signal that
  ended the engine, and the technical trace,
- what the engine was doing: how many fixtures and universes the show has,
  the kind and state of each output, whether a sandbox was open and whether
  Ableton Link was on,
- the last lines of the engine log.

It does not contain your show, the names of fixtures, groups or cues, or
network addresses. Your home folder is shown as `~`.

KLight keeps the 20 newest reports.

## Where the files are

In the desktop app, the reports are in the `crashes` folder of KLight's data
folder, and the logs in its `logs` folder. The data folder is:

| System | Folder |
| --- | --- |
| Windows | `%APPDATA%\app.klight.desktop` |
| macOS | `~/Library/Application Support/app.klight.desktop` |
| Linux | `~/.local/share/app.klight.desktop` |

When you start the engine yourself, `--crash-dir` and `--log-dir` choose the
folders. Without `--crash-dir` no reports are kept.
