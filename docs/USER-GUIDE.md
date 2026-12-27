# Use Dorham

## Connect and sign in

1. Open the HTTPS address your host gave you. The web app is available at that address.
2. On Windows or Android, use the app's custom server address field and enter the same HTTPS address. The host can tell you which client build to use.
3. Create an account if registration is open, or contact the host for access. Save your recovery codes somewhere private before continuing.

Under **Account settings → Appearance**, choose **Discord-style** or **Legacy**. You can change the layout on each device. The two layouts use the same account, conversations, and voice rooms.

## Connecting on Windows and Android in 2.3.1

When you launch the installed app using the official Dorham server, Dorham checks the main connection for up to 11 seconds. The countdown stays hidden for the first 2.5 seconds. A fast connection opens right away. If the check fails, Dorham tries its backup route through Botkeep for another 11 seconds. Use the minus button to minimize the timer. Tap the small timer to expand it. If both attempts fail, check the network and choose **Retry** to start with the main route again.

Tap the signal below your name to see your route, ping, connection duration and incoming voice packet loss when available. Green means direct to TehranGaming, orange means through Botkeep, yellow means reconnecting and red means offline. Switching routes reloads Dorham. Leave calls and finish transfers, edits and queued messages first. The next normal launch starts with TehranGaming again.

Both routes lead to the same account, conversations and calls. The backup carries encrypted server connections and relays call media. The hosting provider can see connection metadata. Relayed audio can have higher latency. On Android the backup uses WebView voice, so keep Dorham in the foreground. Bluetooth routing, background calls and sharing your own Android screen may differ from the main route. A current Android System WebView is required. Relaunch the app to test a different network. Web browsers and custom servers keep using their existing connection.

## Catch up in 2.2.0

Select the inbox icon in the header to open **Activity center** in either layout.

- **Switch** (Ctrl+K) searches channels, spaces and people. Type a few words, use the arrow keys and press Enter. Recent chats appear first. A Draft label identifies unfinished work. When you revisit a chat, Dorham tries to restore the message you were reading on this device.
- **Inbox** (Ctrl+I) collects unread messages across spaces. Filter mentions, replies or direct messages and select a result to jump to it. Replies includes responses to any message in those conversations. Use **Mark unread** on a message to add a reminder on this device. The client looks back up to 500 messages per chat and loads ten chats at a time.
- **Transfers** shows file progress across chats. Pause a transfer or reopen its conversation to resume an upload. On web and Windows a handoff to Downloads still depends on the system accepting the file. On Android use the Downloads list to open a saved file.
- **Alerts** changes notification rules for this device. A chat override takes priority over its server. Choose all messages, mentions and direct messages, or silent. Temporary mute lasts 15 minutes, one hour or eight hours. Reset a chat to inherit the server rule. Android background notifications cover mentions and direct messages and require permission.

Search account and server settings by section or related terms in English or Persian. Try “microphone” or “بازیابی”.

Use **Voice & connection** in Switch or the call diagnostics button to check mute state, device preferences and connection status. The copy button excludes personal identifiers. Device checks and playback testing depend on the platform. During a share, open **Adjust sharing settings** to compare the requested preset with measured encoder output when available. A waiting indicator means no measurement is available yet. Games and music include compact in-call controls.

Native clients defer installation while a call, edit, active transfer or outgoing message needs attention. Choose a reminder when idle or in one hour. Return to the app to review and confirm installation. The Windows tray opens update review.

## Find people and send messages

- Choose a server from the server list, then open a text channel. Open **Direct Messages** to start a private conversation.
- Paste a Dorham invitation into a chat on your instance to show a join card. Open the card to see the destination and accept the invitation there.
- Use the attachment button to select files. You can also drop files into a web or Windows chat, review them, and cancel an active upload. Any file type can be attached, including files without an extension. Choose up to four non-empty files per message, up to 100 MiB each. The host controls quotas and expiry. Only open downloads from sources you trust.
- On Android, choose **Share → Dorham** in another app. Open the destination conversation, check the shared text or filenames, and tap **Add to draft**. Review the message before pressing **Send**. Tap **×** to dismiss the share.
- Use the globe button to search for a public channel by its ID. A public ID makes the channel discoverable under the server's access rules.

