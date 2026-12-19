package com.dorham.chat

import android.app.AlertDialog
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.SystemClock
import android.provider.Settings
import android.view.View
import android.widget.ProgressBar
import android.widget.ScrollView
import androidx.core.content.FileProvider
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import java.util.Locale
import java.util.concurrent.atomic.AtomicBoolean
import kotlinx.coroutines.*

internal class NativeUpdate(
    private val context:MainActivity,
    private val unmetered:(()->Boolean)?=null,
    private val installerUri:(File)->Uri={ FileProvider.getUriForFile(context,context.packageName+".fileprovider",it) },
    private val open:(URL)->HttpURLConnection={ DorhamRoutePlugin.open(it) as HttpURLConnection }
) {
    private val origin="https://dorhamapp.ir"
    private val cancelled=AtomicBoolean(false)
    @Volatile private var activeConnection:HttpURLConnection?=null
    private var visible=false
    private var automatic:Job?=null
    private var checking:Job?=null
    private var manual=false
    private var nextCheck=0L
    private var pending:JSONObject?=null
    private var permissionReturn:(()->Unit)?=null
    internal var dialog:AlertDialog?=null
        private set
    private data class Meter(val bytes:Long=0,val rate:Long=0,val verifying:Boolean=false)
    @Volatile private var meter=Meter()

    private val enabled get()=context.prefs.getBoolean("autoUpdate",true)
    internal fun setEnabled(value:Boolean) {
        context.prefs.edit().putBoolean("autoUpdate",value).apply()
        pending=null
        nextCheck=0
        if(visible)foreground()
    }
    internal fun canPrepare():Boolean {
        unmetered?.let { return it() }
        val manager=context.getSystemService(android.net.ConnectivityManager::class.java)
        val network=manager.activeNetwork ?: return false
        val caps=manager.getNetworkCapabilities(network) ?: return false
        return !manager.isActiveNetworkMetered && caps.hasCapability(android.net.NetworkCapabilities.NET_CAPABILITY_NOT_METERED)
    }
    internal fun snooze(file:JSONObject) {
        context.prefs.edit().putLong("snooze."+file.getLong("versionCode"),System.currentTimeMillis()+3600000L).apply()
        pending=null
        nextCheck=SystemClock.elapsedRealtime()+3600000L
    }
    internal suspend fun waitingForWork():Boolean {
        val account=context.me.str("id")
        if(context.importing || context.files.hasActive())return true
        if(account.isEmpty())return false
        if(context.prefs.all.keys.any { it.startsWith("draft.edit.$account.") })return true
        return runCatching { context.cached("outbox.$account")?.rows("messages")?.any { !it.flag("review") }==true }.getOrDefault(true)
    }
    internal fun reminderDelay(code:Long,now:Long=System.currentTimeMillis()):Long {
        val delay=context.prefs.getLong("snooze.$code",0)-now
        return delay.takeIf { it in 1..3600000L } ?: 0L
    }
    fun foreground() {
        visible=true
        val resume=permissionReturn
        permissionReturn=null
        resume?.invoke()
        automatic?.cancel()
        if(!enabled)return
        automatic=context.scope.launch {
            delay(1500)
            while(isActive) {
                if(dialog==null && !context.busy && context.activeDialog?.isShowing!=true &&
                    DorhamMediaPlugin.active==null && !context.isInPictureInPictureMode) {
                    val file=pending
                    if(file!=null && !waitingForWork())offer(file,true)
                    else if(SystemClock.elapsedRealtime()>=nextCheck)lookup(false)
                }
                delay(if(pending!=null)1500L else (nextCheck-SystemClock.elapsedRealtime()).coerceIn(2000L,60000L))
            }
        }
    }
    fun background() {
        visible=false
        automatic?.cancel()
    }
    fun close() {
        background()
        pause()
        permissionReturn=null
        dialog?.dismiss()
    }
    private fun pause() {
        cancelled.set(true)
        val conn=activeConnection?:return
        context.scope.launch(Dispatchers.IO) { runCatching { conn.disconnect() } }
    }
    fun checkForUpdate() {
        if(dialog!=null)return
        pending?.let { file ->
            context.scope.launch {
                if(waitingForWork())context.notice(context.t("Finish pending work first","ابتدا کارهای نیمه‌تمام را تمام کنید"))
                else if(visible && dialog==null)offer(file)
            }
            return
        }
        context.notice(context.t("Checking for updates…","در حال بررسی به‌روزرسانی…"))
        lookup(true)
    }
    private fun lookup(userRequested:Boolean) {
        manual=manual || userRequested
        if(checking?.isActive==true)return
        checking=context.scope.launch {
            try {
                val file=withContext(Dispatchers.IO) { latest() }
                nextCheck=SystemClock.elapsedRealtime()+4*60*60*1000L
                if(file.getLong("versionCode")>installed().longVersionCode) {
                    if(!manual && !enabled)return@launch
                    val wait=reminderDelay(file.getLong("versionCode"))
                    if(!manual && wait in 1..3600000L) {
                        nextCheck=SystemClock.elapsedRealtime()+wait
                        return@launch
                    }
                    pending=file
                    if(visible && !waitingForWork() && (manual || (!context.busy && context.activeDialog?.isShowing!=true &&
                        DorhamMediaPlugin.active==null && !context.isInPictureInPictureMode)))offer(file,!manual)
                    else if(manual && visible)context.notice(context.t("Finish transfers, pending edits and queued messages first","ابتدا انتقال فایل، ویرایش و ارسال پیام‌های صف را تمام کنید"))
                } else if(manual && visible)context.notice(context.t("Up to date","به‌روز است"))
            } catch(e:CancellationException) { throw e }
            catch(_:Exception) {
                nextCheck=SystemClock.elapsedRealtime()+5*60*1000L
                if(manual && visible)context.notice(context.t("Could not check for updates. Try again.","بررسی به‌روزرسانی انجام نشد. دوباره تلاش کن."))
            } finally { manual=false }
        }
    }
    private fun show(window:AlertDialog) {
        dialog=window
        window.setOnDismissListener { if(dialog===window)dialog=null }
        window.show()
    }
    private fun size(value:Long)=String.format(Locale.US,"%.2f MB",value/1000000.0)
    private fun offer(file:JSONObject,auto:Boolean=false):Unit=with(context) {
        pending=null
        if(auto && enabled && canPrepare()) { transfer(file,true);return@with }
        val version=file.getString("version")
        val notes=file.optString("changes").take(1500)
        val amount=size(file.getLong("size"))
        val description=if(notes.isBlank())amount else "$amount\n\n$notes"
        val prompt=AlertDialog.Builder(context)
            .setTitle(t("Update to ","به‌روزرسانی به نسخهٔ ")+version)
            .setMessage(description)
            .setPositiveButton(t("Download","دانلود")) { _,_->transfer(file) }
            .setNeutralButton(t("In an hour","یک ساعت دیگر")) { _,_->snooze(file) }
            .setNegativeButton(t("Later","بعداً"),null)
            .create()
        show(prompt)
    }

    private fun transfer(file:JSONObject,auto:Boolean=false)=with(context) {
        var unattended=auto
        val total=file.getLong("size")
        val panel=column().apply {
            setBackgroundColor(CANVAS)
            setPadding(dp(16),dp(16),dp(16),dp(14))
            layoutDirection=screen.layoutDirection
        }
        val step=text("",17)
        val bar=ProgressBar(context,null,android.R.attr.progressBarStyleHorizontal).apply {
            isIndeterminate=false
            max=100
            progressTintList=android.content.res.ColorStateList.valueOf(LILAC)
            minHeight=dp(12)
        }
        val counts=text("",14,SUB).apply { textDirection=View.TEXT_DIRECTION_LTR }
        val speed=text("",14,SUB)
        add(panel,step);add(panel,bar);add(panel,counts);add(panel,speed)
        val main=button(t("Pause","توقف"),PRIMARY) {}
        val dismiss=button(t("Later","بعداً"),0) {}
        add(panel,main);add(panel,dismiss)
        val window=AlertDialog.Builder(context).setTitle("Dorham "+file.getString("version"))
            .setView(ScrollView(context).apply { addView(panel) }).setCancelable(false).create()
        show(window)
        dismiss.setOnClickListener { window.dismiss() }
        val reminder=button(t("Remind me in an hour","یک ساعت دیگر یادآوری کن"),0) {
            snooze(file);window.dismiss()
        }
        add(panel,reminder)

        fun render(m:Meter) {
            val percent=(m.bytes*100/total).toInt().coerceIn(0,100)
            bar.progress=percent
            counts.text="$percent%    "+size(m.bytes)+" / "+size(total)
            step.text=when {
                m.verifying -> t("Verifying file and signature…","در حال بررسی فایل و امضا…")
                m.bytes==0L -> t("Connecting…","در حال اتصال…")
                else -> t("Downloading update…","در حال دانلود به‌روزرسانی…")
            }
            speed.text=if(m.verifying)"" else String.format(Locale.US,"%.1f KB/s",m.rate/1000.0)
            main.isEnabled=!m.verifying
        }
        fun ready(apk:File) {
            speed.text=""
            step.text=t("Verified • ready to install","فایل تأیید شد و آمادهٔ نصب است")+
                file.optString("changes").take(1500).let { if(it.isEmpty())"" else "\n"+it }
            main.isEnabled=true
            main.text=t("Install","نصب")
            dismiss.visibility=View.VISIBLE;reminder.visibility=View.VISIBLE
            fun launchInstaller() {
                if(!visible || !window.isShowing)return
                if(DorhamMediaPlugin.active!=null) {
                    step.text=t("Leave voice before installing.","قبل از نصب از تماس خارج شو.")
                    return
                }
                try {
                    if(!packageManager.canRequestPackageInstalls()) {
                        step.text=t("Allow updates from Dorham in Android settings.","مجوز نصب از دورهم را در تنظیمات اندروید فعال کن.")
                        permissionReturn={
                            if(window.isShowing && packageManager.canRequestPackageInstalls())main.performClick()
                        }
                        startActivity(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,Uri.parse("package:$packageName")))
                        return
                    }
                    val uri=installerUri(apk)
                    step.text=t("Opening Android installer…","در حال باز کردن نصب‌کنندهٔ اندروید…")
                    startActivity(Intent(Intent.ACTION_VIEW).setDataAndType(uri,"application/vnd.android.package-archive")
                        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION))
                    window.dismiss()
                } catch(_:Exception) {
                    permissionReturn=null
                    step.text=t("Cannot open installer. Check permissions.","نصب‌کننده باز نشد. مجوز نصب را بررسی کن.")
                }
            }
            main.setOnClickListener {
                scope.launch {
                    if(waitingForWork() || context.busy)step.text=t("Finish transfers, edits and queued messages first","ابتدا انتقال فایل، ویرایش و ارسال پیام‌های صف را تمام کنید")
                    else launchInstaller()
                }
            }
        }
        fun start() {
            cancelled.set(false)
            meter=Meter()
            render(meter)
            main.text=t("Pause","توقف")
            dismiss.visibility=View.GONE;reminder.visibility=View.GONE
            main.setOnClickListener {
                main.isEnabled=false
                main.text=t("Pausing…","در حال توقف…")
                pause()
            }
            scope.launch {
                val ticker=launch { while(isActive) { render(meter);if(unattended && (!enabled || !canPrepare()))pause();if(cancelled.get())main.isEnabled=false;delay(100) } }
                try {
                    val apk=withContext(Dispatchers.IO) { download(file) }
                    ticker.cancel()
                    render(Meter(total))
                    ready(apk)
                } catch(e:CancellationException) { throw e }
                catch(e:Exception) {
                    ticker.cancel()
                    render(meter)
                    speed.text=""
                    step.text=when {
                        cancelled.get() -> t("Download paused","دانلود متوقف شد")
                        DorhamMediaPlugin.active!=null -> t("Leave voice to resume.","برای ادامه از تماس خارج شو.")
                        e is SecurityException -> t("Verification failed. File discarded.","فایل تأیید نشد و حذف شد.")
                        else -> t("Download interrupted. Try again.","دانلود قطع شد. دوباره تلاش کن.")
                    }
                    main.isEnabled=true
                    main.text=if(e is SecurityException)t("Retry","تلاش مجدد") else t("Resume","ادامه")
                    main.setOnClickListener { unattended=false;start() }
                    dismiss.visibility=View.VISIBLE;reminder.visibility=View.VISIBLE
                } finally { ticker.cancel() }
            }
        }
        start()
    }
 private fun installed() = context.packageManager.getPackageInfo(context.packageName, PackageManager.GET_SIGNING_CERTIFICATES)
 private fun connection(address: String): HttpURLConnection {
  require(address.startsWith("$origin/downloads/"))
  return open(URL(address)).apply { instanceFollowRedirects = false; connectTimeout = 15000; readTimeout = 15000; setRequestProperty("Cache-Control", "no-cache"); setRequestProperty("Accept-Encoding", "identity") }
 }
 private fun latest(): JSONObject {
  val conn = connection("$origin/downloads/android.json")
  try {
   require(conn.responseCode == 200)
   val bytes = java.io.ByteArrayOutputStream()
   conn.inputStream.use { input -> val buffer = ByteArray(4096); while (true) { val n = input.read(buffer); if (n < 0) break; require(bytes.size() + n <= 16384); bytes.write(buffer, 0, n) } }
   val manifest = JSONObject(bytes.toString("UTF-8")); val version = manifest.getString("version")
   require(manifest.getInt("schema") == 1 && version.matches(Regex("(0|[1-9][0-9]*)\\.(0|[1-9][0-9]*)\\.(0|[1-9][0-9]*)")))
   val changes=manifest.optJSONObject("releaseNotes")?.optString(if(context.fa)"fa" else "en").orEmpty()
   val file = manifest.getJSONObject("android").put("changes",changes)
   require(file.getString("version") == version && file.getString("appId") == context.packageName)
   require(file.getString("url") == "$origin/downloads/$version/Dorham-$version-Android.apk")
   require(file.getString("sha256").matches(Regex("[a-f0-9]{64}")) && file.getLong("size") in 1024..157286400)
   require(file.getLong("versionCode") in 1..2100000000)
   if (Build.SUPPORTED_ABIS.firstOrNull() == "arm64-v8a") {
    val arm64 = manifest.optJSONObject("androidArm64")
    if (arm64 != null && arm64.optString("version") == version && arm64.optString("appId") == context.packageName &&
        arm64.optLong("versionCode") == file.getLong("versionCode") &&
        arm64.optString("url") == "$origin/downloads/$version/Dorham-$version-Android-arm64-v8a.apk" &&
        arm64.optLong("size") in 1024..157286400 && arm64.optString("sha256").matches(Regex("[a-f0-9]{64}"))) return arm64.put("changes",changes)
   }
   return file
  } finally { conn.disconnect() }
 }
 private fun folder() = File(context.cacheDir, "updates").apply { mkdirs() }
 private fun candidate(file: JSONObject) = File(folder(), file.getString("sha256") + ".apk")
 private fun verified(apk: File, file: JSONObject): Boolean {
  if (!apk.isFile || apk.length() != file.getLong("size")) return false
  val digest = MessageDigest.getInstance("SHA-256")
  apk.inputStream().use { input -> val buffer = ByteArray(65536); while (true) { val n = input.read(buffer); if (n < 0) break; digest.update(buffer, 0, n) } }
  if (digest.digest().joinToString("") { "%02x".format(it.toInt() and 255) } != file.getString("sha256")) return false
  val info = context.packageManager.getPackageArchiveInfo(apk.absolutePath, PackageManager.GET_SIGNING_CERTIFICATES) ?: return false
  val current = installed()
  if (info.packageName != context.packageName || info.longVersionCode != file.getLong("versionCode") || info.versionName != file.getString("version") || info.longVersionCode <= current.longVersionCode) return false
  val previous = current.signingInfo?.apkContentsSigners?.map { it.toCharsString() }?.toSet()?.takeIf { it.isNotEmpty() } ?: return false
  return previous.isNotEmpty() && previous == info.signingInfo?.apkContentsSigners?.map { it.toCharsString() }?.toSet()
 }

    private fun download(file:JSONObject):File {
        val apk=candidate(file)
        val total=file.getLong("size")
        if(apk.isFile) {
            meter=Meter(total,verifying=true)
            if(verified(apk,file))return apk
            require(apk.delete())
        }
        check(DorhamMediaPlugin.active==null && !cancelled.get())
        val partial=File(folder(),file.getString("sha256")+".partial")
        if(partial.length()>total)require(partial.delete())
        var offset=partial.length()
        meter=Meter(offset)
        if(offset<total) {
            val conn=connection(file.getString("url"))
            activeConnection=conn
            try {
                check(!cancelled.get())
                if(offset>0)conn.setRequestProperty("Range","bytes=$offset-")
                when(conn.responseCode) {
                    200 -> { offset=0;require(conn.contentLengthLong==total) }
                    206 -> require(offset>0 && conn.getHeaderField("Content-Range")=="bytes $offset-${total-1}/$total" && conn.contentLengthLong==total-offset)
                    else -> throw IOException("Update unavailable")
                }
                var received=offset
                var sampleBytes=received
                var sampleTime=System.nanoTime()
                var rate=0L
                java.io.FileOutputStream(partial,offset>0).use { output ->
                    conn.inputStream.use { input ->
                        val buffer=ByteArray(65536)
                        while(received<total) {
                            check(!cancelled.get() && DorhamMediaPlugin.active==null)
                            val n=input.read(buffer)
                            if(n<0)throw IOException("Incomplete update")
                            check(!cancelled.get())
                            received+=n
                            require(received<=total)
                            output.write(buffer,0,n)
                            val now=System.nanoTime()
                            val elapsed=now-sampleTime
                            if(elapsed>=250000000L || rate==0L) {
                                rate=(received-sampleBytes)*1000000000L/elapsed.coerceAtLeast(1000000L)
                                if(elapsed>=250000000L) { sampleBytes=received;sampleTime=now }
                            }
                            meter=Meter(received,rate)
                        }
                    }
                }
            } finally { activeConnection=null;conn.disconnect() }
        }
        check(!cancelled.get())
        meter=Meter(total,verifying=true)
        require(partial.renameTo(apk))
        if(!verified(apk,file)) {
            apk.delete()
            throw SecurityException("Invalid update")
        }
        return apk
    }
}
