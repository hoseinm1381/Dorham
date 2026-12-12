// Temporary notice for older Windows clients that cannot display announcements.
(async () => {
  const key = 'dorham.windowsNotice.2.5.2';
  if (location.origin !== 'https://dorhamapp.ir' || window.top !== window ||
      !/Windows NT/i.test(navigator.userAgent) || /Android|Windows Phone/i.test(navigator.userAgent) ||
      window.__TAURI_INTERNALS__ || window.__TAURI__ || !window.HTMLDialogElement ||
      localStorage.getItem(key)) return;
  const path = '/downloads/2.5.2/Dorham-2.5.2-Windows-x64.exe';
  const response = await fetch('/downloads/windows.json', {cache: 'no-store', credentials: 'omit'});
  if (!response.ok) return;
  const feed = await response.json();
  if (feed.windows?.version !== '2.5.2' || feed.windows.url !== location.origin + path ||
      localStorage.getItem(key) || document.querySelector('dialog[open]')) return;
  const fa = (localStorage.getItem('dorham.language') || navigator.language).startsWith('fa');
  const dialog = document.createElement('dialog');
  dialog.id = 'dorham-win252';
  dialog.dir = fa ? 'rtl' : 'ltr';
  dialog.lang = fa ? 'fa' : 'en';
  dialog.setAttribute('aria-labelledby', 'win252-title');
  dialog.setAttribute('aria-describedby', 'win252-body');
  dialog.innerHTML = `<style>
    #dorham-win252{box-sizing:border-box;position:fixed;inset:0;margin:auto;background:#20212a;color:#f5f6ff;
      border:1px solid #444651;border-radius:18px;padding:24px;width:min(440px,92vw);
      font:15px/1.6 "Segoe UI",Tahoma,sans-serif;box-shadow:0 20px 70px #0007;text-align:start}
    #dorham-win252::backdrop{background:#070910a8}
    #dorham-win252 header{display:flex;align-items:center;gap:10px;font-size:13px;font-weight:600;color:#c0c3ff}
    #dorham-win252 img{width:32px;height:32px}
    #dorham-win252 h2{color:inherit;font:700 22px/1.4 "Segoe UI",Tahoma,sans-serif;margin:16px 0 8px}
    #dorham-win252 p{font:inherit;color:#d1d4df;margin:0 0 20px}
    #dorham-win252 footer{display:flex;gap:10px;justify-content:flex-end;align-items:center;flex-wrap:wrap}
    #dorham-win252 a,#dorham-win252 button{padding:10px 15px;border-radius:9px;color:white;font:600 14px/1.5 "Segoe UI",Tahoma,sans-serif;cursor:pointer;text-decoration:none;border:0}
    #dorham-win252 a{background:#555ada} #dorham-win252 button{background:#343642}
    #dorham-win252 :is(a,button):hover{filter:brightness(1.15)}
    #dorham-win252 :is(a,button):focus-visible{outline:2px solid #b1b8ff;outline-offset:3px}
  </style>
  <header><img src="/icon.svg" alt=""><bdi>Dorham · Windows 2.5.2</bdi></header>
  <h2 id="win252-title">${fa ? 'به‌روزرسانی دورهم برای ویندوز' : 'One manual update for Windows'}</h2>
  <p id="win252-body">${fa ? 'در نسخه‌های ۲.۵.۰ و ۲.۵.۱ نصب خودکار انجام نمی‌شود. پس از پایان تماس، دورهم را کامل ببندید و فایل نصب را اجرا کنید. در نسخهٔ جدید پیشرفت دانلود را می‌بینید و می‌توانید نصب خودکار را به تعویق بیندازید.' : 'Versions 2.5.0 and 2.5.1 need a manual install. Finish your call, quit Dorham from the system tray, then run the installer. Future updates will show download progress and let you postpone the restart.'}</p>
  <footer><button type="button" autofocus>${fa ? 'بستن' : 'Dismiss'}</button>
  <a download href="${path}">${fa ? 'دریافت نسخهٔ ۲.۵.۲' : 'Download 2.5.2'}</a></footer>`;
  const dismiss = () => dialog.close();
  dialog.querySelector('button').onclick = dismiss;
  dialog.querySelector('a').onclick = dismiss;
  dialog.onclose = () => dialog.remove();
  document.body.append(dialog);
  dialog.showModal();
  localStorage.setItem(key, '1');
})().catch(() => { /* An offline or storage-restricted browser can still use Dorham. */ });
