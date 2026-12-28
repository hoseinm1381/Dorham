use super::*;
use std::sync::OnceLock;

/// Color roles used by the native conversation surface and appearance picker.
/// The legacy colors are shared with appearance.css. Keep an independent theme
/// selection for each layout so switching back restores the user's choice.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Palette {
    pub rail: u32,
    pub side: u32,
    pub main: u32,
    pub accent: u32,
    pub text: u32,
    pub muted: u32,
    pub active: u32,
    pub composer: u32,
    pub border: u32,
    pub panel: u32,
    pub light: bool,
}
const MODERN: &[(&str, &str)] = &[
    ("dark", "Dark"),
    ("ash", "Ash"),
    ("onyx", "Onyx"),
    ("light", "Light"),
];
const LEGACY: &[(&str, &str)] = &[
    ("default", "Dorham"),
    ("ocean", "Ocean"),
    ("forest", "Forest"),
    ("ember", "Ember"),
    ("dusk", "Dusk"),
    ("contrast", "High contrast"),
];
fn colors(legacy: bool, id: &str) -> Palette {
    let [
        rail,
        side,
        main,
        accent,
        text,
        muted,
        active,
        composer,
        border,
        panel,
    ] = if legacy {
        match id {
            "ocean" => [
                0x0b1520, 0x12222f, 0x192c3b, 0x91dbff, 0xedf7ff, 0xa8becf, 0x28455a, 0x10202d,
                0x344c5c, 0x203649,
            ],
            "forest" => [
                0x101911, 0x1a271e, 0x222f26, 0xc7e298, 0xeff7ee, 0xb2c6b4, 0x354736, 0x172219,
                0x3d4d40, 0x2a392f,
            ],
            "ember" => [
                0x1c1313, 0x2a1e20, 0x342729, 0xffc097, 0xfff2ec, 0xd4bbb5, 0x513638, 0x261b1c,
                0x584145, 0x3e2e31,
            ],
            "dusk" => [
                0x171320, 0x241d31, 0x2e253b, 0xf1b6eb, 0xf8effe, 0xcdbee0, 0x4c365a, 0x211a2d,
                0x50405f, 0x382c48,
            ],
            "contrast" => [
                0x090b11, 0x141721, 0x181c28, 0xffe18b, 0xffffff, 0xd5d9e6, 0x46432f, 0x0b0e17,
                0x69718a, 0x232837,
            ],
            _ => [
                0x10121a, 0x191c27, 0x202431, 0xc1b5ff, 0xeef0f8, 0xabb2c8, 0x2d3041, 0x151924,
                0x393e51, 0x252a39,
            ],
        }
    } else {
        match id {
            "ash" => [
                0x1c1d22, 0x23242a, 0x2b2d31, 0x5865f2, 0xf4f5f8, 0xb5bac1, 0x404249, 0x383a40,
                0x454750, 0x282a2f,
            ],
            "onyx" => [
                0x060608, 0x0d0d10, 0x121215, 0x5865f2, 0xf1f2fa, 0xa6aabb, 0x222327, 0x1b1b20,
                0x303036, 0x17171c,
            ],
            "light" => [
                0xe3e5e8, 0xf2f3f5, 0xffffff, 0x5865f2, 0x232428, 0x505664, 0xdde0e5, 0xebedef,
                0xd5d8df, 0xf3f4f7,
            ],
            _ => [
                0x121214, 0x1a1a1e, 0x202025, 0x5865f2, 0xf1f2fa, 0xa6aec3, 0x313135, 0x25262e,
                0x393a45, 0x202025,
            ],
        }
    };
    Palette {
        rail,
        side,
        main,
        accent,
        text,
        muted,
        active,
        composer,
        border,
        panel,
        light: !legacy && id == "light",
    }
}
pub(super) fn persian(key: &str) -> &str {
    static LABELS: OnceLock<HashMap<String, String>> = OnceLock::new();
    let translations = LABELS.get_or_init(|| {
        serde_json::from_str(include_str!("../../../web/src/locales/fa-IR.json"))
            .expect("Dorham Persian catalog")
    });
    if let Some(value) = translations.get(key) {
        return value.as_str();
    }
    match key {
        "Microphone privacy" => "دسترسی به میکروفون",
        "Default" => "پیش‌فرض",
        "Choose the original or a smaller image before uploading, and play supported videos in chat." => {
            "قبل از بارگذاری، تصویر اصلی یا نسخهٔ کم‌حجم را انتخاب کنید و ویدیوهای پشتیبانی‌شده را در گفتگو پخش کنید."
        }
        "Loading video…" => "در حال بارگیری ویدیو…",
        "Close video" => "بستن ویدیو",
        "No audio" => "بدون صدا",
        "Expand video" => "بزرگ کردن ویدیو",
        "Restore video" => "بازگرداندن اندازهٔ ویدیو",
        "Play video" => "پخش ویدیو",
        "Reconnect to play this video." => "برای پخش این ویدیو دوباره متصل شوید.",
        "Can’t play this video here. Save it and open it in a video player." => {
            "پخش این ویدیو در اینجا ممکن نیست. آن را ذخیره و در پخش‌کنندهٔ ویدیو باز کنید."
        }
        "The file changed. Remove it and attach it again." => {
            "فایل تغییر کرده است. آن را حذف و دوباره پیوست کنید."
        }
        "Set up later" => "بعداً تنظیم می‌کنم",
        "Save your recovery codes" => "کدهای بازیابی خود را ذخیره کنید",
        "Keep these codes somewhere safe. Each works once and is shown only now." => {
            "کدها را جای امنی نگه دارید. هر کد یک‌بار مصرف است و تنها اکنون نمایش داده می‌شود."
        }
        "Save recovery codes so you can reset a forgotten password." => {
            "برای بازنشانی رمز فراموش‌شده، کدهای بازیابی را ذخیره کنید."
        }
        "Try your mic privately and adjust noise removal, clarity and extra volume in Voice & audio." => {
            "در بخش صدا و مکالمه، میکروفون را خصوصی آزمایش و حذف نویز، وضوح و تقویت بیشتر را تنظیم کنید."
        }
        "Group servers into folders and use Ctrl+K to find people, spaces and settings." => {
            "سرورها را در پوشه‌ها گروه‌بندی کنید و با Ctrl+K افراد، سرورها و تنظیمات را پیدا کنید."
        }
        "Choose a screen sharing preset, adjust bandwidth and control a stream from the Mini Player." => {
            "کیفیت و پهنای باند اشتراک صفحه را انتخاب کنید و پخش را از پخش‌کنندهٔ کوچک کنترل کنید."
        }
        "Windows now stops your share when you lock your PC or put it to sleep." => {
            "با قفل شدن یا به خواب رفتن رایانه، اشتراک صفحه متوقف می‌شود."
        }
        "Audio software credits" => "مجوز نرم‌افزار پردازش صدا",
        "Windows sound settings" => "تنظیمات صدای ویندوز",
        "Private audio check" => "آزمایش خصوصی صدا",
        "Recording locally" => "در حال ضبط روی این دستگاه",
        "Playing locally" => "در حال پخش روی این دستگاه",
        "Record 5 seconds" => "ضبط ۵ ثانیه",
        "Tests pause call audio. Recordings stay on this PC until you close this page." => {
            "هنگام آزمایش، صدای تماس موقتاً قطع می‌شود. ضبط فقط تا بستن این صفحه روی دستگاه می‌ماند."
        }
        "Only you can hear this test. Call audio is paused." => {
            "فقط شما این آزمایش را می‌شنوید. صدای تماس موقتاً قطع است."
        }
        "Discard recording" => "حذف صدای ضبط‌شده",
        "Adjust the controls and play again to compare." => {
            "برای مقایسه، تنظیمات را تغییر دهید و دوباره پخش کنید."
        }
        "Fixed loud static in shared sound and improved stream reconnection." => {
            "نویز شدید صدای اشتراک‌گذاری برطرف شد و اتصال مجدد به پخش بهبود یافت."
        }
        "Shared audio packet loss" => "بسته‌های از دست رفتهٔ صدای اشتراک‌گذاری",
        "Standard uses RNNoise. Strong loads DeepFilterNet3 when needed." => {
            "حالت استاندارد از RNNoise استفاده می‌کند. حالت قوی در صورت نیاز DeepFilterNet3 را بارگذاری می‌کند."
        }
        "Screen sharing reduces video frame rate to protect sound on weak connections." => {
            "در اتصال ضعیف، نرخ فریم اشتراک‌گذاری صفحه برای حفظ کیفیت صدا کاهش می‌یابد."
        }
        "Strong mode filters more background noise and uses more CPU." => {
            "حالت قوی نویز بیشتری را حذف می‌کند و پردازنده را بیشتر به‌کار می‌گیرد."
        }
        "Extra volume" => "تقویت بیشتر صدا",
        "Allow playback up to 400%" => "امکان افزایش صدای پخش تا ۴۰۰٪",
        "Raise volume gradually. Speaker and individual volume multiply." => {
            "صدا را کم‌کم زیاد کنید. بلندی صدای بلندگو و هر فرد در هم ضرب می‌شوند."
        }
        "Applies to your speakers, individual voices and streams." => {
            "برای بلندگو، صدای هر فرد و پخش زنده کاربرد دارد."
        }
        "No sound data from this device." => "داده‌ای از این دستگاه صوتی دریافت نشد.",
        "The audio check stopped unexpectedly." => "آزمایش صدا به‌طور غیرمنتظره متوقف شد.",
        "The audio output did not respond." => "دستگاه پخش صدا پاسخ نداد.",
        "Fit entire screen" => "نمایش کل صفحه",
        "Fill and crop" => "پر کردن و برش",
        "Exit full screen" => "خروج از تمام‌صفحه",
        "Expand call" => "بزرگ کردن تماس",
        "Restore call layout" => "بازگشت به نمای تماس",
        "Show participants" => "نمایش شرکت‌کنندگان",
        "Hide participants" => "پنهان کردن شرکت‌کنندگان",
        "Reset volume to 100%" => "بازنشانی صدا به ۱۰۰٪",
        "Return to call" => "بازگشت به تماس",
        "Change" => "تغییر",
        "Chat" => "گفتگو",
        "Leave" => "خروج",
        "Mute for me" => "بی‌صدا برای من",
        "Unmute for me" => "فعال کردن صدا برای من",
        "The message and its attachments will be removed for everyone." => {
            "این پیام و پیوست‌هایش برای همه حذف می‌شوند."
        }
        "Voice & calls" => "صدا و تماس‌ها",
        "Shortcuts" => "میانبرها",
        "Voice overlay" => "پوشش صوتی بازی",
        "Startup & tray" => "راه‌اندازی و ناحیه اعلان",
        "Updates" => "به‌روزرسانی‌ها",
        "About Dorham" => "درباره دورهم",
        "Preferences" => "ترجیحات",
        "Account" => "حساب",
        "Changes saved." => "تغییرات ذخیره شد.",
        "Save or discard your changes before switching sections." => {
            "پیش از تغییر بخش، تغییرات را ذخیره یا لغو کنید."
        }
        "Discard changes" => "لغو تغییرات",
        "Save changes" => "ذخیره تغییرات",
        "Reset shortcuts" => "بازنشانی میانبرها",
        "Reset overlay" => "بازنشانی پوشش",
        "Show overlay during calls" => "نمایش پوشش هنگام تماس",
        "Active speakers only" => "فقط گویندگان فعال",
        "Use a windowed or borderless game." => "بازی را در حالت پنجره‌ای یا بدون حاشیه اجرا کنید.",
        "Refresh devices" => "تازه‌سازی دستگاه‌ها",
        "Selected device unavailable" => "دستگاه انتخاب‌شده در دسترس نیست",
        "Microphone processing" => "پردازش میکروفون",
        "Filter quiet sounds" => "حذف صداهای ضعیف",
        "Levels" => "سطح صدا",
        "Reset input gain to 100%" => "بازنشانی تقویت صدای ورودی به ۱۰۰٪",
        "Right-click a voice tile or a name for quick actions and volume." => {
            "برای دسترسی سریع به گزینه‌ها و تنظیم صدا، روی کاشی تماس یا نام کاربر راست‌کلیک کنید."
        }
        "Find Shortcuts, Voice overlay and Updates directly in Settings." => {
            "از بخش تنظیمات مستقیماً به میانبرها، پوشش صوتی بازی و به‌روزرسانی‌ها بروید."
        }
        "Adjust your microphone and speakers with sliders in Voice & audio." => {
            "در بخش صدا و مکالمه، میکروفون و بلندگوها را با نوار لغزنده تنظیم کنید."
        }
        "Follow update progress at the top of the window and restart automatically when idle." => {
            "پیشرفت به‌روزرسانی را بالای پنجره ببینید و هنگام بیکاری، برنامه را خودکار راه‌اندازی مجدد کنید."
        }
        "Listen for people joining and leaving voice, and share at 480p and 15 fps." => {
            "ورود و خروج افراد را با اعلان صوتی بشنوید و صفحه را با کیفیت ۴۸۰ و نرخ ۱۵ فریم بر ثانیه به اشتراک بگذارید."
        }
        "Set Caps Lock and numpad shortcuts. Find recent direct messages first." => {
            "کلید Caps Lock و کلیدهای عددی را به‌عنوان میانبر تنظیم کنید. جدیدترین گفتگوهای خصوصی در بالای فهرست قرار دارند."
        }
        "Preview unavailable" => "پیش‌نمایش در دسترس نیست",
        "Follow Dorham" => "همراه دورهم",
        "Classic" => "کلاسیک",
        "Pills" => "کپسولی",
        "Tiles" => "کاشی‌ها",
        "Round avatars" => "آواتارهای گرد",
        "Soft squares" => "مربع با گوشه‌های گرد",
        "Scale" => "مقیاس",
        "Opacity" => "کدری",
        "Top left" => "بالا چپ",
        "Top right" => "بالا راست",
        "Bottom left" => "پایین چپ",
        "Bottom right" => "پایین راست",
        "Position" => "موقعیت",
        "Display" => "نمایشگر",
        "Saved display disconnected. The overlay follows Dorham until it returns." => {
            "نمایشگر ذخیره‌شده قطع شده است. تا اتصال دوبارهٔ آن، پوشش همراه دورهم می‌ماند."
        }
        "Microphone mode" => "حالت میکروفون",
        "Open mic" => "میکروفون باز",
        "Push to talk" => "نگه داشتن برای صحبت",
        "Toggle to talk" => "فشردن برای صحبت",
        "Hold to speak" => "نگه داشتن برای صحبت",
        "Toggle microphone" => "تغییر وضعیت میکروفون",
        "Join muted. Release the shortcut to mute again." => {
            "با میکروفون خاموش وارد شوید. با رها کردن کلید، میکروفون دوباره خاموش می‌شود."
        }
        "Press to toggle your mic. Voice channels keep your last choice." => {
            "با فشردن کلید، میکروفون را روشن یا خاموش کنید. کانال‌های صوتی آخرین انتخاب شما را حفظ می‌کنند."
        }
        "Mute and deafen shortcuts" => "میانبرهای قطع میکروفون و صدای دریافتی",
        "Mute / unmute" => "قطع یا وصل میکروفون",
        "Deafen / undeafen" => "قطع یا وصل صدای دریافتی",
        "Global shortcuts · work in games and other apps" => {
            "میانبرهای سراسری در بازی‌ها و سایر برنامه‌ها"
        }
        "Press a key or combination now. Escape cancels." => {
            "یک کلید یا ترکیبی از کلیدها را فشار دهید. برای لغو، Escape بزنید."
        }
        "Shortcuts only work when Dorham is in focus." => {
            "میانبرها فقط وقتی پنجره دورهم فعال است کار می‌کنند."
        }
        "Click a shortcut to change it. Try Caps Lock, −, * or /. Numpad keys are separate." => {
            "برای تغییر میانبر روی آن کلیک کنید. از Caps Lock یا − و * و / استفاده کنید. کلیدهای عددی جدا هستند."
        }
        "Closing the window quits Dorham and disconnects voice." => {
            "بستن پنجره باعث خروج از دورهم و قطع تماس می‌شود."
        }
        "Your mic stays on or off when you leave, rejoin or switch voice channels. Push to talk still requires a fresh press." => {
            "هنگام خروج، ورود دوباره یا تغییر کانال صوتی، میکروفون روشن یا خاموش می‌ماند. برای صحبت با نگه داشتن کلید باید دوباره آن را فشار دهید."
        }
        "Closing the window now keeps Dorham in the tray by default. Change this in Startup & tray." => {
            "با بستن پنجره، دورهم به‌طور پیش‌فرض در ناحیه اعلان می‌ماند. این گزینه را در بخش راه‌اندازی و ناحیه اعلان تغییر دهید."
        }
        "During calls" => "هنگام تماس",
        "Always" => "همیشه",
        "Never" => "هرگز",
        "When hidden, Dorham stays connected. Right-click its tray icon to reopen, manage voice or quit." => {
            "دورهم هنگام پنهان شدن متصل می‌ماند. برای باز کردن، مدیریت صدا یا خروج، روی نماد آن کنار ساعت راست‌کلیک کنید."
        }
        "The tray icon is unavailable. Closing the window will quit Dorham." => {
            "نماد ناحیه اعلان در دسترس نیست. با بستن پنجره از دورهم خارج می‌شوید."
        }
        "Start Dorham when I sign in to Windows" => "اجرای دورهم هنگام ورود به ویندوز",
        "Copy diagnostics" => "کپی اطلاعات عیب‌یابی",
        "No names, messages or sign-in data." => "بدون نام، پیام یا اطلاعات ورود.",
        "Connection" => "اتصال",
        "Keep Dorham in the tray when I close the window" => {
            "با بستن پنجره، دورهم در ناحیه اعلان باقی بماند"
        }
        "Check and download automatically" => "بررسی و دانلود خودکار",
        "Install after a 30-second countdown when idle" => {
            "نصب در صورت بیکاری پس از شمارش معکوس ۳۰ ثانیه‌ای"
        }
        "Dorham verifies each download. Calls and transfers pause updates." => {
            "دورهم هر دانلود را بررسی می‌کند. تماس‌ها و انتقال فایل به‌روزرسانی را متوقف می‌کنند."
        }
        "Close settings to start the automatic restart countdown, or install now." => {
            "برای آغاز شمارش معکوس، تنظیمات را ببندید یا همین حالا نصب کنید."
        }
        "Pause download" => "توقف موقت دانلود",
        "Reconnect to the official Dorham server to check for updates." => {
            "برای بررسی به‌روزرسانی‌ها دوباره به سرور رسمی دورهم متصل شوید."
        }
        "Save your settings before restarting Dorham." => {
            "پیش از راه‌اندازی مجدد دورهم تنظیمات را ذخیره کنید."
        }
        "Updates pause during calls, transfers and pending messages." => {
            "هنگام تماس، انتقال فایل یا انتظار ارسال پیام، به‌روزرسانی متوقف می‌شود."
        }
        "Install and restart" => "نصب و راه‌اندازی مجدد",
        "Resume download" => "ادامه دانلود",
        "Download update" => "دانلود به‌روزرسانی",
        "Check for updates" => "بررسی به‌روزرسانی‌ها",
        "Dorham for Windows" => "دورهم برای ویندوز",
        "Settings" => "تنظیمات",
        "Save as…" => "ذخیره به نام…",
        "Copy codes" => "کپی کدها",
        "I saved my codes" => "کدها را ذخیره کردم",
        "If the selected route is unavailable, Dorham tries the other route automatically." => {
            "اگر مسیر انتخابی در دسترس نباشد، دورهم به‌طور خودکار مسیر دیگر را امتحان می‌کند."
        }
        "Mark as read" => "علامت‌گذاری به‌عنوان خوانده‌شده",
        "Reconnect to see new messages." => "برای دیدن پیام‌های جدید دوباره متصل شوید.",
        "Load more" => "نمایش بیشتر",
        "conversations" => "گفت‌وگو",
        "Mark all as read" => "همه را خوانده‌شده علامت بزن",
        "No matching conversations." => "گفت‌وگوی مطابقی پیدا نشد.",
        "NEW" => "جدید",
        "Read only" => "فقط خواندنی",
        "Messages must be 4,000 characters or fewer." => {
            "پیام می‌تواند حداکثر ۴۰۰۰ نویسه داشته باشد."
        }
        "SERVER INVITATION" => "دعوت‌نامهٔ سرور",
        "Server invitation" => "دعوت‌نامهٔ سرور",
        "You don’t have access to that conversation." => "به این گفت‌وگو دسترسی ندارید.",
        "You’re all caught up." => "همهٔ پیام‌ها را خوانده‌اید.",
        "No matching messages." => "پیام مطابقی پیدا نشد.",
        "The backup route was unavailable. Dorham reconnected directly." => {
            "مسیر پشتیبان در دسترس نبود. دورهم دوباره به‌صورت مستقیم متصل شد."
        }
        "The direct connection failed. Dorham switched to the backup route." => {
            "اتصال مستقیم برقرار نشد. دورهم از مسیر پشتیبان متصل شد."
        }
        "Chat server round trip on the fastest recent connection. Voice latency can differ." => {
            "زمان رفت‌وبرگشت تا سرور گفت‌وگو در سریع‌ترین اتصال اخیر است. تأخیر صدا ممکن است متفاوت باشد."
        }
        "Backup" => "پشتیبان",
        "Switch to backup" => "اتصال از مسیر پشتیبان",
        "Custom server" => "سرور سفارشی",
        "Reconnect" => "اتصال دوباره",
        "Show members" => "نمایش اعضا",
        "Hide members" => "پنهان کردن اعضا",
        "guest" => "مهمان",
        "Start a call" => "شروع تماس",
        "Welcome to {channel}" => "به {channel} خوش آمدید",
        "Attach files" => "پیوست فایل",
        "View transfers and limits" => "نمایش انتقال‌ها و محدودیت‌ها",
        "Enter to send · Shift + Enter for a new line" => {
            "برای ارسال Enter و برای خط تازه Shift + Enter را بزنید"
        }
        "{names} are typing…" => "{names} در حال نوشتن هستند…",
        "Several people are typing…" => "چند نفر در حال نوشتن هستند…",
        "Emoji" => "شکلک",
        "Offline · Saved messages are available. Reconnecting…" => {
            "آفلاین · پیام‌های ذخیره‌شده در دسترس‌اند. در حال اتصال دوباره…"
        }
        "Open chat without joining" => "باز کردن گفتگو بدون ورود به تماس",
        "TTS" => "خواندن متن",
        "Unmute TTS" => "فعال کردن صدای متن",
        "Mute TTS" => "قطع صدای متن",
        "Earlier messages" => "پیام‌های قبلی",
        "Loading messages…" => "در حال دریافت پیام‌ها…",
        "Create a server, join with an invite, or start a conversation." => {
            "یک سرور بسازید، با دعوت‌نامه بپیوندید یا گفت‌وگویی را شروع کنید."
        }
        "Reconnecting to voice. Please try again in a moment." => {
            "در حال اتصال دوباره به تماس صوتی هستید. کمی بعد دوباره تلاش کنید."
        }
        "Hold your push-to-talk shortcut to speak." => {
            "برای صحبت، کلید میان‌بر میکروفون را نگه دارید."
        }
        "Your microphone is muted by a moderator." => "ناظر میکروفون شما را قطع کرده است.",
        "You were deafened by a moderator." => "ناظر صدای دریافتی شما را قطع کرده است.",
        "Joining…" => "در حال پیوستن…",
        "Reconnecting…" => "اتصال دوباره…",
        "INCOMING CALL" => "تماس ورودی",
        "CALLING…" => "در حال تماس…",
        "Toggle participants" => "نمایش یا پنهان کردن افراد",
        "Grid view" => "نمای شبکه‌ای",
        "Toggle expanded view" => "تغییر نمای گسترده",
        "Minimize call" => "کوچک کردن تماس",
        "Speakers" => "بلندگوها",
        "Windows default" => "پیش‌فرض ویندوز",
        "Input gain" => "تقویت صدای ورودی",
        "Output volume" => "بلندی صدای خروجی",
        "Voice activation threshold" => "آستانهٔ فعال شدن میکروفون",
        "Automatic input level" => "تنظیم خودکار صدای ورودی",
        "Speak while deafened?" => "با صدای دریافتی قطع‌شده صحبت می‌کنید؟",
        "People in the room will hear you, but you won’t hear them. Your microphone stays muted until you agree." => {
            "افراد حاضر در اتاق صدای شما را می‌شنوند، اما شما صدای آن‌ها را نمی‌شنوید. میکروفون تا زمان تأیید شما خاموش می‌ماند."
        }
        "Enable microphone" => "روشن کردن میکروفون",
        "Open Windows Settings → Privacy & security → Microphone. Enable microphone access and desktop app access. In System → Sound, verify the input level and check that the correct device is enabled. Close apps using exclusive mode, then reselect your device in Dorham." => {
            "در تنظیمات ویندوز به بخش ‎Privacy & security → Microphone‎ بروید. دسترسی به میکروفون و دسترسی برنامه‌های دسکتاپ را فعال کنید. در ‎System → Sound‎ دستگاه ورودی و بلندی صدای آن را بررسی کنید. برنامه‌هایی را که از میکروفون به‌طور انحصاری استفاده می‌کنند ببندید و در دورهم دوباره میکروفون را انتخاب کنید."
        }
        "Audio settings" => "تنظیمات صدا",
        "Select a device or use your Windows defaults. Changes apply immediately." => {
            "یک دستگاه یا گزینهٔ پیش‌فرض ویندوز را انتخاب کنید. تغییرات بلافاصله اعمال می‌شوند."
        }
        "Done" => "تمام",
        "Sign out of Dorham?" => "از دورهم خارج می‌شوید؟",
        "This will remove your saved sign-in on this device." => {
            "با خروج، اطلاعات ورود ذخیره‌شده روی این دستگاه پاک می‌شود."
        }
        "Move call here?" => "تماس به این دستگاه منتقل شود؟",
        "Your other device will disconnect from the call. Your microphone and headphone preferences will follow you." => {
            "تماس در دستگاه دیگر قطع می‌شود. تنظیمات میکروفون و هدفون شما هم منتقل می‌شوند."
        }
        "Switch voice channels?" => "کانال صوتی عوض شود؟",
        "You will leave the current conversation and join the selected voice channel." => {
            "از گفت‌وگوی فعلی خارج می‌شوید و به کانال صوتی انتخاب‌شده می‌پیوندید."
        }
        "Switch channel" => "تغییر کانال",
        "Connecting to stream…" => "در حال اتصال به پخش زنده…",
        "Pointer" => "نشانگر",
        "{name} pointed at your share. Enable Preview to see where." => {
            "{name} به صفحهٔ شما اشاره کرد. برای دیدن محل اشاره، پیش‌نمایش را فعال کنید."
        }
        "A viewer" => "یکی از بینندگان",
        "Dorham · Mini Player" => "دورهم · پخش‌کنندهٔ کوچک",
        "Windows could not open the Mini Player." => "ویندوز نتوانست پخش‌کنندهٔ کوچک را باز کند.",
        "Preparing screen share" => "آماده‌سازی اشتراک صفحه",
        "Change source or quality" => "تغییر منبع یا کیفیت",
        "Share your screen" => "اشتراک صفحهٔ شما",
        "Preparing…" => "آماده‌سازی…",
        "Preview your screen" => "پیش‌نمایش صفحهٔ شما",
        "Disable viewer pointers" => "غیرفعال کردن نشانگر بینندگان",
        "Allow viewer pointers" => "اجازهٔ اشاره به بینندگان",
        "Cancel share" => "لغو اشتراک صفحه",
        "Choose a window or screen to share." => "برای اشتراک، یک پنجره یا صفحه را انتخاب کنید.",
        "Applications" => "برنامه‌ها",
        "Screens" => "نمایشگرها",
        "Refresh sources" => "تازه‌سازی فهرست",
        "Next page" => "صفحهٔ بعد",
        "Previous page" => "صفحهٔ قبل",
        "No capture sources here. Open an application and refresh, or choose Screens." => {
            "پنجره‌ای پیدا نشد. برنامه‌ای باز کنید و فهرست را تازه کنید یا «نمایشگرها» را انتخاب کنید."
        }
        " Minimized" => " کوچک‌شده",
        "QUALITY" => "کیفیت",
        "Quality" => "کیفیت",
        "Custom" => "سفارشی",
        "Sound" => "صدا",
        "Blurred preview" => "پیش‌نمایش تار",
        "SOUND" => "صدا",
        "No sound" => "بدون صدا",
        "Application" => "صدای برنامه",
        "System audio" => "صدای سیستم",
        "Restart sharing to change sound mode" => {
            "برای تغییر حالت صدا، اشتراک صفحه را از نو شروع کنید"
        }
        "Select a window on Windows 11" => "در ویندوز ۱۱ یک پنجره انتخاب کنید",
        "Blurred preview for this voice room" => "پیش‌نمایش تار برای این اتاق صوتی",
        "Go live" => "پخش زنده",
        "Change your screen" => "تغییر صفحهٔ اشتراکی",
        "Everyone watching will hear other apps, including notifications." => {
            "بینندگان صدای برنامه‌های دیگر و اعلان‌هایشان را هم می‌شنوند."
        }
        "All device output will be shared, including Dorham. Use headphones to prevent echo." => {
            "همهٔ صداهای دستگاه، از جمله صدای دورهم، پخش می‌شود. برای جلوگیری از اکو از هدفون استفاده کنید."
        }
        "No viewers yet" => "هنوز بیننده‌ای نیست",
        "Point on the stream" => "اشاره روی صفحهٔ اشتراکی",
        "Toggle fit or fill" => "تغییر بین نمایش کامل و پر کردن کادر",
        "Mini Player" => "پخش‌کنندهٔ کوچک",
        "Save data" => "مصرف کمتر",
        "Balanced" => "متعادل",
        "High quality" => "کیفیت بالا",
        "Full HD" => "فول اچ‌دی",
        "Bandwidth" => "پهنای باند",
        "30 fps is unavailable on this sharing slot." => {
            "در این نوبت اشتراک‌گذاری، نرخ ۳۰ فریم بر ثانیه در دسترس نیست."
        }
        "Server limit for video and shared sound: {rate} kbps" => {
            "سقف سرور برای تصویر و صدای اشتراکی {rate} کیلوبیت بر ثانیه است."
        }
        "Restart sharing to change bandwidth." => {
            "برای تغییر پهنای باند، اشتراک‌گذاری را دوباره شروع کنید."
        }
        "Restore stream" => "بازگشت به پخش",
        "No video yet. Check your connection or reopen the stream." => {
            "تصویری دریافت نشد. اتصال را بررسی کنید یا پخش را دوباره باز کنید."
        }
        "Video interrupted. Showing the last frame." => "پخش قطع شده است. آخرین تصویر را می‌بینید.",
        "Hide preview" => "پنهان کردن پیش‌نمایش",
        "Stop watching" => "پایان تماشا",
        "Video" => "تصویر",
        "Application sound" => "صدای برنامه",
        "System sound" => "صدای سیستم",
        "fps" => "فریم‌برثانیه",
        "Microphone unavailable." => "میکروفون در دسترس نیست.",
        "Microphone not found. Connect a microphone or choose another input." => {
            "میکروفون پیدا نشد. آن را وصل کنید یا ورودی دیگری انتخاب کنید."
        }
        "Audio output not found. Choose another speaker." => {
            "خروجی صدا پیدا نشد. بلندگوی دیگری انتخاب کنید."
        }
        "Windows denied microphone access. Allow desktop apps under Microphone privacy." => {
            "ویندوز اجازهٔ استفاده از میکروفون را نداد. در تنظیمات حریم خصوصی میکروفون، دسترسی برنامه‌های دسکتاپ را فعال کنید."
        }
        "Another app is using this microphone exclusively. Close it or disable exclusive mode." => {
            "برنامهٔ دیگری میکروفون را در اختیار گرفته است. آن برنامه را ببندید یا حالت انحصاری را غیرفعال کنید."
        }
        "Microphone audio stopped. Reconnecting automatically…" => {
            "صدای میکروفون قطع شد. در حال اتصال دوباره…"
        }
        "Microphone disconnected. Reconnect your input device or select another microphone." => {
            "ارتباط میکروفون قطع شد. آن را دوباره وصل کنید یا میکروفون دیگری انتخاب کنید."
        }
        "Unsupported microphone format. Choose another input." => {
            "قالب صدای میکروفون پشتیبانی نمی‌شود. ورودی دیگری انتخاب کنید."
        }
        "Unsupported speaker format. Select another output device." => {
            "قالب صدای بلندگو پشتیبانی نمی‌شود. خروجی دیگری انتخاب کنید."
        }
        "The selected window changed or closed. Pick a source again." => {
            "پنجرهٔ انتخابی تغییر کرد یا بسته شد. منبع را دوباره انتخاب کنید."
        }
        "Application sound requires an open window on Windows 11." => {
            "برای اشتراک صدای برنامه باید یک پنجره در ویندوز ۱۱ باز باشد."
        }
        "Restore the selected window before sharing." => {
            "پیش از اشتراک، پنجرهٔ انتخابی را از حالت کوچک‌شده خارج کنید."
        }
        "Windows could not capture that sound source. Check the program or choose No sound." => {
            "ویندوز نتوانست صدای این منبع را دریافت کند. برنامه را بررسی کنید یا «بدون صدا» را انتخاب کنید."
        }
        "Search settings" => "جستجوی تنظیمات",
        "Redesigned Discord-style Audio settings with a live orange/green dB input sensitivity meter and smooth voice gate." => {
            "بازطراحی تنظیمات صدا به سبک دیسکورد با نوار زنده نارنجی/سبز دسی‌بل برای حساسیت میکروفون و قطع نرم صدا."
        }
        "Redesigned grouped Inbox showing direct messages and channel mentions, plus more reliable speaking indicators and gentler Strong noise removal." => {
            "بازطراحی کارت‌های گروه‌بندی‌شده Inbox (فقط پیام‌های شخصی و پینگ‌ها)، بهبود چراغ سبز صحبت کردن و کیفیت بهتر حالت Strong نویزگیر."
        }
        "Backend-driven speech voices & previews so new voices appear automatically without client updates." => {
            "صداها و پیش‌نمایش‌ها از این پس به‌صورت پویا از سرور بارگیری می‌شوند تا صداهای جدید بدون نیاز به آپدیت کلاینت اضافه شوند."
        }
        "Redesigned Server & Channel settings workspace and reworked one-screen Soundboard with custom icons, clear + Add sound button, and quick dock access." => {
            "بازطراحی اساسی تنظیمات سرور و کانال‌ها و طراحی جدید Soundboard در یک صفحه با آیکون‌های اختصاصی، دکمه واضح افزودن صدا و دسترسی سریع در نوار تماس."
        }
        "Everyone was reset to Khadijah. Use the popup or Settings → Speech voices to preview and pick your voice." => {
            "صدای همه کاربران به خدیجه برگردانده شد. از پاپ‌آپ یا تنظیمات ← صداهای گفتار، پیش‌نمایش صداها را بشنوید و صدای دلخواهتان را انتخاب کنید."
        }
        "Preview speech voices before choosing one. Select Khadijah for the original voice." => {
            "قبل از انتخاب، نمونهٔ صداها را بشنوید. برای صدای قبلی، خدیجه را انتخاب کنید."
        }
        "Audio playback failed." => "پخش صدا ممکن نشد.",
        "Speech voices" => "صداهای گفتار",
        "Choose speech voice" => "انتخاب صدای گفتار",
        "Choose how Dorham reads your /tts messages. English words inside Persian messages are automatically spoken smoothly by Khadijah." => {
            "صدای پیام‌های گفتاری را انتخاب کنید. خدیجه واژه‌های انگلیسی میان متن فارسی را می‌خواند."
        }
        "Voice & audio" => "صدا و مکالمه",
        "Windows & overlay" => "ویندوز و پوشش بازی",
        "Windows & game overlay" => "ویندوز و پوشش بازی",
        "Windows settings" => "تنظیمات ویندوز",
        "Legacy" => "کلاسیک",
        "Discord layout" => "چیدمان دیسکورد",
        "Legacy layout" => "چیدمان کلاسیک",
        "Update password" => "تغییر گذرواژه",
        "Confirm new password" => "تکرار گذرواژه جدید",
        "Change password" => "تغییر گذرواژه",
        "Change language" => "تغییر زبان",
        "Pending messages" => "پیام‌های در انتظار",
        "Notification volume" => "بلندی صدای اعلان‌ها",
        "Windows notifications" => "اعلان‌های ویندوز",
        "Show sender and message preview" => "نمایش فرستنده و پیش‌نمایش پیام",
        "Sent an attachment." => "پیوستی فرستاد.",
        "Message sounds" => "صدای پیام‌ها",
        "Chat notifications" => "اعلان‌های گفتگو",
        "You have a new message." => "پیام جدیدی دارید.",
        "Resume alerts" => "فعال کردن اعلان‌ها",
        "Mute for" => "بی‌صدا برای",
        "Find a server or chat" => "یافتن سرور یا گفتگو",
        "Search by name" => "جستجو بر اساس نام",
        "All channels in this server" => "همه کانال‌های این سرور",
        "Chats follow the server setting unless you change them. Reset restores the default." => {
            "گفتگوها از تنظیمات سرور پیروی می‌کنند مگر اینکه آن‌ها را تغییر دهید. با بازنشانی به حالت پیش‌فرض برمی‌گردید."
        }
        "Show more" => "نمایش بیشتر",
        "Voice alerts" => "اعلان‌های صوتی",
        "Active sessions" => "نشست‌های فعال",
        "Device activity" => "فعالیت دستگاه",
        "Preview sound" => "پخش آزمایشی",
        "Privacy & blocked users" => "حریم خصوصی و کاربران مسدود",
        "View transfers" => "مشاهدهٔ انتقال‌ها",
        "Saved on this device" => "ذخیره شده روی این دستگاه",
        "Image cache" => "حافظهٔ موقت تصاویر",
        "Only offline copies in listed conversations are cleared. Drafts and queued messages stay on this device." => {
            "فقط نسخه‌های آفلاین گفت‌وگوهای فهرست‌شده پاک می‌شوند. پیش‌نویس‌ها و پیام‌های در صف روی دستگاه می‌مانند."
        }
        "Some cached messages were left untouched." => {
            "برخی پیام‌های ذخیره‌شده بدون تغییر باقی ماندند."
        }
        "Could not access this account’s cache." => "دسترسی به حافظهٔ موقت این حساب ممکن نشد.",
        "Could not save your storage settings." => "تنظیمات حافظه ذخیره نشد.",
        "Clear image previews" => "پاک کردن پیش‌نمایش تصاویر",
        "Your account, chats, drafts and pending messages stay on this device." => {
            "حساب، گفتگوها، پیش‌نویس‌ها و پیام‌های در انتظار شما در این دستگاه باقی می‌مانند."
        }
        "Language changes apply to your account on all devices." => {
            "تغییر زبان روی همهٔ دستگاه‌های این حساب اعمال می‌شود."
        }
        "Text channels" => "کانال‌های متنی",
        "Voice channels" => "کانال‌های صوتی",
        "Voice lounges" => "اتاق‌های صوتی",
        "TEXT CHANNELS" => "کانال‌های متنی",
        "VOICE CHANNELS" => "کانال‌های صوتی",
        "VOICE LOUNGES" => "اتاق‌های صوتی",
        "DIRECT MESSAGES" => "پیام‌های مستقیم",
        "IN THIS SPACE" => "اعضای این فضا",
        "ONLINE" => "آنلاین",
        "OFFLINE" => "آفلاین",
        "Online" => "آنلاین",
        "Offline" => "آفلاین",
        "Edit message" => "ویرایش پیام",
        "Search messages" => "جستجوی پیام‌ها",
        "Write a message" => "پیام بنویسید",
        "Retry now" => "تلاش مجدد",
        "Account settings" => "تنظیمات حساب",
        "Choose a picture" => "انتخاب تصویر",
        "Use previous picture" => "استفاده از تصویر قبلی",
        "Choose a profile picture from a compact grid or upload your own at the top." => {
            "از میان تصاویر کوچک‌تر عکس پروفایل خود را انتخاب کنید یا از بالای صفحه عکس دلخواهتان را بارگذاری کنید."
        }
        "New recovery codes" => "کدهای بازیابی جدید",
        "Setup code" => "کد راه‌اندازی",
        "Sign out everywhere" => "خروج از تمام دستگاه‌ها",
        "Reveal once" => "نمایش یک‌باره",
        "Sign out device" => "خروج از دستگاه",
        "Advanced" => "پیشرفته",
        "Administration" => "مدیریت",
        "Find an account" => "جستجوی حساب",
        "Find an emoji" => "جستجوی شکلک",
        "Close" => "بستن",
        "Back" => "بازگشت",
        "Remove" => "حذف",
        "Save" => "ذخیره",
        "Saved" => "ذخیره شد",
        "Unblock" => "رفع مسدودیت",
        "No blocked people." => "کسی را مسدود نکرده‌اید.",
        "To stop direct messages from someone, open their profile and choose Block direct messages." => {
            "برای جلوگیری از دریافت پیام خصوصی از یک کاربر، در نمایهٔ او «مسدود کردن پیام‌های خصوصی» را انتخاب کنید."
        }
        "Allow direct messages again?" => "دوباره اجازهٔ دریافت پیام خصوصی از این کاربر را می‌دهید؟",
        "Ask where to save" => "هر بار محل ذخیره را بپرس",
        "Open a chat image to load it. Dorham skips automatic previews." => {
            "با فعال‌کردن این گزینه، تصاویر گفتگو فقط هنگام بازکردن بارگیری می‌شوند."
        }
        "Image previews cleared." => "پیش‌نمایش تصاویر پاک شد.",
        "Some previews are still in use." => "برخی پیش‌نمایش‌ها هنوز در حال استفاده‌اند.",
        "Community Plus is required to edit this server’s branding." => {
            "برای تغییر ظاهر دعوت‌نامهٔ این سرور، کامیونیتی پلاس لازم است."
        }
        "Choose an available banner or remove the current banner." => {
            "یک بنر موجود را انتخاب کنید یا بنر فعلی را بردارید."
        }
        "Use up to 240 characters for the invitation." => {
            "متن دعوت‌نامه می‌تواند حداکثر ۲۴۰ نویسه باشد."
        }
        "Choose between 8 and 64 emoji slots." => {
            "تعداد جایگاه‌های شکلک را بین ۸ تا ۶۴ انتخاب کنید."
        }
        "Search activity" => "جستجو در رویدادها",
        "Find a server" => "جستجوی سرور",
        "Administrator access granted." => "دسترسی مدیریت فعال شد.",
        "Claim instance administration" => "فعال‌کردن مدیریت کل سامانه",
        "Only the operator setting up this Dorham instance needs this one-time code." => {
            "این کد یک‌بارمصرف فقط برای مدیر راه‌اندازی این سامانهٔ دورهم است."
        }
        "Community branding" => "ظاهر دعوت‌نامهٔ سرور",
        "No accounts on this page." => "حسابی در این صفحه نیست.",
        "No matching accounts on this page." => "حسابی با این مشخصات در این صفحه پیدا نشد.",
        "Previous 250" => "۲۵۰ مورد قبل",
        "matches" => "نتیجه",
        "Next 250" => "۲۵۰ مورد بعد",
        "Refresh" => "تازه‌سازی",
        "Banned" => "مسدود شده",
        "Share this password privately. The user must change it after signing in." => {
            "این گذرواژه را خصوصی ارسال کنید. کاربر باید پس از ورود آن را تغییر دهد."
        }
        "Latest" => "تازه‌ترین",
        "Older" => "قدیمی‌تر",
        "By" => "توسط",
        "No matching activity." => "رویدادی پیدا نشد.",
        "No matching servers." => "سروری پیدا نشد.",
        "No published banners are available." => "بنری منتشر نشده است.",
        "No banner" => "بدون بنر",
        "Invitation message" => "متن دعوت‌نامه",
        "Emoji slots (8–64)" => "جایگاه شکلک (۸ تا ۶۴)",
        "Administrator access is required." => "دسترسی مدیر کل لازم است.",
        "Enter the setup code for this instance." => "کد راه‌اندازی این سامانه را وارد کنید.",
        "The server did not return a temporary password." => "سرور گذرواژهٔ موقت را ارسال نکرد.",
        "This server is unavailable for branding." => {
            "تنظیم ظاهر دعوت‌نامه برای این سرور در دسترس نیست."
        }
        "The server did not confirm the change." => "سرور تغییر را تأیید نکرد.",
        "Can’t play a notification. Check the speaker selected in Audio settings." => {
            "صدای اعلان پخش نشد. بلندگوی انتخاب‌شده را در تنظیمات صدا بررسی کنید."
        }
        "Do not disturb silences incoming notifications. Microphone feedback still plays." => {
            "در حالت مزاحم نشوید، اعلان‌های ورودی بی‌صدا می‌شوند. صدای تغییر وضعیت میکروفون همچنان پخش می‌شود."
        }
        "Choose a supported language." => "یکی از زبان‌های موجود را انتخاب کنید.",
        "Choose a display name between 1 and 48 characters." => {
            "نام نمایشی باید بین ۱ تا ۴۸ نویسه باشد."
        }
        "Use up to 500 characters for your introduction." => {
            "برای معرفی خود حداکثر ۵۰۰ نویسه بنویسید."
        }
        "Installed" => "نصب‌شده",
        "Web" => "وب",
        "Android" => "اندروید",
        "Windows" => "ویندوز",
        "Use between 8 and 128 characters." => "بین ۸ تا ۱۲۸ نویسه وارد کنید.",
        "Passwords do not match." => "گذرواژه‌ها یکسان نیستند.",
        "No other devices" => "دستگاه دیگری متصل نیست",
        "Account registered." => "حساب ثبت شد.",
        "Use 3–32 letters, numbers or underscores." => {
            "از ۳ تا ۳۲ حرف انگلیسی، رقم یا زیرخط استفاده کنید."
        }
        "You’ll stay signed in here. Changing your password signs out your other devices." => {
            "با تغییر گذرواژه فقط دستگاه‌های دیگر از حساب خارج می‌شوند."
        }
        "Recovery codes remaining" => "کدهای بازیابی باقی‌مانده",
        "I’m ready to replace any existing recovery codes." => {
            "می‌خواهم کدهای جدید جایگزین همهٔ کدهای فعلی شوند."
        }
        "This will sign you out everywhere, including this device." => {
            "در همهٔ دستگاه‌ها، از جمله همین دستگاه، از حساب خارج می‌شوید."
        }
        "Enter your current password." => "گذرواژهٔ فعلی را وارد کنید.",
        "Confirm that you want to replace your recovery codes." => {
            "جایگزینی کدهای بازیابی را تأیید کنید."
        }
        "Use a question between 5 and 200 characters." => "پرسش باید بین ۵ تا ۲۰۰ نویسه باشد.",
        "Enter an answer up to 200 characters." => "پاسخ را با حداکثر ۲۰۰ نویسه وارد کنید.",
        "Could not read the new codes. Generate a new set before signing out." => {
            "خواندن کدهای جدید ممکن نشد. پیش از خروج دوباره کد بسازید."
        }
        "This disconnects the account from voice, signs out every device and prevents future sign-ins." => {
            "ارتباط صوتی قطع می‌شود، کاربر در همهٔ دستگاه‌ها از حساب خارج می‌شود و دیگر نمی‌تواند وارد شود."
        }
        "This allows the account to sign in again." => "کاربر دوباره می‌تواند وارد حساب شود.",
        "This disconnects the account from voice and signs out all its devices." => {
            "ارتباط صوتی کاربر قطع می‌شود و در همهٔ دستگاه‌ها از حساب خارج می‌شود."
        }
        "This signs out all devices and removes this account’s recovery codes and supporting question." => {
            "کاربر در همهٔ دستگاه‌ها از حساب خارج می‌شود و کدهای بازیابی و پرسش کمکی او پاک می‌شوند."
        }
        "Lower volume" => "کاهش بلندی صدا",
        "Raise volume" => "افزایش بلندی صدا",
        "Increase the volume to hear this preview." => {
            "برای شنیدن صدای آزمایشی، بلندی صدا را افزایش دهید."
        }
        "The Windows app now uses Rust and GPUI." => {
            "برنامهٔ ویندوز اکنون با Rust و GPUI اجرا می‌شود."
        }
        "Dorham keeps your sign-in on this PC when your connection drops." => {
            "با قطع اتصال، دورهم ورود شما را در این رایانه حفظ می‌کند."
        }
        "Choose a layout, theme and text size in Appearance." => {
            "چیدمان، پوسته و اندازهٔ متن را در تنظیمات ظاهر انتخاب کنید."
        }
        "Review signed-in devices and create recovery codes in Account & security." => {
            "در بخش حساب و امنیت، دستگاه‌های واردشده را بررسی کنید و کد بازیابی بسازید."
        }
        "Choose a new filename to save your recovery codes." => {
            "برای ذخیرهٔ کدهای بازیابی نام فایل دیگری انتخاب کنید."
        }
        "Use a .txt file to save your recovery codes." => {
            "برای ذخیرهٔ کدهای بازیابی یک فایل با پسوند ‎.txt انتخاب کنید."
        }
        "Could not save your recovery codes. Try a different folder." => {
            "ذخیرهٔ کدهای بازیابی ممکن نشد. پوشهٔ دیگری انتخاب کنید."
        }
        "Last active" => "آخرین فعالیت",
        "Set a question" => "تنظیم پرسش",
        "Change question" => "تغییر پرسش",
        "Register your guest account before signing out to avoid losing access." => {
            "برای حفظ دسترسی، پیش از خروج حساب مهمان خود را ثبت کنید."
        }
        "You will need your password to sign back in." => "برای ورود مجدد به گذرواژه نیاز دارید.",
        "You’ll stay signed in on this device." => "در این دستگاه در حساب خود می‌مانید.",
        "Password changed. Your other devices have been signed out." => {
            "گذرواژه تغییر کرد. دستگاه‌های دیگر از حساب خارج شدند."
        }
        "Device signed out." => "دستگاه از حساب خارج شد.",
        "Couldn’t open the Windows file picker." => "پنجرهٔ انتخاب فایل ویندوز باز نشد.",
        "Reconnect before changing a picture." => "برای تغییر تصویر ابتدا دوباره متصل شوید.",
        "Use a color such as #86e5bd." => "رنگ را به‌صورت کد شش‌رقمی مانند ‎#86e5bd وارد کنید.",
        "Banner" => "بنر",
        "Frame" => "قاب",
        "Edit profile" => "ویرایش نمایه",
        "Join voice" => "ورود به تماس صوتی",
        "Show call" => "نمایش تماس",
        "Open chat" => "باز کردن گفتگو",
        "Copy channel name" => "کپی نام کانال",
        "Edit channel" => "ویرایش کانال",
        "Invite people" => "دعوت افراد",
        "Channel unavailable" => "کانال در دسترس نیست",
        "Volume and member actions" => "تنظیم صدا و گزینه‌های عضو",
        "Manage member" => "مدیریت عضو",
        "View profile" => "نمایش نمایه",
        "Copy username" => "کپی نام کاربری",
        "Voice volume" => "صدای کاربر",
        "Stream volume" => "صدای پخش",
        "Show in grid" => "بازگشت به نمای شبکه‌ای",
        "Focus tile" => "بزرگ‌نمایی کاشی",
        "Send message" => "ارسال پیام",
        "Close direct message" => "بستن گفتگوی خصوصی",
        "Badge" => "نشان",
        "Create or join a server" => "ساخت یا پیوستن به سرور",
        "Explore public channels" => "جستجوی کانال‌های عمومی",
        "More actions" => "گزینه‌های بیشتر",
        "Edit category" => "ویرایش دسته",
        "Create channel" => "ساخت کانال",
        "Use up to 24 characters." => "حداکثر ۲۴ نویسه وارد کنید.",
        "Server unavailable" => "سرور در دسترس نیست",
        "The invited server is unavailable. Try another invitation." => {
            "سروری که به آن دعوت شده‌اید در دسترس نیست. دعوت‌نامهٔ دیگری را امتحان کنید."
        }
        "The invited channel is unavailable. Choose another channel or ask for a new invite." => {
            "کانالی که به آن دعوت شده‌اید در دسترس نیست. کانال دیگری انتخاب کنید یا دعوت‌نامهٔ تازه‌ای بخواهید."
        }
        "Current folder" => "پوشهٔ فعلی",
        "Speak" => "صحبت کردن",
        "Create invitations" => "ساخت دعوت‌نامه",
        "Moderate" => "نظارت",
        "Manage members" => "مدیریت اعضا",
        "Allowed" => "مجاز",
        "Denied" => "غیرمجاز",
        "Server folders" => "پوشه‌های سرور",
        "Add a server" => "افزودن سرور",
        "Name your new server" => "نام سرور جدید",
        "Server settings" => "تنظیمات سرور",
        "Maximum uses" => "حداکثر دفعات استفاده",
        "Public ID" => "شناسهٔ عمومی",
        "Voice channel access" => "دسترسی کانال صوتی",
        "Maximum people" => "حداکثر تعداد افراد",
        "Voice tags" => "برچسب‌های صوتی",
        "Voice tag" => "برچسب صوتی",
        "Custom role" => "نقش سفارشی",
        "Name" => "نام",
        "Reload the current permissions first." => "ابتدا دسترسی‌های فعلی را دوباره بارگیری کنید.",
        "Confirm the action with the red button." => "برای تأیید دکمهٔ قرمز را بزنید.",
        "That link belongs to a different Dorham server." => {
            "این پیوند مربوط به سرور دیگری از دورهم است."
        }
        "Enter an invitation link or code." => "پیوند یا کد دعوت را وارد کنید.",
        "Public listing updated." => "وضعیت نمایش عمومی به‌روز شد.",
        "No category" => "بدون دسته",
        "Join with an invite" => "پیوستن با دعوت‌نامه",
        "View invitation" => "نمایش دعوت‌نامه",
        "Your new server starts with a text channel and a voice lounge." => {
            "سرور جدید شما با یک کانال متنی و یک اتاق صوتی ساخته می‌شود."
        }
        "Create server" => "ساخت سرور",
        "Join" => "پیوستن",
        "Invite people & public ID" => "دعوت افراد و شناسهٔ عمومی",
        "Banned users" => "کاربران محروم",
        "You will need an invitation or a public channel to return to {name}." => {
            "برای بازگشت به {name} به دعوت‌نامه یا کانال عمومی نیاز دارید."
        }
        "Refresh server" => "به‌روزرسانی سرور",
        "Allow guest accounts" => "اجازهٔ ورود مهمان‌ها",
        "Allow member invitations" => "اجازهٔ دعوت به اعضا",
        "Upload server icon" => "بارگذاری نماد سرور",
        "Your server will show its initials." => "حروف اول نام سرور نمایش داده می‌شود.",
        "Delete server" => "حذف سرور",
        "Permanently remove {name} and its channels for everyone." => {
            "سرور {name} و همهٔ کانال‌هایش برای همه حذف می‌شوند. این کار برگشت‌پذیر نیست."
        }
        "Role permissions" => "دسترسی‌های نقش",
        "Invitations & public ID" => "دعوت‌نامه‌ها و شناسهٔ عمومی",
        "Voice access & capacity" => "دسترسی و ظرفیت کانال صوتی",
        "Delete channel" => "حذف کانال",
        "All messages in this channel will be removed." => "همهٔ پیام‌های این کانال حذف می‌شوند.",
        "The channels in this category will remain available." => {
            "کانال‌های این دسته همچنان در دسترس می‌مانند."
        }
        "Access shown includes role defaults and channel overrides. Custom roles can also affect access." => {
            "دسترسی نمایش‌داده‌شده بر اساس نقش و تنظیمات این کانال است. نقش‌های سفارشی نیز می‌توانند دسترسی را تغییر دهند."
        }
        "Save permissions" => "ذخیرهٔ دسترسی‌ها",
        "Lock this voice channel" => "قفل کردن این کانال صوتی",
        "Required voice tags" => "برچسب‌های صوتی لازم",
        "Any matching tag" => "حداقل یک برچسب",
        "Create voice tags in server settings to restrict access." => {
            "برای محدود کردن دسترسی در تنظیمات سرور برچسب صوتی بسازید."
        }
        "Save access" => "ذخیرهٔ دسترسی",
        "Create custom role" => "ساخت نقش سفارشی",
        "Create voice tag" => "ساخت برچسب صوتی",
        "Color" => "رنگ",
        "Delete voice tag" => "حذف برچسب صوتی",
        "This removes the assignment from every member." => "این مورد از همهٔ اعضا برداشته می‌شود.",
        "Confirm" => "تأیید",
        "Invite to" => "مقصد دعوت",
        "LISTED" => "عمومی",
        "PRIVATE" => "خصوصی",
        "Choose a searchable ID or clear it to remove the listing." => {
            "برای نمایش در جستجو شناسه‌ای انتخاب کنید. برای حذف از جستجو آن را پاک کنید."
        }
        "Save ID" => "ذخیرهٔ شناسه",
        "Link expires in" => "مدت اعتبار پیوند",
        "Copy link" => "کپی پیوند",
        "Link copied" => "پیوند کپی شد",
        "Active invites" => "دعوت‌نامه‌های فعال",
        "Revoke this invitation" => "لغو این دعوت‌نامه",
        "Name or username" => "نام یا نام کاربری",
        "Assign roles" => "تعیین نقش‌ها",
        "Assign voice tags" => "تعیین برچسب‌های صوتی",
        "Optional reason" => "دلیل اختیاری",
        "Ban member" => "محروم کردن عضو",
        "Remove ban" => "رفع محرومیت",
        "Remove member" => "حذف عضو",
        "Away" => "دور از دسترس",
        "Instance administrator" => "مدیر سامانه",
        "Block direct messages" => "مسدود کردن پیام‌های خصوصی",
        "Assign custom roles" => "تعیین نقش‌های سفارشی",
        "Server role" => "نقش در سرور",
        "Voice moderation · affects everyone" => "مدیریت صدا برای همه",
        "Disable sharing" => "لغو اجازهٔ اشتراک‌گذاری",
        "Allow sharing" => "اجازهٔ اشتراک‌گذاری",
        "Stop stream" => "توقف پخش",
        "Time out" => "محدودیت موقت",
        "Remove from server" => "حذف از سرور",
        "Send a direct message" => "ارسال پیام خصوصی",
        "No matching people." => "کسی پیدا نشد.",
        "Create one in server settings first." => "ابتدا در تنظیمات سرور یک مورد بسازید.",
        "Restore this member’s access now." => "دسترسی این عضو بلافاصله بازگردانده می‌شود.",
        "They can join this server again." => "این کاربر می‌تواند دوباره به سرور بپیوندد.",
        "Nothing to show." => "چیزی برای نمایش نیست.",
        "1 min" => "۱ دقیقه",
        "10 min" => "۱۰ دقیقه",
        "6 hours" => "۶ ساعت",
        "3 days" => "۳ روز",
        "Voice active" => "گفتگوی صوتی فعال",
        "Enter a whole number from {min} to {max}." => "یک عدد صحیح بین {min} و {max} وارد کنید.",
        "Use 3–32 letters (a–z), digits or hyphens. Start with a letter or digit." => {
            "۳ تا ۳۲ حرف انگلیسی، عدد یا خط تیره وارد کنید. با حرف یا عدد شروع کنید."
        }
        "Messages can contain up to 4,000 characters." => {
            "پیام می‌تواند حداکثر ۴۰۰۰ نویسه داشته باشد."
        }
        "Direct message unavailable" => "پیام خصوصی در دسترس نیست",
        "Call unavailable" => "تماس در دسترس نیست",
        "Unavailable" => "در دسترس نیست",
        "Chat round trip" => "زمان رفت‌وبرگشت چت",
        "Checking devices…" => "در حال بررسی دستگاه‌ها…",
        "Deafened by moderator" => "صدای دریافتی توسط ناظر قطع شده",
        "Voice round trip" => "زمان رفت‌وبرگشت صدا",
        "FPS unavailable" => "نرخ فریم در دسترس نیست",
        "Could not start the connection. Please reopen Dorham." => {
            "اتصال برقرار نشد. دورهم را دوباره باز کنید."
        }
        "Arrows to move · Enter to select · Esc to cancel" => {
            "حرکت با کلیدهای جهت‌نما · انتخاب با Enter · لغو با Esc"
        }
        "Buy a piece with P, N, B, R or Q." => {
            "برای خرید مهره از کلیدهای P، N، B، R یا Q استفاده کنید."
        }
        "Explicit tracks are disabled. Choose a different file." => {
            "آهنگ‌های دارای محتوای صریح مجاز نیستند. فایل دیگری انتخاب کنید."
        }
        "Add first 100 tracks" => "افزودن ۱۰۰ آهنگ اول",
        "Promote your pawn" => "مهرهٔ جایگزین سرباز را انتخاب کنید",
        "Music on" => "موسیقی روشن",
        "Music off" => "موسیقی خاموش",
        _ => crate::navigation::persian(key),
    }
}
impl Desktop {
    pub fn tr(&self, key: &'static str) -> &'static str {
        if self.snapshot.me.language.as_deref() == Some("fa-IR") {
            persian(key)
        } else {
            key
        }
    }
    /// Device and capture failures arrive as owned strings. Translate known
    /// explanations, preserving any Windows error code or device name.
    pub(crate) fn tr_diagnostic(&self, message: &str) -> String {
        if self.snapshot.me.language.as_deref() != Some("fa-IR") {
            return message.to_owned();
        }
        if let Some(detail) = message.strip_prefix("Microphone unavailable. ") {
            return format!("{} {}", self.tr("Microphone unavailable."), persian(detail));
        }
        persian(message).to_owned()
    }
    pub fn palette(&self) -> Palette {
        colors(
            self.legacy,
            if self.legacy {
                &self.preferences.legacy_palette
            } else {
                &self.preferences.theme
            },
        )
    }
    pub(super) fn set_look(
        &mut self,
        legacy: bool,
        theme: Option<&'static str>,
        cx: &mut Context<Self>,
    ) {
        if let Some(theme) = theme {
            if legacy {
                self.preferences.legacy_palette = theme.into()
            } else {
                self.preferences.theme = theme.into()
            }
        }
        if legacy != self.legacy {
            self.legacy = legacy;
            placement::save_mode(legacy)
        }
        self.save_local(cx);
        cx.notify()
    }
    pub(super) fn appearance_body(&self, cx: &Context<Self>) -> Div {
        let mut modes = row().flex_wrap();
        for (legacy, title, icon_name) in [
            (false, "Discord 2.0 (New)", "sparkles"),
            (true, "Legacy (1.x)", "layout-list"),
        ] {
            let active = legacy == self.legacy;
            modes = modes.child(
                row()
                    .id(if legacy {
                        "mode-legacy"
                    } else {
                        "mode-discord"
                    })
                    .cursor_pointer()
                    .flex_1()
                    .min_w(px(144.))
                    .p_3()
                    .rounded_lg()
                    .border_1()
                    .bg(rgb(if active { 0x313557 } else { 0x252731 }))
                    .border_color(rgb(if active { 0x838aff } else { 0x3a3c48 }))
                    .hover(|d| d.border_color(rgb(0x9ca5fc)))
                    .child(icon(icon_name, 18., 0xb3b6ff))
                    .child(
                        column().flex_1().gap_1()
                            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(self.tr(title)))
                            .when(!self.short_settings()&&self.viewport.width>=px(900.),|d|d.child(
                                muted(self.tr(if legacy{
                                    "Classic Dorham interface and original color palettes."
                                }else{
                                    "Modern Discord-style layout, floating user dock, voice grid, and profile cards."
                                })).text_size(px(12.))
                            )),
                    )
                    .when(active, |d| d.child(icon("check", 16., 0xaeb4ff)))
                    .on_click(cx.listener(move |v, _, _, cx| v.set_look(legacy, None, cx))),
            );
        }
        let legacy = self.legacy;
        let options = if legacy { LEGACY } else { MODERN };
        let selected = if legacy {
            &self.preferences.legacy_palette
        } else {
            &self.preferences.theme
        };
        let content = f32::from(self.viewport.width).min(1082.)
            - if self.settings_wide() { 335. } else { 98. };
        let fraction = if legacy {
            if content >= 690. {
                0.155
            } else if content >= 324. {
                0.313
            } else {
                0.475
            }
        } else if content >= 402. {
            0.232
        } else {
            0.475
        };
        let mut swatches = row().flex_wrap();
        for &(name, title) in options {
            let sample = colors(legacy, name);
            let active = selected == name;
            let block = |width: f32, height: f32, color: u32| {
                div().w(px(width)).h(px(height)).rounded_sm().bg(rgb(color))
            };
            let preview = row()
                .gap_0()
                .w_full()
                .h(px(if self.short_settings() { 54. } else { 66. }))
                .rounded_md()
                .overflow_hidden()
                .child(
                    column()
                        .h_full()
                        .gap_1()
                        .bg(rgb(sample.rail))
                        .p_1()
                        .child(div().rounded_full().size(px(13.)).bg(rgb(sample.accent)))
                        .child(div().rounded_full().size(px(13.)).bg(rgb(sample.active))),
                )
                .child(
                    column()
                        .h_full()
                        .bg(rgb(sample.side))
                        .p_1()
                        .pt_2()
                        .child(block(21., 4., sample.muted))
                        .child(block(25., 5., sample.active))
                        .child(block(19., 3., sample.muted)),
                )
                .child(
                    column()
                        .h_full()
                        .flex_1()
                        .p_2()
                        .gap_1()
                        .bg(rgb(sample.main))
                        .overflow_hidden()
                        .child(block(26., 5., sample.text))
                        .child(block(33., 3., sample.muted))
                        .child(block(19., 3., sample.muted))
                        .child(div().flex_1())
                        .child(
                            div()
                                .w_full()
                                .h(px(11.))
                                .rounded_sm()
                                .bg(rgb(sample.composer)),
                        ),
                );
            swatches = swatches.child(
                column()
                    .id(format!("theme-{name}"))
                    .w(relative(fraction))
                    .flex_none()
                    .p_2()
                    .gap_2()
                    .when(self.short_settings(), |d| d.p_1().gap_1())
                    .cursor_pointer()
                    .rounded_lg()
                    .border_1()
                    .bg(rgb(0x252731))
                    .border_color(rgb(if active { 0x878eff } else { 0x393b46 }))
                    .hover(|d| d.border_color(rgb(0x939bfd)))
                    .child(preview)
                    .child(
                        row()
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .truncate()
                                    .text_sm()
                                    .child(self.tr(title)),
                            )
                            .when(active, |d| d.child(icon("check", 15., 0xaeb4ff))),
                    )
                    .on_click(cx.listener(move |v, _, _, cx| v.set_look(legacy, Some(name), cx))),
            );
        }
        column()
            .gap_3()
            .child(label(self.tr("Interface style")))
            .child(modes)
            .child(label(self.tr(if legacy {
                "Color palette"
            } else {
                "Discord theme"
            })))
            .child(swatches)
            .child(separator())
            .child(
                setting_switch(
                    "bigger",
                    self.tr("Larger chat text"),
                    self.preferences.large_text,
                )
                .on_click(cx.listener(|v, _, _, cx| {
                    v.preferences.large_text = !v.preferences.large_text;
                    v.save_local(cx);
                    cx.notify()
                })),
            )
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn persian_call_and_share_labels_preserve_template_parameters() {
        for (key, placeholder) in [
            ("Welcome to {channel}", "{channel}"),
            (
                "{name} pointed at your share. Enable Preview to see where.",
                "{name}",
            ),
        ] {
            let translated = super::persian(key);
            assert_ne!(translated, key);
            assert_eq!(translated.matches(placeholder).count(), 1);
            assert!(translated.replace(placeholder, "سلام").contains("سلام"));
        }
        for key in [
            "Share your screen",
            "Applications",
            "Screens",
            "Cancel share",
            "Stop sharing sound",
            "Speak while deafened?",
            "Move call here?",
            "Sign out of Dorham?",
            "Windows default",
            "Microphone help",
            "Windows denied microphone access. Allow desktop apps under Microphone privacy.",
            "The selected window changed or closed. Pick a source again.",
        ] {
            assert_ne!(super::persian(key), key, "{key}");
        }
    }

    #[test]
    fn theme_contrast_and_translations() {
        for (legacy, names) in [(true, super::LEGACY), (false, super::MODERN)] {
            for &(id, _) in names {
                let p = super::colors(legacy, id);
                for fg in [p.text, p.muted] {
                    let luminance = |c: u32| {
                        let channel = |shift: u32| {
                            let v = ((c >> shift) & 255) as f32 / 255.;
                            if v <= 0.04045 {
                                v / 12.92
                            } else {
                                ((v + 0.055) / 1.055).powf(2.4)
                            }
                        };
                        channel(16) * 0.2126 + channel(8) * 0.7152 + channel(0) * 0.0722
                    };
                    let a = luminance(fg);
                    let b = luminance(p.main);
                    assert!((a.max(b) + 0.05) / (a.min(b) + 0.05) > 4.5, "{id}");
                }
            }
        }
        assert_ne!(super::persian("Account settings"), "Account settings");
        assert_eq!(
            super::persian("DorhamUntranslatedTest"),
            "DorhamUntranslatedTest"
        );
    }
}
