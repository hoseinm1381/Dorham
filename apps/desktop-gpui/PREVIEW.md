# Dorham 2.5 for Windows

This is a portable test build for Windows x64. Keep the native folder next to Dorham-2.5-Preview.exe. Close the older 2.5 preview first, including its tray icon. Run the new executable directly. No installer is needed.

## Before signing in

- This build connects to the real Dorham service. Use a test account or your own private room. Messages and moderation actions are real.
- The preview stores its own Windows-encrypted session, drafts, saved conversations and transfers in %LOCALAPPDATA%\DorhamGPUI-Preview. It leaves the installed Windows client and its updater in place. Sign in once for the preview. The server's existing device limit still applies.
- Exiting and restarting retains your sign-in. Offline startup can show previously saved messages and queue new text. A device sign-out, expired or revoked session, or required password change still needs your attention. Dorham does not save your password.

## Things to try

1. Open a familiar server. Check your avatar, the server icon, member list and channel permissions. Select the gear and try Appearance in both layouts.
2. Select a voice channel to join. Use the chat bubble to open its messages without joining. Speak only after enabling the microphone. Check the route under your name for connection details.
3. In a private call, try screen sharing, viewer controls and switching the source or quality. Check overlay and shortcut choices in Windows settings.
4. Drag a file into a chat. Try pausing, resuming and cancelling in Transfers. Try a reply, a reaction and a pinned message.
5. Exit and restart offline. Confirm that your account, draft and previously opened conversation remain. Reconnect and verify that a queued message arrives once.

To return to 2.3.1, quit the preview through the tray and use the installed Dorham shortcut. The preview cannot install a production update. Keep this build private while qualification continues.

## Credits

Dorham is by Hossein Movaghari. See LICENSE.txt and notices for licensing information. This preview uses GPUI, GPUI Component, Lucide artwork, LiveKit Rust and a Windows build of WebRTC. The local adapter change affects the alternate voice route and the isolated media tests.
