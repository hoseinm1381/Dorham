//! Windows and mobile users can check platform changes without a web request.
use super::*;
const WEB: u8 = 1;
const ANDROID: u8 = 2;
const WINDOWS: u8 = 4;
const ALL: u8 = WEB | ANDROID | WINDOWS;
const CURRENT: &[&str] = &[
    "Voice and direct calls recover after brief outages. Channels refresh on reconnect. More people can share screens at once.",
];
const V306: &[&str] = &[
    "Updates retry after a connection loss. Automatic restarts wait until the window is in front. Older installers are removed.",
];
const V305: &[&str] = &[
    "Retry voice by selecting the channel again. Go back with Escape and right-click members for moderation shortcuts.",
];
const V304: &[&str] =
    &["Remove from server and Disconnect now work independently in Manage member."];
const V303: &[&str] = &[
    "Screen sharing can resume after a brief connection loss. Frozen video retries automatically.",
    "Music is available again in voice channels.",
];
const V302: &[&str] = &["Open Friends to search contacts and see active voice rooms side by side."];
const V301: &[&str] = &["The sidebar now shows the installed Windows version."];
const V300: &[&str] = &[
    "Redesigned Discord-style Audio settings with a live orange/green dB input sensitivity meter and smooth voice gate.",
    "Redesigned grouped Inbox showing direct messages and channel mentions, plus more reliable speaking indicators and gentler Strong noise removal.",
];
const V282: &[&str] = &[
    "Adjust voice activation in Audio. Inbox shows direct messages and channel mentions.",
    "Attach any file type to a message.",
];
const V280: &[&str] = &[
    "Request control while watching a Windows share. The sharer chooses who can help and can stop at any time.",
];
const V271: &[&str] = &["Speech previews now use a bounded cache and release old audio."];
const V270: &[&str] = &[
    "Backend-driven speech voices & previews so new voices appear automatically without client updates.",
    "Redesigned Server & Channel settings workspace and reworked one-screen Soundboard with custom icons, clear + Add sound button, and quick dock access.",
];
const POPUP_2611: &[&str] = &[
    "Everyone was reset to Khadijah. Use the popup or Settings → Speech voices to preview and pick your voice.",
];
const PREVIEW_2610: &[&str] =
    &["Preview speech voices before choosing one. Select Khadijah for the original voice."];
const ORIGINAL_TTS: &[&str] = &[
    "New selectable TTS voices powered by Pocket-TTS ONNX — Female (default), Male, bilingual Khadijah (FA/EN), and Seyed Mohamad (Fake).",
    "English words inside Persian messages are automatically spoken smoothly by Khadijah, retiring Piper.",
    "Open Settings → Speech voices anytime to switch your voice.",
];
const FILTERS: &[&str] = &[
    "Standard uses RNNoise. Strong loads DeepFilterNet3 when needed.",
    "Screen sharing reduces video frame rate to protect sound on weak connections.",
];
const AVATARS: &[&str] =
    &["Choose a profile picture from a compact grid or upload your own at the top."];
const MIC: &[&str] = &[
    "Your mic stays on or off when you leave, rejoin or switch voice channels. Push to talk still requires a fresh press.",
];
const TRAY: &[&str] =
    &["Closing the window now keeps Dorham in the tray by default. Change this in Startup & tray."];
const SOUNDS: &[&str] =
    &["Play 30 new sounds and manage 16 custom sounds per server from the soundboard."];
