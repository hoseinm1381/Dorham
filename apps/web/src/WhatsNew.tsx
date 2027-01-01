import { useState } from 'react';
import { t } from './i18n';

const platforms = ['Web', 'Android', 'Windows'] as const;
type Platform = typeof platforms[number];
const reliableConnections = 'Stay signed in when your connection drops and pick up where you left off.';
const strongerMicrophone = 'Strong noise removal filters more game and background sound. It uses more CPU, and you can switch to Standard in Audio settings.';
const quickerTalk = 'Push to talk responds as soon as you press the key and gives you half a second to finish after you let go.';
const louderCues = 'Notification sounds are louder. Change the volume in Notifications.';
const downloadLocation = 'Choose where to save chat attachments in Storage & Downloads.';
const speechPriority = 'Spoken messages get priority over video and downloads when your connection is slow.';
const stickySpeech = 'The TTS checkbox stays checked after you send a message.';
const connectionChanges = ['Recent chats open from this device on a weak connection.', 'Messages you send offline go through when you reconnect.', 'Pause and resume large file transfers.', 'Manage saved messages and media in Storage & Downloads.', 'The simpler music player puts links, search, and the queue within easy reach.'];
const memberVisibility = { version: '1.4.4', notes: ['Space owners can hide people from the member list while keeping their access to voice and chat.'] };
const memberMenu = { version: '1.4.5', notes: ['Space owners can find Hide and Show in the member menu. Right-click a name or press and hold on a touchscreen.'] };
const gameRefresh = { version: '1.4.6', notes: ['Find games by category, follow clearer turns and results, and adjust game sound while you play.'] };
const streamUpdate = { version: '1.4.7', notes: ['See who is watching while you share your screen.', 'Choose 30 FPS for 1080p sharing when a slot is available.', 'Choose from four new color palettes in Appearance.'] };
const weakStream = { version: '1.4.9', notes: ['Screen shares switch to lower quality when your connection is weak, so you can keep watching.'] };
const adaptiveStream = { version: '1.4.10', notes: ['Screen shares adjust picture quality as your connection changes. Sharing uses one video upload.'] };
const organizedSettings = { version: '1.5.0', notes: ['Find account and server settings in organized sections. On phones, open each section from the settings list.', 'Restoring a role’s speaking permission now lets members talk again during the call.'] };
const clearerSettings = { version: '1.5.1', notes: [
  'Assign member tags and custom roles from the same screen.',
  'Scan and edit channels in a more compact list.',
  'Preview five refreshed themes in Appearance.',
  'Find Voice input & hotkeys at the top of Audio settings.',
] };
const usabilityRelease = { version: '1.6.0', notes: ['Keep watching a screen share in the mini player while you browse Dorham.', 'Move a voice call to the device you are using.', 'Allow live pointers so viewers can show where they are pointing.'] };
const voiceDuration = { version: '1.6.5', notes: ['See how long an active voice channel has been going. The timer clears when everyone leaves.'] };
const easierAttachments = { version: '1.6.3', notes: ['Drop files anywhere in a chat on web or Windows, then review them before sending.', 'Cancel file uploads while they’re in progress.'] };
const compactSharing = { version: '1.6.2', notes: ['Screen share controls fit in a compact toolbar, leaving more room for the stream.', 'Choose screen share presets in a shorter setup dialog.'] };
const sharperSharing = { version: '1.6.1', notes: ['On weak connections, Dorham sends fewer frames to keep text readable.', 'Everyone can choose 1080p at 30 FPS for screen sharing.'] };
const v283Notes = [
  'Redesigned Discord-style Audio settings with a live orange/green dB input sensitivity meter and smooth voice gate.',
  'Redesigned grouped Inbox showing direct messages and channel mentions, plus more reliable speaking indicators and gentler Strong noise removal.',
];
const v270Notes = [
  'Backend-driven speech voices & previews so new voices appear automatically without client updates.',
  'Redesigned Server & Channel settings workspace and reworked one-screen Soundboard with custom icons, clear + Add sound button, and quick dock access.',
];
const previewNotes = ['Everyone was reset to Khadijah. Use the popup or Settings → Speech voices to preview and pick your voice.'];
const dorhamTtsNotes = [
  'New selectable TTS voices powered by Pocket-TTS ONNX — choose from Female (default), Male, bilingual Khadijah (FA/EN), and Seyed Mohamad (Fake)!',
  'English words inside Persian messages are automatically read smoothly by Khadijah, with no extra lag from Piper.',
  'Open Settings → Speech voices anytime to switch your voice instantly.',
];
const dorham232 = { version: '2.3.2', notes: dorhamTtsNotes };
const dorham231 = { version: '2.3.1', notes: ['Check connection details or switch routes from your profile bar.', 'The connection timer stays hidden for the first 2.5 seconds.'] };
const dorham230 = { version: '2.3.0', notes: ['Dorham tries a backup connection if the main server is unreachable.', 'Minimize the connection timer while you wait.'] };
const dorham220 = { version: '2.2.0', notes: [
  'Open the inbox to catch up, switch chats, manage alerts and follow transfers.',
  'Return to your reading position and search settings in English or Persian.',
  'Check your voice connection and live share quality from the call controls.',
] };
const dorham214 = { version: '2.1.4', notes: [
  'Call tiles fill the space as people join, leave, or open chat.',
  'See a blurred snapshot of a live share before choosing to watch. You can turn it off in sharing settings.',
  'When Dorham cannot open your microphone, the help button explains the problem and how to fix it.',
] };
const dorham213 = { version: '2.1.3', notes: [
  'Adjust quality while live. On web and Windows, you can also change the shared screen or window.',
  'Screen video starts more gently to leave bandwidth for voice.',
] };
const dorham212 = { version: '2.1.2', notes: [
  'The call grid expands when you close voice chat and makes room smoothly when you open it.',
  'The call toolbar is simpler, and advanced sharing controls are grouped under LIVE.',
] };
const dorham211 = { version: '2.1.1', notes: [
  'Screen shares open in Focus with a larger player. Switch to Grid to watch streams side by side.',
  'Hide the participant strip for more room, or choose another stream from Screen shares.',
  'Hover over a stream on desktop or tap it on mobile to reveal player controls.',
] };
const dorham210 = { version: '2.1.0', notes: [
  'Open a dedicated call view with Grid and Focus in the Discord-style layout or a compact list in Legacy.',
  'See occupied voice channels, watch directly from a LIVE badge, and see who is watching each stream in your room.',
  'Choose which stream to replace in multiview. Open voice chat and adjust voice and stream volume independently.',
  'Return to your call from the dock and keep your focused stream in the Mini Player when browsing another server.',
] };
const dorham203 = { version: '2.0.3', notes: [
  'Everyone in a voice channel can now freely control the Music Bot without DJ restrictions.',
  'Added an Update popup and a Cancel / Disable Auto-Update option on Windows and Android.',
  'Improved Windows app branding in Task Manager and audio mixer.',
] };
const dorham201 = { version: '2.0.1', notes: [
  'Fixed user profile popout layout so avatars, action buttons, and roles display cleanly without overlapping the banner.',
  'Refined voice stage, screen sharing cards, mini player, composer, and unread indicators to match Discord’s modern style.',
] };
const dorham200 = { version: '2.0.0', notes: [
  'Brand-new Discord-style 2.0 interface with Dark, Ash, Onyx, and Light themes, plus a setting to switch back to the Legacy UI anytime.',
  'Organize servers with Server Folders and group server channels into collapsible Channel Categories.',
  'Chat inside every voice channel with dedicated Voice Text Chat, floating User Profile Popouts, and a Discord-style Friends & Active Now home.',
] };
const changes: Record<Platform, { version: string; notes: string[] }[]> = {
  Web: [
    { version: '3.0.7', notes: ['Mute takes effect during reconnection. Frozen streams retry automatically. More people can share screens at once.'] },
    { version: '3.0.6', notes: ['The saved app opens during temporary server outages. Downloads stay separate from the offline app.'] },
    { version: '3.0.5', notes: ['Use Escape to step back through menus. Device checks are easier to find in Audio.'] },
    { version: '3.0.0', notes: ['Improved call reliability, message handling and recovery after connection changes.'] },
    { version: '2.8.3', notes: v283Notes },
    { version: '2.8.2', notes: ['Adjust voice activation in Audio. Inbox shows direct messages and channel mentions.'] },
    { version: '2.8.1', notes: ['Attach any file type to a message.'] },
    { version: '2.8.0', notes: ['Request control while watching a Windows share. The sharer chooses who can help and can stop at any time.'] },
    { version: '2.7.1', notes: ['Built-in voice previews now play locally if the network fails.'] },
    { version: '2.7.0', notes: v270Notes },
    { version: '2.3.3', notes: previewNotes },
    dorham232,
    dorham220, dorham214,
    dorham213,
    dorham212,
    dorham211,
    dorham210,
    dorham203,
    dorham201,
    dorham200,
    { version: '1.6.6', notes: ['Tap a shared screen on your phone to show or hide player controls.'] },
    voiceDuration,
    easierAttachments,
    compactSharing,
    sharperSharing,
    usabilityRelease,
    { version: '1.5.10', notes: [speechPriority] },
    { version: '1.5.8', notes: ['The screen picker opens sooner, even when your connection is slow.'] },
    { version: '1.5.7', notes: ['On a weak connection, screen shares can switch to smaller video while keeping voice clear.', 'Find old messages with search, reply links, and pins.', 'Drafts stay put when you edit or cancel a reply. Chats catch up more reliably after a weak connection.', 'Invitations are easier to accept on a phone.'] },
    { version: '1.5.4', notes: [reliableConnections, strongerMicrophone, quickerTalk, louderCues, 'Choose where to save chat attachments in supported browsers.'] },
    clearerSettings,
    organizedSettings,
    adaptiveStream,
    weakStream,
    streamUpdate,
    gameRefresh,
    memberMenu,
    memberVisibility,
    { version: '1.4.3', notes: [...connectionChanges, 'The web app loads fewer files when you first open it.', 'Calls give speech priority when your connection gets weak.'] },
    { version: '1.4.1', notes: ['Open Music from the voice controls and paste an audio link right in the player.'] },
    { version: '1.4.0', notes: ['Listen to music together in voice and set your own listening volume.'] },
  ],
  Android: [
    { version: '3.0.6', notes: ['Update status now remembers a downloaded update when you switch to mobile data.'] },
    { version: '3.0.5', notes: ['Back now closes the current menu first. The navigation bar highlights your active section.'] },
    { version: '3.0.0', notes: ['Improved call reliability, message handling and recovery after connection changes.'] },
    { version: '2.10.3', notes: v283Notes },
    { version: '2.10.2', notes: ['Adjust voice activation in Audio. Inbox shows direct messages and channel mentions.'] },
    { version: '2.10.1', notes: ['Share text, links and files to Dorham from other apps.'] },
    { version: '2.10.0', notes: ['Request control while watching a Windows share. The sharer chooses who can help and can stop at any time.'] },
    { version: '2.9.1', notes: ['Built-in voice previews now play locally if the network fails.'] },
    { version: '2.9.0', notes: v270Notes },
    { version: '2.8.4', notes: previewNotes },
    { version: '2.8.3', notes: ['Preview each local voice in Settings → Speech voices. Choose Khadijah for the original voice.'] },
    { version: '2.8.2', notes: dorhamTtsNotes },
    dorham232, dorham231, dorham230, dorham220, dorham214,
    dorham213,
    dorham212,
    dorham211,
    dorham210,
    dorham203,
    { version: '2.0.2', notes: ['Completely rebuilt the Android mobile layout for Discord 2.0: full-width chat, clean slide-out server and channel drawer, Discord-style bottom navigation, pill message composer, and polished voice/call controls.'] },
    dorham201,
    dorham200,
    { version: '1.6.6', notes: ['Tap a shared screen on your phone to show or hide player controls.'] },
    voiceDuration,
    easierAttachments,
    compactSharing,
    sharperSharing,
    usabilityRelease,
    { version: '1.5.11', notes: ['Watch screen shares with chat below in portrait or beside the stream in landscape. Rotate your phone without closing the stream.'] },
    { version: '1.5.10', notes: [stickySpeech, speechPriority] },
    { version: '1.5.7', notes: ['On a weak connection, screen shares can switch to smaller video while keeping voice clear.', 'Save files while you move between chats, and open them from Downloads when they finish.', 'Share a photo from your phone directly to Dorham.', 'Test notifications from Settings and see when background notifications need attention.', 'Find old messages with search, reply links, and pins.'] },
    { version: '1.5.6', notes: ['Save chat photos and videos directly to your gallery or keep them as files.', 'Open photos and videos full screen and pinch or double-tap to zoom.'] },
    { version: '1.5.5', notes: ['Tap + in chat to share photos and videos from Gallery or browse your files. You can pick up to four attachments at once.'] },
    { version: '1.5.4', notes: [louderCues, downloadLocation] },
    clearerSettings,
    organizedSettings,
    adaptiveStream,
    weakStream,
    streamUpdate,
    gameRefresh,
    memberMenu,
    memberVisibility,
    { version: '1.4.3', notes: [...connectionChanges, 'Short interruptions during sign-in renewal are less likely to sign you out.', 'Screen sharing slows down when your call needs more bandwidth.'] },
    { version: '1.4.1', notes: ['Find Music in the voice controls and play a link from the player.'] },
    { version: '1.4.0', notes: ['Listen to Dorham Music with friends in a voice channel.'] },
  ],
  Windows: [
    { version: '3.0.7', notes: ['Voice and direct calls recover after brief outages. Channels refresh on reconnect. More people can share screens at once.'] },
    { version: '3.0.6', notes: ['Updates retry after a connection loss. Automatic restarts wait until the window is in front. Older installers are removed.'] },
    { version: '3.0.5', notes: ['Retry voice by selecting the channel again. Go back with Escape and right-click members for moderation shortcuts.'] },
    { version: '3.0.4', notes: ['Remove from server and Disconnect now work independently in Manage member.'] },
    { version: '3.0.3', notes: ['Screen sharing can resume after a brief connection loss. Frozen video retries automatically.', 'Music is available again in voice channels.'] },
    { version: '3.0.2', notes: ['Open Friends to search contacts and see active voice rooms side by side.'] },
    { version: '3.0.1', notes: ['The sidebar now shows the installed Windows version.'] },
    { version: '3.0.0', notes: ['Improved call reliability, message handling and recovery after connection changes.'] },
    { version: '2.8.3', notes: v283Notes },
    { version: '2.8.2', notes: ['Adjust voice activation in Audio. Inbox shows direct messages and channel mentions.'] },
    { version: '2.8.1', notes: ['Attach any file type to a message.'] },
    { version: '2.8.0', notes: ['Request control while watching a Windows share. The sharer chooses who can help and can stop at any time.'] },
    { version: '2.7.1', notes: ['Speech previews now use a bounded cache and release old audio.'] },
    { version: '2.7.0', notes: v270Notes },
    { version: '2.6.11', notes: previewNotes },
    { version: '2.6.10', notes: ['Preview each local voice in Settings → Speech voices. Choose Khadijah for the original voice.'] },
    { version: '2.6.9', notes: dorhamTtsNotes },
    dorham232, dorham231, dorham230, dorham220, dorham214,
    dorham213,
    dorham212,
    dorham211,
    dorham210,
    dorham203,
    dorham201,
    dorham200,
    { version: '1.6.6', notes: ['Choose a voice overlay layout, shape, and size in Game Overlay settings. Preview your changes before applying them.'] },
    voiceDuration,
    { version: '1.6.4', notes: ['Dorham reopens with your last window size, position, and maximized state.'] },
    easierAttachments,
    compactSharing,
    sharperSharing,
    usabilityRelease,
    { version: '1.5.10', notes: [speechPriority] },
    { version: '1.5.9', notes: [stickySpeech] },
    { version: '1.5.8', notes: ['The screen picker opens sooner, even when your connection is slow.'] },
    { version: '1.5.7', notes: ['On a weak connection, screen shares can switch to smaller video while keeping voice clear.', 'Choose which display shows your voice overlay.', 'See exactly what sound is shared and stop sharing sound while keeping the video on.', 'Screen sharing can recover after a connection drop when the capture is still available.', 'Find old messages with search, reply links, and pins.'] },
    { version: '1.5.4', notes: [reliableConnections, strongerMicrophone, quickerTalk, louderCues, downloadLocation, 'Keep the game overlay compact by showing only people who are speaking.'] },
    { version: '1.5.3', notes: ["Windows screen sharing uses less memory bandwidth and follows quality changes during a share. You can select a minimized window if its application keeps drawing."] },
    { version: '1.5.2', notes: ['Windows screen sharing uses borderless capture and delivers frames while Dorham is in the background.'] },
    clearerSettings,
    organizedSettings,
    adaptiveStream,
    weakStream,
    { version: '1.4.8', notes: ['Share computer sound on Windows 10. The picker explains which sounds will be included before you share.'] },
    { ...streamUpdate, notes: [...streamUpdate.notes, 'The game overlay shows stream viewers and lets you change its opacity.'] },
    gameRefresh,
    memberMenu,
    memberVisibility,
    { version: '1.4.3', notes: [...connectionChanges, 'Short interruptions during sign-in renewal are less likely to sign you out.', 'Screen sharing slows down when your call needs more bandwidth.'] },
    { version: '1.4.1', notes: ['Find Music in the voice controls and play a link from the player.'] },
    { version: '1.4.0', notes: ['Listen to Dorham Music with friends in a voice channel.'] },
    { version: '1.3.1', notes: ['See live previews when choosing a window to share.'] },
  ],
};

export function releaseNotesFor(platform: Platform, version: string): string[] {
  return changes[platform].find(release => release.version === version)?.notes ?? ['Dorham was updated.'];
}

export { useUpdateNotice } from './update-notice';

export function WhatsNew({ initial }: { initial: Platform }) {
  const [platform, setPlatform] = useState<Platform>(initial);
  return <section className="settings-form" aria-label={t('What’s new')}>
    <div className="settings-categories" aria-label={t('Platform')}>{platforms.map(name => <button type="button" key={name} aria-pressed={platform === name} onClick={() => setPlatform(name)}>{t(name)}</button>)}</div>
    {changes[platform].map(release => <section key={release.version}><h3>{release.version}</h3><ul>{release.notes.map(note => <li key={note}>{t(note)}</li>)}</ul></section>)}
  </section>;
}
