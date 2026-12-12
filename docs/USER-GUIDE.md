# Use Dorham

## Connect and sign in

1. Open the HTTPS address your host gave you. The web app is available at that address.
2. On Windows or Android, use the app's custom server address field and enter the same HTTPS address. The host can tell you which client build to use.
3. Create an account if registration is open, or contact the host for access. Save your recovery codes somewhere private before continuing.

Under **Account settings → Appearance**, choose **Discord-style** or **Legacy**. You can change the layout on each device. The two layouts use the same account, conversations, and voice rooms.

## Find people and send messages

- Choose a server from the server list, then open a text channel. Open **Direct Messages** to start a private conversation.
- Paste a Dorham invitation into a chat on your instance to show a join card. Open the card to see the destination and accept the invitation there.
- Use the attachment button to select files. You can also drop files into a web or Windows chat, review them, and cancel an active upload. The host controls attachment limits and expiry.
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

## Create and manage a server

A Dorham server is a community inside your host's instance.

- Choose **Create a server**, then add text and voice channels in Server Settings.
- In **Server Settings → Invitations**, create an invitation or manage existing ones. Use **Public discovery** to choose an eligible channel and give it a searchable ID.
- Use roles and channel permissions to control access, writing, speaking, and sharing. **Server Settings** manages a community. **Instance administration** manages the whole installation and is claimed separately by the host.

For connection or microphone trouble, open **Voice & connection**. If friends can chat but cannot hear one another from different networks, send the host the room, device, and time of the failure. The [deployment troubleshooting guide](DEPLOYMENT.md#troubleshooting) covers TURN and LiveKit checks.