const AUDIO: &[&str] = &[
    "Try your mic privately and adjust noise removal, clarity and extra volume in Voice & audio.",
    "Group servers into folders and use Ctrl+K to find people, spaces and settings.",
    "Choose the original or a smaller image before uploading, and play supported videos in chat.",
    "Choose a screen sharing preset, adjust bandwidth and control a stream from the Mini Player.",
    "Windows now stops your share when you lock your PC or put it to sleep.",
];
const MEMBER_MENUS: &[&str] = &[
    "Right-click a voice tile or a name for quick actions and volume.",
    "Find Shortcuts, Voice overlay and Updates directly in Settings.",
    "Adjust your microphone and speakers with sliders in Voice & audio.",
];
const ORIGINAL_WINDOWS: &[&str] = &[
    "The Windows app now uses Rust and GPUI.",
    "Dorham keeps your sign-in on this PC when your connection drops.",
    "Choose a layout, theme and text size in Appearance.",
    "Review signed-in devices and create recovery codes in Account & security.",
];
impl Desktop {
    fn changes_for(
        &self,
        version: &'static str,
        notes: &'static [&'static str],
        installed: bool,
    ) -> Div {
        let mut d = column()
            .gap_1()
            .py_2()
            .px_3()
            .flex_none()
            .when(installed, |d| d.bg(rgb(0x282b3c)).rounded_lg().py_3())
            .child(
                row()
                    .flex_wrap()
                    .child(heading(version))
                    .when(installed, |d| {
                        d.child(label(self.tr("Installed")).text_color(rgb(0x7de3bd)))
                    }),
            );
        for &note in notes {
            d = d.child(
                row()
                    .items_start()
                    .child(
                        div()
                            .mt(px(8.))
                            .size(px(5.))
                            .rounded_full()
                            .flex_none()
                            .bg(rgb(0x939dff)),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .text_sm()
                            .text_color(rgb(0xd0d5e5))
                            .child(self.tr(note)),
                    ),
            );
        }
        d
    }
    pub(super) fn updates_body(&self, cx: &Context<Self>) -> Div {
        let p = &self.panel;
        let platform = match text(&p.choices, "platform") {
            "Web" => WEB,
            "Android" => ANDROID,
            _ => WINDOWS,
        };
        let mut d = column().gap_2().child(p.select(
            "platform",
            &[
                ("Web", self.tr("Web")),
                ("Android", self.tr("Android")),
                ("Windows", self.tr("Windows")),
            ],
            cx,
        ));
        if platform == WINDOWS {
            d = d
                .child(self.changes_for(env!("CARGO_PKG_VERSION"), CURRENT, true))
                .child(row().child(
                    chip("open-speech-voices", self.tr("Choose speech voice"), false).on_click(
                        cx.listener(|v, _, w, cx| v.settings_to("settings-speech", w, cx)),
                    ),
                ));
            let credits = p.choices["notices"] == true;
            d = d.child(row().child(
                chip("audio-licenses", self.tr("Audio software credits"), credits).on_click(
                    cx.listener(move |v, _, _, cx| {
                        v.panel.choices["notices"] = json!(!credits);
                        cx.notify();
                    }),
                ),
            ));
            if credits {
                d = d.child(
                    column()
                        .child(label("DeepFilterNet3 · 0.5.6"))
                        .child(div().text_xs().child(include_str!(
                            "../../vendor/DeepFilterNet-0.5.6/libDF/LICENSE-MIT"
                        )))
                        .child(label("nnnoiseless · 0.5.2"))
                        .child(
                            div()
                                .text_xs()
                                .child(include_str!("../../nnnoiseless-LICENSE.txt")),
                        ),
                );
            }
        }
        for &(mask, version, notes) in HISTORY {
            if mask & platform != 0 {
                d = d
                    .child(self.changes_for(version, notes, false))
                    .child(separator());
            }
        }
        d
    }
}
#[cfg(test)]
mod tests {
    use super::{ANDROID, HISTORY, WEB, WINDOWS};
    #[test]
    fn no_duplicate_release_on_any_platform() {
        for platform in [WEB, ANDROID, WINDOWS] {
            let mut versions = std::collections::BTreeSet::new();
            for &(mask, v, notes) in HISTORY {
                if mask & platform == 0 {
                    continue;
                }
                assert!(!notes.is_empty());
                assert!(versions.insert(v));
            }
            assert!(versions.contains("2.2.0"));
            assert_eq!(versions.contains("2.3.1"), platform != WEB);
            assert_eq!(versions.contains("1.6.4"), platform == WINDOWS);
            for version in ["2.5.0", "2.5.1", "2.5.2", "2.5.3"] {
                assert_eq!(versions.contains(version), platform == WINDOWS);
            }
            assert!(versions.contains("3.0.5"));
            if platform == WINDOWS {
                assert!(!versions.contains(env!("CARGO_PKG_VERSION")));
            } else {
                assert!(versions.contains("3.0.6"));
            }
            assert!(versions.len() >= 30);
        }
    }
}

