# Binary Bugfix

A Baldur's Gate 3 patch to fix engine bugs.

## Changes

See [spec.md](spec.md).

## Installing

1. Install Native Mod Loader: <https://www.nexusmods.com/baldursgate3/mods/944>
2. Download the latest zip from the [releases page](https://github.com/sandi-mods/bg3-binary-bugfix/releases/latest).
3. Create `.../Baldurs Gate 3/bin/NativeMods` if it does not already exist.
4. Copy `BinaryBugfix.dll` and `BinaryBugfixReporter.exe` from the zip to `.../Baldurs Gate 3/bin/NativeMods`. Close the game first if replacing an existing copy.

## Settings

On first run a configuration file will be created at `.../Baldurs Gate 3/bin/NativeMods/BinaryBugfix.ini`

```
; No subclass is selected by default when levelling up (default: on)
NoDefaultSubclass = on

; Stop the game from automatically subscribing to installed mods found on mod.io (default: on)
NoAutoSubscriptions = on

; Don't subscribe to mods when downloading them from the in-game mod browser (default: on)
DownloadWithoutSubscribing = on

; Show a message when mods extend a stats entry more times than the game supports (default: on)
ShowLongInheritanceWarning = on
```

## Files

- BinaryBugfix.dll - The bug fixer.
- BinaryBugfixReporter.exe - A helper to send crash reports to me (choice given on crash). Not required otherwise.

## Crash reports

If the game crashes, a report is written to `.../Baldurs Gate 3/bin/NativeMods/BinaryBugfixReports`. The report contains:
- The crash type and code location, the processor state, and the state of the changes that Binary
  Bugfix makes to the game
- The versions of Windows, the game, and Binary Bugfix
- The DLLs that were loaded, including your other native mods
- The names and versions of your active and override mods
- Recent lines of `.../Baldurs Gate 3/bin/NativeMods/BinaryBugfix.log`

If Binary Bugfix thinks it was possibly involved in the crash, `BinaryBugfixReporter.exe` opens, giving you the option to send a report to me. Including the loaded DLLs, your mods, and the recent log entries on the report is optional. The **View report** button lets you see exactly what will be sent before sending.

## Source code layout

| folder | role |
| --- | --- |
| dll/src | bug fix dll source code |
| dll/target/x86_64-pc-windows-msvc/debug | dll debug builds for automated tests |
| dll/target/x86_64-pc-windows-msvc/release | dll optimized builds |
| reporter/src | reporter source code |
| reporter/target/x86_64-pc-windows-msvc/debug | reporter debug builds for automated tests |
| reporter/target/x86_64-pc-windows-msvc/release | reporter optimized builds |
| dist | final release ready .dll and reporter .exe |

## Building from source

Building requires Windows, [Rust](https://rustup.rs) with the default MSVC toolchain, and an installation of
Baldur's Gate 3.

1. Copy `game-folder.txt.sample` to `game-folder.txt` and replace its contents with the path of the game's
   `bin` folder.
2. Run `.\build.ps1` in PowerShell.

The script tests the code against both game executables and then writes `BinaryBugfix.dll` and
`BinaryBugfixReporter.exe` to `dist`. The tests are specific to the supported game version, 4.1.1.7854485, and may fail after a game update.

To build without running the tests, run `cargo build --release` in the `dll` folder. This does not require
the game. The DLL is written to `dll/target/x86_64-pc-windows-msvc/release`.

To build a specific release, first check out the corresponding tag, for example `git checkout v1.0.0`.
