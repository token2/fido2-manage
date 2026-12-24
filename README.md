# fido2-manage

**fido2-manage** is a command-line tool for managing FIDO2 security keys —
passkeys, PINs, fingerprints, PIN policy and factory reset. This project is the
ground-up rewrite of the original fido2-manage  a native, cross-platform
binary (no Python/pexpect dependency), with the classic flag set preserved.

> The previous C++/PowerShell implementation is preserved on the
> [`legacy`](https://github.com/token2/fido2-manage/tree/legacy) branch.

Alongside the rewritten CLI, the project now also ships **PIV command-line tools**
and a **graphical front-end** (Token2 Key Manager) that adds PIV and OTP
management on top of fido2-manage. The GUI is secondary — fido2-manage is the
main deliverable.

> PIV is currently experimental. The primary focus of the tool at this stage is managing FIDO2 and OTP functionality, while PIV support is still under development.



## fido2-manage — usage

    fido2-manage -list
    fido2-manage -info               -device N
    fido2-manage -storage            -device N
    fido2-manage -residentKeys       -device N [-domain DOMAIN]
    fido2-manage -delete             -device N -credential <base64>
    fido2-manage -setPIN             -device N [-pin PIN]
    fido2-manage -changePIN          -device N [-pin PIN -newpin NEWPIN]
    fido2-manage -reset              -device N
    fido2-manage -forcePINchange     -device N [-pin PIN]
    fido2-manage -setMinimumPIN M    -device N [-pin PIN]
    fido2-manage -uvs | -uvd         -device N [-pin PIN]
    fido2-manage -fingerprint        -device N [-pin PIN] [-fingerprintname NAME]
    fido2-manage -fingerprintlist    -device N [-pin PIN]
    fido2-manage -deletefingerprint ID -device N [-pin PIN]
    fido2-manage -renamefingerprint ID -fingerprintname NAME -device N [-pin PIN]

- `-device N` selects the Nth key from `-list` (1-based). Defaults to 1.
- If `-pin` is omitted, the tool prompts for it and masks the input.
- `-reset` only works shortly after the key is plugged in (CTAP power-up window):
  unplug and replug the key, run the command, and touch it when it blinks.

- Use `-json` or `--json` to output data in JSON format, making it easier to process in scripts and other tools.

  **Example:**
  ```powershell
  .\fido2-manage.exe -storage -device 1 -json -pin PIN_OF_THE_KEY
  ```

  **Output:**
  ```json
  {
    "existing": 4,
    "remaining": 296
  }
  ```

The flag set is **drop-in compatible** with the classic `fido2-manage.exe`, so
existing scripts keep working.

### Administrator rights (Windows)

Token2 keys expose their FIDO applet over a **smart-card (CCID/PC-SC)** interface,
so fido2-manage works **without administrator rights** on Windows for those keys
(USB only). Raw-HID FIDO keys (e.g. a YubiKey over USB) or NFC transport need an **elevated**
terminal. On macOS and Linux no elevation is required.

## Also included

The same package bundles:

- **`token2-piv-tool`** — PIV smart-card management (certificates, keys, PIN/PUK,
  management key), plus `libt2cs11` for PKCS#11.
- **`token2-key-manager`** — the graphical app (Windows / macOS / Linux). A GUI
  front-end for fido2-manage, with added **PIV** certificate management and
  **OTP / OATH-TOTP/HOTP** account management for Token2 PIN+ and FIDO2 keys and
  other CTAP2 / PIV devices.
- `token2-fido2-token` / `-cred` / `-assert` — the upstream libfido2 tools.

## Screenshots of the GUI

<img width="900" height="720" alt="image" src="https://github.com/user-attachments/assets/9a7bcf33-1d4f-4008-bb1a-2ecd80c65c86" />
<img width="900" height="720" alt="image" src="https://github.com/user-attachments/assets/9b54983b-f394-45e9-bc18-6346451928a0" />
<img width="900" height="720" alt="image" src="https://github.com/user-attachments/assets/a98f527a-ef90-40fe-bd27-844891818549" />
<img width="900" height="720" alt="image" src="https://github.com/user-attachments/assets/c146da74-19de-4eb0-8924-62254230f69c" />
<img width="900" alt="image" src="https://i.imageupload.app/ff407c4983ffbf1dd5aa.gif">


## Download / install

Pre-built packages published by the maintainers on the Releases page for each
platform:

- **Windows** — portable folder `token2-key-manager\` containing `fido2-manage.exe`,
  the other CLI tools, the GUI, and all DLLs.
- **Linux** — a `.deb` (recommended; pulls in `pcscd` automatically, no FUSE
  needed), an **AppImage**, and a portable folder. See *Linux notes* below.
- **macOS** — a signed/notarized `.dmg`, and a portable folder.

In the AppImage, the CLI tools are reachable with
`./Token2-Key-Manager-x86_64.AppImage --tool fido2-manage -list` (or by symlinking
the AppImage to `fido2-manage`).

### Linux notes

FIDO2 and PIV use the PC/SC smart-card service. The `.deb` declares and enables it
for you. For the AppImage or portable build, install the prerequisites manually:

    sudo apt install pcscd libpcsclite1 libccid
    sudo systemctl enable --now pcscd

The **AppImage** additionally needs **`libfuse2`** on Ubuntu 24.04+:

    sudo apt install libfuse2

…or run it without FUSE: `./Token2-Key-Manager-x86_64.AppImage --appimage-extract-and-run`.
The `.deb` avoids both requirements.

### libccid notes

FIDO2 / passkeys work out of the box. The other features — **PIV, OpenPGP, and
on-device OTP** — use the smart-card channel, which needs a quick **one-time setup**.
The included [`token2-linux-setup.sh`](token2-linux-setup.sh) does it for you:

    ./token2-linux-setup.sh

These features need **libccid 1.7.0+** to recognise your key. Stable distros (Mint,
Ubuntu LTS, Debian stable) still ship an older driver (1.5.x), so the script registers
your key with the installed driver automatically; on newer systems it simply confirms
everything and skips that step.

What the script does — each step checks whether it's actually needed first, so
re-running is safe and quick, and it uses `sudo` only for the system steps (run it as
your normal user, not root):

- installs the smart-card service (`pcscd`) and the CCID driver if missing — supports
  `apt`, `dnf`/`yum`, `pacman` and `zypper`;
- enables and starts `pcscd`;
- registers recent Token2 keys with the CCID driver when the installed libccid is
  older than 1.7.0, so PIV / OpenPGP / OTP work on LTS / stable distros too;
- installs a udev rule so your user can reach the key without `sudo`;
- marks the AppImage executable (when you pass its path).

## Building from source

### Windows (one command)

Install once: Visual Studio 2022 with "Desktop development with C++", Git, Rust
(rustup, MSVC). Then from this folder in PowerShell:

    Set-ExecutionPolicy -Scope Process Bypass
    .\build-all.ps1

(or `build-all.cmd` from cmd.exe). vcpkg and the Tauri CLI are fetched
automatically. Output lands in `dist\token2-key-manager\` — `fido2-manage.exe`,
the other CLI tools, the GUI, and all DLLs together.

Options: `-Dev` runs the GUI in dev mode, `-FastDev` for a quick incremental GUI
build, `-ToolOnly`, `-VcpkgPath D:\vcpkg`.


### WebView2 data directory (Windows)
 
The GUI renders through WebView2, which keeps its data under
`%LOCALAPPDATA%\com.token2.pivmanager` of the account the process runs as. When
the app is launched **elevated under a *different* admin account** (over-the-shoulder
UAC, `runas /user:`, LAPS), WebView2 may fail to initialise that folder and shows
*"We couldn't create the data directory"* (issue #66). The `WEBVIEW2_*` environment
variables are ignored for elevated hosts and there is no registry override for the
data folder, so the path has to be supplied to the app.
 
Point the data folder at a location that account can write — with either a command-line
argument or an environment variable:
 
    token2-key-manager.exe --webview-data-dir C:\ProgramData\Token2\KeyManager\WebView2
 
    set TOKEN2_WEBVIEW_DATA_DIR=C:\ProgramData\Token2\KeyManager\WebView2
    token2-key-manager.exe
 
`--webview-data-dir <path>` (or `--webview-data-dir=<path>`) takes precedence over
`TOKEN2_WEBVIEW_DATA_DIR`. When neither is set, the default per-user location is used,
so normal (non-elevated or same-account-elevated) launches are unaffected. The folder is
created if it does not exist.


### Linux / macOS

Built in CI (`.github/workflows/build-linux.yml`, `build-macos.yml`), runnable
manually from the Actions tab. They build `libt2piv` and `libfido2`, the Rust
`fido2-manage` CLI and the GUI, bundle the shared libraries, and produce the
packages above. Refer to this [document](BUILD-linux.md) for instructions for building 
the tool on your system.

 


## Repository layout

- `token2-piv-gui/`  — one Rust crate producing **`fido2-manage`** (the CLI) and
  the `token2-key-manager` GUI, sharing the FIDO/PIV code; links `libt2piv` and
  `libfido2`.
- `token2-piv-tool/` — the PIV CLI + `libt2piv` + `libt2cs11` (PKCS#11).
- `deps/libfido2/`   — cloned by the build from the upstream libfido2 at a pinned
  tag (default 1.15.0), built with `USE_PCSC=ON` and the Token2 CCID-tunnel patch
  (the Token2 FIDO applet is reached over the OTP applet's CCID channel).
- `build-all.ps1`    — Windows build driver (`build-all.cmd` wraps it).
- `.github/workflows/` — manual CI for Windows / Linux / macOS packages.

## About / licensing

Token2 Sàrl is a Swiss manufacturer of FIDO2 / FIDO U2F hardware tokens and
programmable TOTP devices — https://www.token2.com

### Licensed under the **BSD 2-Clause** license. 
This software is provided "as is", without warranty of any kind, express or implied. The authors and Token2 accept no responsibility or liability for any damage, data loss, device lockout or other consequences arising from its use. All releases before version 1.0 (e.g. 0.2.2, 0.2.4 and any other 0.x version) are pilot/experimental builds and should not be relied on in production. For Token2 products, the supported management tool remains the official (proprietary) Token2 Companion App; use this tool only where Token2 specifically directs you to, for example with Pico-based keys or IS2.0 firmware.


Bundled open-source components retain
their own licenses, listed in the application's **About** page.