// Windows releases followed by the shared platform history from apps/web/src/WhatsNew.tsx.
const HISTORY: &[(u8, &str, &[&str])] = &[
    (
        WEB,
        "3.0.7",
        &[
            "Mute takes effect during reconnection. Frozen streams retry automatically. More people can share screens at once.",
        ],
    ),
    (
        WEB,
        "3.0.6",
        &[
            "The saved app opens during temporary server outages. Downloads stay separate from the offline app.",
        ],
    ),
    (
        ANDROID,
        "3.0.6",
        &["Update status now remembers a downloaded update when you switch to mobile data."],
    ),
    (
        WEB,
        "3.0.5",
        &["Use Escape to step back through menus. Device checks are easier to find in Audio."],
    ),
    (
        ANDROID,
        "3.0.5",
        &[
            "Back now closes the current menu first. The navigation bar highlights your active section.",
        ],
    ),
    (WINDOWS, "3.0.6", V306),
    (WINDOWS, "3.0.5", V305),
    (WINDOWS, "3.0.4", V304),
    (WINDOWS, "3.0.3", V303),
    (WINDOWS, "3.0.2", V302),
    (WINDOWS, "3.0.1", V301),
    (WINDOWS, "3.0.0", V300),
    (
        WEB | ANDROID,
        "3.0.0",
        &["Improved call reliability, message handling and recovery after connection changes."],
    ),
    (WINDOWS, "2.8.2", V282),
    (WINDOWS, "2.8.0", V280),
    (WINDOWS, "2.7.1", V271),
    (WINDOWS, "2.7.0", V270),
    (WINDOWS, "2.6.11", POPUP_2611),
    (WINDOWS, "2.6.10", PREVIEW_2610),
    (WINDOWS, "2.6.9", ORIGINAL_TTS),
    (
        WINDOWS,
        "2.6.8",
        &["Fixed loud static in shared sound and improved stream reconnection."],
    ),
    (WINDOWS, "2.6.7", FILTERS),
    (WINDOWS, "2.6.4", AVATARS),
    (WINDOWS, "2.6.3", MIC),
    (WINDOWS, "2.6.2", TRAY),
    (WINDOWS, "2.6.1", SOUNDS),
    (WINDOWS, "2.6.0", AUDIO),
    (WINDOWS, "2.5.3", MEMBER_MENUS),
    (
        WINDOWS,
        "2.5.2",
        &[
            "Follow update progress at the top of the window and restart automatically when idle.",
            "Listen for people joining and leaving voice, and share at 480p and 15 fps.",
        ],
    ),
    (
        WINDOWS,
        "2.5.1",
        &["Set Caps Lock and numpad shortcuts. Find recent direct messages first."],
    ),
    (WINDOWS, "2.5.0", ORIGINAL_WINDOWS),
    (
        ANDROID | WINDOWS,
        "2.3.1",
        &[
            "Check connection details or switch routes from your profile bar.",
            "The connection timer stays hidden for the first 2.5 seconds.",
        ],
    ),
    (
        ANDROID | WINDOWS,
        "2.3.0",
        &[
            "Dorham tries a backup connection if the main server is unreachable.",
            "Minimize the connection timer while you wait.",
        ],
    ),
    (
        ALL,
        "2.2.0",
        &[
            "Open the inbox to catch up, switch chats, manage alerts and follow transfers.",
            "Return to your reading position and search settings in English or Persian.",
            "Check your voice connection and live share quality from the call controls.",
        ],
    ),
    (
        ALL,
        "2.1.4",
        &[
            "Call tiles fill the space as people join, leave, or open chat.",
            "See a blurred snapshot of a live share before choosing to watch. You can turn it off in sharing settings.",
            "When Dorham cannot open your microphone, the help button explains the problem and how to fix it.",
        ],
    ),
    (
        ALL,
        "2.1.3",
        &[
            "Adjust quality while live. On web and Windows, you can also change the shared screen or window.",
            "Screen video starts more gently to leave bandwidth for voice.",
        ],
    ),
    (
        ALL,
        "2.1.2",
        &[
            "The call grid expands when you close voice chat and makes room smoothly when you open it.",
            "The call toolbar is simpler, and advanced sharing controls are grouped under LIVE.",
        ],
    ),
    (
        ALL,
        "2.1.1",
        &[
            "Screen shares open in Focus with a larger player. Switch to Grid to watch streams side by side.",
            "Hide the participant strip for more room, or choose another stream from Screen shares.",
            "Hover over a stream on desktop or tap it on mobile to reveal player controls.",
        ],
    ),
    (
        ALL,
        "2.1.0",
        &[
            "Open a dedicated call view with Grid and Focus in the Discord-style layout or a compact list in Legacy.",
            "See occupied voice channels, watch directly from a LIVE badge, and see who is watching each stream in your room.",
            "Choose which stream to replace in multiview. Open voice chat and adjust voice and stream volume independently.",
            "Return to your call from the dock and keep your focused stream in the Mini Player when browsing another server.",
        ],
    ),
    (
        ALL,
        "2.0.3",
        &[
            "Everyone in a voice channel can now freely control the Music Bot without DJ restrictions.",
            "Added an Update popup and a Cancel / Disable Auto-Update option on Windows and Android.",
            "Improved Windows app branding in Task Manager and audio mixer.",
        ],
    ),
    (
        ANDROID,
        "2.0.2",
        &[
            "Completely rebuilt the Android mobile layout for Discord 2.0: full-width chat, clean slide-out server and channel drawer, Discord-style bottom navigation, pill message composer, and polished voice/call controls.",
        ],
    ),
    (
        ALL,
        "2.0.1",
        &[
            "Fixed user profile popout layout so avatars, action buttons, and roles display cleanly without overlapping the banner.",
            "Refined voice stage, screen sharing cards, mini player, composer, and unread indicators to match Discord’s modern style.",
        ],
    ),
    (
        ALL,
        "2.0.0",
        &[
            "Brand-new Discord-style 2.0 interface with Dark, Ash, Onyx, and Light themes, plus a setting to switch back to the Legacy UI anytime.",
            "Organize servers with Server Folders and group server channels into collapsible Channel Categories.",
            "Chat inside every voice channel with dedicated Voice Text Chat, floating User Profile Popouts, and a Discord-style Friends & Active Now home.",
        ],
    ),
    (
        WEB | ANDROID,
        "1.6.6",
        &["Tap a shared screen on your phone to show or hide player controls."],
    ),
    (
        WINDOWS,
        "1.6.6",
        &[
            "Choose a voice overlay layout, shape, and size in Game Overlay settings. Preview your changes before applying them.",
        ],
    ),
    (
        ALL,
        "1.6.5",
        &[
            "See how long an active voice channel has been going. The timer clears when everyone leaves.",
        ],
    ),
    (
        WINDOWS,
        "1.6.4",
        &["Dorham reopens with your last window size, position, and maximized state."],
    ),
    (
        ALL,
        "1.6.3",
        &[
            "Drop files anywhere in a chat on web or Windows, then review them before sending.",
            "Cancel file uploads while they’re in progress.",
        ],
    ),
    (
        ALL,
        "1.6.2",
        &[
            "Screen share controls fit in a compact toolbar, leaving more room for the stream.",
            "Choose screen share presets in a shorter setup dialog.",
        ],
    ),
    (
        ALL,
        "1.6.1",
        &[
            "On weak connections, Dorham sends fewer frames to keep text readable.",
            "Everyone can choose 1080p at 30 FPS for screen sharing.",
        ],
    ),
    (
        ALL,
        "1.6.0",
        &[
            "Keep watching a screen share in the mini player while you browse Dorham.",
            "Move a voice call to the device you are using.",
            "Allow live pointers so viewers can show where they are pointing.",
        ],
    ),
    (
        ANDROID,
        "1.5.11",
        &[
            "Watch screen shares with chat below in portrait or beside the stream in landscape. Rotate your phone without closing the stream.",
        ],
    ),
    (
        WEB | WINDOWS,
        "1.5.10",
        &["Spoken messages get priority over video and downloads when your connection is slow."],
    ),
    (
        ANDROID,
        "1.5.10",
        &[
            "The TTS checkbox stays checked after you send a message.",
            "Spoken messages get priority over video and downloads when your connection is slow.",
        ],
    ),
    (
        WINDOWS,
        "1.5.9",
        &["The TTS checkbox stays checked after you send a message."],
    ),
    (
        WEB | WINDOWS,
        "1.5.8",
        &["The screen picker opens sooner, even when your connection is slow."],
    ),
    (
        WEB,
        "1.5.7",
        &[
            "On a weak connection, screen shares can switch to smaller video while keeping voice clear.",
            "Find old messages with search, reply links, and pins.",
            "Drafts stay put when you edit or cancel a reply. Chats catch up more reliably after a weak connection.",
            "Invitations are easier to accept on a phone.",
        ],
    ),
    (
        ANDROID,
        "1.5.7",
        &[
            "On a weak connection, screen shares can switch to smaller video while keeping voice clear.",
            "Save files while you move between chats, and open them from Downloads when they finish.",
            "Share a photo from your phone directly to Dorham.",
            "Test notifications from Settings and see when background notifications need attention.",
            "Find old messages with search, reply links, and pins.",
        ],
    ),
    (
        WINDOWS,
        "1.5.7",
        &[
            "On a weak connection, screen shares can switch to smaller video while keeping voice clear.",
            "Choose which display shows your voice overlay.",
            "See exactly what sound is shared and stop sharing sound while keeping the video on.",
            "Screen sharing can recover after a connection drop when the capture is still available.",
            "Find old messages with search, reply links, and pins.",
        ],
    ),
    (
        ANDROID,
        "1.5.6",
        &[
            "Save chat photos and videos directly to your gallery or keep them as files.",
            "Open photos and videos full screen and pinch or double-tap to zoom.",
        ],
    ),
    (
        ANDROID,
        "1.5.5",
        &[
            "Tap + in chat to share photos and videos from Gallery or browse your files. You can pick up to four attachments at once.",
        ],
    ),
    (
        WEB,
        "1.5.4",
        &[
            "Stay signed in when your connection drops and pick up where you left off.",
            "Strong noise removal filters more game and background sound. It uses more CPU, and you can switch to Standard in Audio settings.",
            "Push to talk responds as soon as you press the key and gives you half a second to finish after you let go.",
            "Notification sounds are louder. Change the volume in Notifications.",
            "Choose where to save chat attachments in supported browsers.",
        ],
    ),
    (
        ANDROID,
        "1.5.4",
        &[
            "Notification sounds are louder. Change the volume in Notifications.",
            "Choose where to save chat attachments in Storage & Downloads.",
        ],
    ),
    (
        WINDOWS,
        "1.5.4",
        &[
            "Stay signed in when your connection drops and pick up where you left off.",
            "Strong noise removal filters more game and background sound. It uses more CPU, and you can switch to Standard in Audio settings.",
            "Push to talk responds as soon as you press the key and gives you half a second to finish after you let go.",
            "Notification sounds are louder. Change the volume in Notifications.",
            "Choose where to save chat attachments in Storage & Downloads.",
            "Keep the game overlay compact by showing only people who are speaking.",
        ],
    ),
    (
        WINDOWS,
        "1.5.3",
        &[
            "Windows screen sharing uses less memory bandwidth and follows quality changes during a share. You can select a minimized window if its application keeps drawing.",
        ],
    ),
    (
        WINDOWS,
        "1.5.2",
        &[
            "Windows screen sharing uses borderless capture and delivers frames while Dorham is in the background.",
        ],
    ),
    (
        ALL,
        "1.5.1",
        &[
            "Assign member tags and custom roles from the same screen.",
            "Scan and edit channels in a more compact list.",
            "Preview five refreshed themes in Appearance.",
            "Find Voice input & hotkeys at the top of Audio settings.",
        ],
    ),
    (
        ALL,
        "1.5.0",
        &[
            "Find account and server settings in organized sections. On phones, open each section from the settings list.",
            "Restoring a role’s speaking permission now lets members talk again during the call.",
        ],
    ),
    (
        ALL,
        "1.4.10",
        &[
            "Screen shares adjust picture quality as your connection changes. Sharing uses one video upload.",
        ],
    ),
    (
        ALL,
        "1.4.9",
        &[
            "Screen shares switch to lower quality when your connection is weak, so you can keep watching.",
        ],
    ),
    (
        WINDOWS,
        "1.4.8",
        &[
            "Share computer sound on Windows 10. The picker explains which sounds will be included before you share.",
        ],
    ),
    (
        WEB | ANDROID,
        "1.4.7",
        &[
            "See who is watching while you share your screen.",
            "Choose 30 FPS for 1080p sharing when a slot is available.",
            "Choose from four new color palettes in Appearance.",
        ],
    ),
    (
        WINDOWS,
        "1.4.7",
        &[
            "See who is watching while you share your screen.",
            "Choose 30 FPS for 1080p sharing when a slot is available.",
            "Choose from four new color palettes in Appearance.",
            "The game overlay shows stream viewers and lets you change its opacity.",
        ],
    ),
    (
        ALL,
        "1.4.6",
        &[
            "Find games by category, follow clearer turns and results, and adjust game sound while you play.",
        ],
    ),
    (
        ALL,
        "1.4.5",
        &[
            "Space owners can find Hide and Show in the member menu. Right-click a name or press and hold on a touchscreen.",
        ],
    ),
    (
        ALL,
        "1.4.4",
        &[
            "Space owners can hide people from the member list while keeping their access to voice and chat.",
        ],
    ),
    (
        WEB,
        "1.4.3",
        &[
            "Recent chats open from this device on a weak connection.",
            "Messages you send offline go through when you reconnect.",
            "Pause and resume large file transfers.",
            "Manage saved messages and media in Storage & Downloads.",
            "The simpler music player puts links, search, and the queue within easy reach.",
            "The web app loads fewer files when you first open it.",
            "Calls give speech priority when your connection gets weak.",
        ],
    ),
    (
        ANDROID | WINDOWS,
        "1.4.3",
        &[
            "Recent chats open from this device on a weak connection.",
            "Messages you send offline go through when you reconnect.",
            "Pause and resume large file transfers.",
            "Manage saved messages and media in Storage & Downloads.",
            "The simpler music player puts links, search, and the queue within easy reach.",
            "Short interruptions during sign-in renewal are less likely to sign you out.",
            "Screen sharing slows down when your call needs more bandwidth.",
        ],
    ),
    (
        WEB,
        "1.4.1",
        &["Open Music from the voice controls and paste an audio link right in the player."],
    ),
    (
        ANDROID | WINDOWS,
        "1.4.1",
        &["Find Music in the voice controls and play a link from the player."],
    ),
    (
        WEB,
        "1.4.0",
        &["Listen to music together in voice and set your own listening volume."],
    ),
    (
        ANDROID | WINDOWS,
        "1.4.0",
        &["Listen to Dorham Music with friends in a voice channel."],
    ),
    (
        WINDOWS,
        "1.3.1",
        &["See live previews when choosing a window to share."],
    ),
];
