# Windows GPUI installer candidate

This folder stages an **unpublished Windows candidate**. The GPUI alpha and portable test builds cannot enter the installed update channel. The existing Tauri installer script still targets Tauri. It would package the wrong client and include WebView2 migration steps.

## Prerequisites

Work in an isolated Windows x64 packaging environment with the repository's Node dependencies and NSIS tools. Keep signing keys outside the repository. The GPUI packaging path reuses the existing package metadata and NSIS identity. It does not need a new service.

1. Choose a stable numeric Cargo release only after the release gates pass. Set `DORHAM_WINDOWS_MANIFEST_P256` before compiling and packaging. Use the existing release public key, encoded as 128 hex digits for the concatenated P-256 X and Y coordinates. A key change needs a separate rollover plan for older clients.
2. Build the Windows x64 release with the `installed` feature and without `loopback-test`. Stage that executable as `Dorham.exe` and the matching x64 helpers as `native\CaptureVideo.exe` and `native\ShareAudio.exe`. Keep the staging folder limited to those three files. The gate checks the installed-release marker, GUI subsystem, version resources, release flags and embedded public key. These checks detect packaging mistakes. They do not authenticate the provenance of the build machine or helper binaries.
3. Obtain the previous full Windows installer and its original `windows.json` from the release archive. The initial 2.5.0 migration requires 2.3.1. For a legacy unsigned manifest also supply `--rollback-sha256` with a digest from an independently trusted release record. A mismatched signature fails even with a digest.

## Static checks

Run these commands from the repository root in PowerShell. Replace sample directories with clean staging and archive paths. These commands do not start an installer.

```powershell
node --test apps/desktop-gpui/installer/contract.test.mjs
$inputs = @(
    '--payload', 'C:\build\gpui-runtime',
    '--rollback-installer', 'C:\archive\Dorham-2.3.1-Windows-x64.exe',
    '--rollback-manifest', 'C:\archive\windows.json'
)
node apps/desktop-gpui/installer/package.mjs @inputs
```

The static tests use synthetic PE fixtures and ephemeral P-256 keys. The Rust updater fixture is opt-in via `DORHAM_UPDATER_FIXTURE=1` and the test name `isolated_update_feed_resume_cancel_and_reject_mismatch`. It uses an ephemeral loopback listener and temporary bytes. It never runs those bytes.

## Stage a candidate

For this step only, set `DORHAM_WINDOWS_MANIFEST_KEY` to the path of the matching private signing key in PEM format. Alternatively, set the value to `-` and pass PKCS#8 DER bytes on standard input from a protected signing process. Avoid printing the key or putting its contents in a command line. Keep the key and its path out of shell history and build logs. For Authenticode signing also set `DORHAM_WINDOWS_SIGNER_THUMBPRINT`, `DORHAM_WINDOWS_SIGNTOOL` and `DORHAM_WINDOWS_TIMESTAMP_URL`. Authenticode is separate from the mandatory feed signature. SignTool operates on staged copies.

```powershell
node apps/desktop-gpui/installer/package.mjs @inputs --build-candidate
```

The NSIS builder invokes its temporary uninstaller generator during packaging. The script does not launch the finished installer, upload artifacts or switch a feed. Each run creates a new `artifacts\gpui-candidates\<version>-<unique>` directory. Keep the inventory, prior manifest and recovery installer with the release evidence. Only the versioned Windows installer and its signed `windows.json` are public release inputs. The feed signature covers the UTF-8 fields version, app ID, URL, size and SHA-256, each followed by LF. The signature uses ECDSA P-256 with SHA-256 and 64-byte IEEE P1363 encoding.

## Upgrade and recovery

The candidate keeps `com.dorham.chat`, product name `Dorham`, NSIS GUID `26094eeb-aead-5f8d-b988-ece04b473a4b` and per-user installation. The preflight rejects all-users installs, incompatible or incomplete registrations, older Electron profiles and newer installed versions. Migrate Electron through Tauri 2.3.1 and open it once first. The installer waits for Dorham to exit without force-closing a call.

Before replacement, the installer writes the complete previous installer under `%LOCALAPPDATA%\com.dorham.chat\recovery` and checks its SHA-256. It verifies all three new runtime files after installation. **Recovery is a manual reinstall.** A verified recovery file alone does not establish that a failed installation will automatically roll back.

To recover, stop rollout, restore the previous Windows feed and keep both versioned downloads available. Quit Dorham using the tray, verify the local recovery installer against the trusted archive digest and run it as the same Windows user. If the previous installer blocks replacement, use the tested profile-preserving uninstall path before reinstalling. Never delete app data or restore a stale credential snapshot. A rotated session may have invalidated old credentials.

## Required acceptance before publication

- Exercise a fresh install and an actual upgrade from 2.3.1 via its updater in disposable Windows 10 and 11 environments. Check one uninstall entry, shortcuts, tray startup, window position and launch after reboot.
- Verify login continuity on the same Windows account, offline reopen, reconnect, interrupted session rotation, explicit sign-out and disabled startup. Confirm both layouts, a real voice call, microphone controls, overlay, screen and app audio sharing, Mini Player, notifications, desktop lock and focus-assist behavior.
- Verify tampered manifests, interrupted downloads, retry, cancellation, a running call, insufficient storage and interrupted installation. Reinstall the archived version offline, verify session continuity, then upgrade again.
- Validate the delivered installer hash and feed with the old and new clients. Retain the previous feed and complete download. Preserve unrelated Android and web release entries. Do not use the Tauri release helper to regenerate this candidate's Windows metadata.