## Join a call or watch a screen

1. Select a voice channel. On Android, confirm **Join voice** in the room preview. Allow microphone access if you want to speak.
2. An occupied room shows its headcount beside the voice icon. Use **Open call view** or **Return to call** for the call panel. Discord-style offers **Grid** and **Focus**. Legacy keeps a compact participant list.
3. Use the chat bubble to open voice chat. The call grid makes room for chat and expands when you close it. The chat bubble beside the channel also opens its conversation.
4. To broadcast, choose **Share screen**, review the quality and sound options, then choose a screen or window in the capture picker. Screen audio depends on the device and what it can capture.
5. To watch, choose the sharer's **LIVE** badge or **Watch stream**. Focus gives one stream the main stage. Open **Screen shares** to add streams to multiview or switch between them. Choose **Grid** to see them together, or hide the participant strip for more room in Focus. When all three viewer slots are in use, choose which share to replace. The eye button shows the audience to people in the same room.
6. While sharing, open **Adjust sharing settings** to change quality live. On web and Windows, choose **Change shared screen** to switch sources. Closing the picker keeps the current source. Android uses its system screen-sharing session for the selected source.

The call grid fits its rows to the available space. Selecting a live tile opens its stream. People in the same voice call can see one blurred still, up to 360p, before choosing to watch. The still is kept in memory while the share is active and updates when you change the share source. To hide it, clear **Show a blurred snapshot to people in this call** in the screen-sharing dialog.

If Dorham cannot start your microphone, look for the reason and **?** beside the microphone control. On Windows, the help dialog can open the appropriate system settings. If Dorham reports a denied permission, **Ask for microphone permission again** clears the app’s saved choice and lets you respond to the system prompt. After a successful check, rejoin the call to try speaking.
7. Hover over the video on a computer or tap it on a phone to reveal the player controls. Use the player controls for sound, fullscreen, and Mini Player. On phones, the **Screen shares** button also opens the layout controls.
7. The default fit keeps the full frame visible. Where supported, pinch to zoom and use **Fit** to reset. Use the **Mini Player** to keep watching while browsing, then choose **Return to call** to reopen the stage.

Open the participant menu with right-click or the available three-dot button. Voice volume controls how loudly you hear that person. Stream volume independently controls their shared audio while you watch a share with sound.

**Deafen** turns off incoming sound and mutes your microphone. If you manually open your microphone while deafened, confirm the warning before speaking.

### Let someone help during a Windows screen share

Use Windows 2.8.0 or later to share. The viewer can use Windows or web 2.8.0 or Android 2.10.0 or later. Your server must also support control requests.

1. Share a single application window when possible. Select the shield **Allow control requests**. Viewers still need your approval.
2. Ask your helper to open your stream and choose **Request control**.
3. Check the name, username and shared source. Choose mouse only (the default) or add keyboard access, then choose **Allow once**. Only one person can control the share at a time.
4. Bring the shared window to the foreground. If you shared an entire display, switching apps can give the helper access to the next app you focus on that display.
5. Click the red stop bar or press **Ctrl + Alt + Q** to take back control. Ending the share also ends access. A new session needs fresh approval.

Only grant access to someone you trust. Stop control before opening sensitive information. Input passes through the Dorham server, so avoid typing passwords or private codes. Some games and protected windows will ignore remote input.

## Create and manage a server

A Dorham server is a community inside your host's instance.

- Choose **Create a server**, then add text and voice channels in Server Settings.
- In **Server Settings → Invitations**, create an invitation or manage existing ones. Use **Public discovery** to choose an eligible channel and give it a searchable ID.
- Use roles and channel permissions to control access, writing, speaking, and sharing. **Server Settings** manages a community. **Instance administration** manages the whole installation and is claimed separately by the host.

For connection or microphone trouble, open **Voice & connection**. If friends can chat but cannot hear one another from different networks, send the host the room, device, and time of the failure. The [deployment troubleshooting guide](DEPLOYMENT.md#troubleshooting) covers TURN and LiveKit checks.
