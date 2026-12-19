package com.dorham.chat

import android.app.*
import android.content.*
import android.graphics.*
import android.graphics.drawable.GradientDrawable
import android.os.*
import android.text.InputType
import android.view.*
import android.widget.*
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.widget.doAfterTextChanged
import kotlinx.coroutines.*
import java.util.Locale

internal const val BASE = "https://dorhamapp.ir"
internal var INK = -0xb0a05
internal var LILAC = -0x484d01
internal var SUB = -0x55513b
internal var PANEL = 0xff2b2d36.toInt()
internal val PRIMARY = 0xff5865f2.toInt()
internal var MINT = 0xff81e6c6.toInt()

class MainActivity : androidx.activity.ComponentActivity() {
    internal val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val vault by lazy { DeviceSession(applicationContext) }
    internal var emotes=listOf<Obj>()
    internal var emoteRefresh:(()->Unit)?=null
    internal var emoteLoad:Job?=null
    internal var gameChanged:((String,Obj)->Unit)?=null
    internal var lastAlert=""
    internal val speechStatus=linkedMapOf<String,String>()
    internal var announcements:LinearLayout?=null
    internal var channelUri:android.net.Uri?=null
    internal var importing=false
    internal var alertBanner:View?=null
    internal val cache by lazy { Offline(applicationContext) }
    internal val api by lazy { Api(BASE, vault::read) { value ->
        vault.write(value)
        if(value==null)cache.clear()
    } }
    internal var lastOpened=""
    internal var selectedServer=""
    internal var unreadOnly=false
    internal val present=mutableSetOf<String>()
    internal var updateDock:(()->Unit)?=null
    internal var presenceChanged:(()->Unit)?=null
    private var presenceFetch:Job?=null
    private fun loadPresence() {
        presenceFetch?.cancel()
        present.clear()
        val updates=mutableMapOf<String,Boolean>()
        pendingPresence=updates
        presenceFetch=scope.launch {
            try {
                val snapshot=request("/presence")
                ensureActive()
                calls.receive("connection:latencies",obj("items" to snapshot.rows("latencies")))
                snapshot.getAsJsonArray("online")?.forEach { present.add(it.asString) }
            } catch(e:CancellationException) { throw e }
            catch(_:Exception) { /* Socket events still provide live status. */ }
            if(pendingPresence===updates) {
                for((id,value) in updates) if(value)present.add(id) else present.remove(id)
                pendingPresence=null
                presenceChanged?.invoke()
            }
        }
    }
    private var pendingPresence:MutableMap<String,Boolean>?=null
    internal var railOffset=0
    internal var offline=false
    internal var voiceDirectoryChanged:(()->Unit)?=null
    internal var connectionChanged:(()->Unit)?=null
    private var recovery:Job?=null
    private var socketGeneration=0
    private var retryDrain:Job?=null
    private var retryDelay=3000L
    private var flushAgain=false
    private var drain:Job?=null
    internal var refreshRail:(()->Unit)?=null
    internal var refreshInbox:(()->Unit)?=null
    private var inboxJob:Job?=null
    private var dirty=false
    internal fun syncInbox() { if(connected)updateInbox() }
    private fun updateInbox() {
        if(refreshInbox==null || offline)return
        dirty=true
        if(inboxJob?.isActive==true)return
        val version=generation
        inboxJob=scope.launch {
            while(dirty && generation==version) {
                delay(500)
                dirty=false
                try {
                    val known=data.str("bootstrapVersion")
                    val snapshot=request("/bootstrap?sync=1&known=$known")
                    if(generation!=version)return@launch
                    if(snapshot.flag("unchanged")) {
                        data.add("voicePresence",snapshot.get("voicePresence"))
                        voiceDirectoryChanged?.invoke()
                        continue
                    }
                    if(generation!=version || snapshot.child("me").str("id")!=me.str("id"))return@launch
                    data=snapshot
                    if(prefs.all.keys.any { it.startsWith("alerts.") })syncAlertPolicy()
                    updateDock?.invoke()
                    refreshRail?.invoke()
                    refreshInbox?.invoke()
                    runCatching { remember("home",snapshot) }
                } catch(e:Refused) { problem(e);return@launch }
                catch(e:java.io.IOException) { return@launch }
                catch(e:com.google.gson.JsonParseException) { return@launch }
            }
        }
    }
    internal suspend fun remember(name:String,value:Obj?) {
        withContext(Dispatchers.IO) { cache.write(name,value) }
    }
    internal suspend fun cached(name:String)=withContext(Dispatchers.IO) { cache.read(name) }
    internal fun scheduleRetry() {
        if(retryDrain?.isActive==true || !connected || offline)return
        retryDrain=scope.launch {
            delay(retryDelay)
            retryDelay=(retryDelay*2).coerceAtMost(60000L)
            retryDrain=null
            flush()
        }
    }
    internal fun flush() {
        if(offline || !connected || !me.has("id"))return
        if(drain?.isActive==true) { flushAgain=true;return }
        val account=me.str("id")
        val key="outbox.$account"
        drain=scope.launch {
            try {
                do {
                flushAgain=false
                val queue=cached(key)?.rows("messages").orEmpty()
                for(payload in queue) {
                    if(me.str("id")!=account || !connected)break
                    if(payload.flag("review"))continue
                    val cv=payload.str("conversationId")
                    if(entries().none { it.id==cv })continue
                    try { request("/messages?sender=$account",payload) }
                    catch(e:Refused) {
                        if(e.status==429 || e.status>=500) { scheduleRetry();return@launch }
                        problem(e)
                        if(e.code=="REFRESH_INVALID")return@launch
                        continue
                    }
                    withContext(Dispatchers.IO) { cache.remove(key,payload.str("requestId")) }
                    if(current==cv)refreshChat?.invoke()
                }
                } while(flushAgain && connected && account==me.str("id"))
                retryDelay=3000L
            } catch(e:Exception) { if(e is java.io.IOException)scheduleRetry() else problem(e) }
        }
    }
    internal val prefs by lazy { getSharedPreferences("native.ui",MODE_PRIVATE) }
    internal var fa = false
    internal var data = Obj()
    internal val me get() = data.child("me")
    internal lateinit var screen: LinearLayout
    internal var generation = 0
    internal var back: (() -> Unit)? = null
    internal var current = ""
    internal val inviteNames=android.util.LruCache<String,String>(60)
    internal var messageTarget=""
    internal var pendingConversation = ""
    internal var invite = ""
    internal var live: Realtime? = null
    internal var refreshChat: (() -> Unit)? = null
    internal var onTyping: ((Obj)->Unit)? = null
    internal var leaveChat: (() -> Unit)? = null
    internal var connected = false
    internal var busy = false
    internal var socketLabel: TextView? = null
    internal var pendingPermission: (() -> Unit)? = null
    internal val calls by lazy { Calls(this) }
    internal val files by lazy { Transfers(this) }
    internal var updater=NativeUpdate(this)
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode,resultCode,data)
        files.result(requestCode,resultCode,data)
        if(requestCode==42)calls.media.projectionResult(resultCode,data)
    }
    internal var activeDialog: Dialog? = null

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        applyPalette()
        thumbs.resize(prefs.getInt("thumbLimit",16)*1024*1024)
        onBackPressedDispatcher.addCallback(this,object:androidx.activity.OnBackPressedCallback(true) {
            override fun handleOnBackPressed() {
                if(DorhamMediaPlugin.active?.backFromViewer()!=true)back?.invoke() ?: moveTaskToBack(true)
            }
        })
        fa = prefs.getBoolean("fa", Locale.getDefault().language == "fa")
        window.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE)
        if (Build.VERSION.SDK_INT >= 30) window.setDecorFitsSystemWindows(false)
        screen = column()
        screen.setBackgroundColor(CANVAS)
        setContentView(screen)
        if (Build.VERSION.SDK_INT >= 30) ViewCompat.setOnApplyWindowInsetsListener(screen) { view, value ->
            val pad = value.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.ime() or WindowInsetsCompat.Type.displayCutout())
            view.setPadding(pad.left,pad.top,pad.right,pad.bottom)
            value
        }
        handle(intent)
        resumeSession()
    }
    private fun handle(intent: Intent?) {
        if (intent?.action==Intent.ACTION_SEND && intent.type?.startsWith("image/")==true &&
            intent.flags and Intent.FLAG_GRANT_READ_URI_PERMISSION != 0) {
            val image = intent.getParcelableExtra<android.net.Uri>(Intent.EXTRA_STREAM)
            if (image?.scheme=="content" && image.authority!=packageName+".fileprovider") files.shared=image
            return
        }
        val uri = intent?.data ?: return
        if (uri.scheme != "https" || uri.host != "dorhamapp.ir") return
        channelUri=uri.takeIf { it.getQueryParameter("channel")!=null }
        pendingConversation = uri.getQueryParameter("conversation").orEmpty()
        invite = uri.getQueryParameter("invite").orEmpty()
    }
    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handle(intent)
        if (me.has("id")) refresh() else if (!busy) signIn()
    }
    override fun onResume() {
        super.onResume()
        DorhamNotificationService.appVisible = true
        DorhamMediaPlugin.active?.visibility(true)
        DorhamNotificationService.resume(this)
        refreshChat?.invoke()
        if(offline)scheduleRecovery()
        updater.foreground()
    }
    override fun onPause() {
        updater.background()
        DorhamNotificationService.appVisible=false
        if(!isInPictureInPictureMode)DorhamMediaPlugin.active?.visibility(false)
        super.onPause()
    }
    override fun onPictureInPictureModeChanged(mini:Boolean, config:android.content.res.Configuration) {
        super.onPictureInPictureModeChanged(mini,config)
        DorhamMediaPlugin.active?.streamMiniChanged(mini)
    }
    override fun onDestroy() {
        updater.close()
        files.reset()
        current=""
        activeDialog?.dismiss()
        socketGeneration++
        DorhamMediaPlugin.active?.destroy()
        live?.stop()
        scope.cancel()
        super.onDestroy()
    }
    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<String>, results: IntArray) {
        super.onRequestPermissionsResult(requestCode,permissions,results)
        val after = pendingPermission
        pendingPermission = null
        if (results.isNotEmpty() && results.all { it == android.content.pm.PackageManager.PERMISSION_GRANTED }) after?.invoke() else notice(t("Permission denied","دسترسی داده نشد"))
    }
    internal fun permission(name: String, run: () -> Unit) {
        if (checkSelfPermission(name)==android.content.pm.PackageManager.PERMISSION_GRANTED) run() else {
            pendingPermission = run
            requestPermissions(arrayOf(name), 8)
        }
    }
    internal fun t(en: String, persian: String) = if (fa) persian else en
    internal fun dp(n: Int) = (resources.displayMetrics.density*n).toInt()
    internal fun column() = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
    internal fun row() = LinearLayout(this).apply { gravity = Gravity.CENTER_VERTICAL }
    internal fun shape(fill: Int) = GradientDrawable().apply { setColor(fill); cornerRadius=dp(15).toFloat() }
    internal fun text(value: String, size: Int = 16, tint: Int = INK) = TextView(this).apply {
        text = value
        textAlignment=View.TEXT_ALIGNMENT_VIEW_START
        textSize = size.toFloat()
        setTextColor(tint)
        if (size>=18) setTypeface(null,Typeface.BOLD)
        setPadding(dp(14),dp(8),dp(14),dp(8))
    }
    internal fun button(title: String, color: Int = PANEL, click: () -> Unit) = Button(this).apply {
        text = title
        if(color==PANEL)tag="menu"
        textSize = 15f
        isAllCaps = false
        minWidth = dp(48)
        minimumWidth=dp(48)
        minHeight = dp(48)
        setPadding(dp(12),dp(6),dp(12),dp(6))
        setTextColor(if(color==PANEL || color==0 || color==CANVAS || color==SURFACE)INK else Color.WHITE)
        background = android.graphics.drawable.RippleDrawable(android.content.res.ColorStateList.valueOf(0x33ffffff),shape(color),null)
        setOnClickListener { click() }
    }
    internal fun input(title: String, initial: String = "", secret: Boolean = false) = EditText(this).apply {
        textAlignment=View.TEXT_ALIGNMENT_VIEW_START
        hint = title
        contentDescription = title
        setText(initial)
        setSingleLine()
        if (secret) {
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
            setAutofillHints(View.AUTOFILL_HINT_PASSWORD)
        }
        minHeight = dp(52)
        setPadding(dp(14),dp(8),dp(14),dp(8))
        setTextColor(INK)
        setHintTextColor(SUB)
        background = shape(PANEL)
        isSaveEnabled = false
    }
    internal fun add(parent: LinearLayout, view: View, weight: Boolean = false, margin: Int = 4) {
        val horizontal = parent.orientation == LinearLayout.HORIZONTAL
        if(!horizontal && view is Button && view.tag=="menu") {
            view.gravity=Gravity.CENTER_VERTICAL or Gravity.START
            view.textAlignment=View.TEXT_ALIGNMENT_VIEW_START
            view.minHeight=dp(52)
            view.setCompoundDrawablesRelativeWithIntrinsicBounds(null,null,symbol(Mark.NEXT,SUB,16),null)
        }
        val w = if (!horizontal) -1 else if (weight) 0 else -2
        parent.addView(view,LinearLayout.LayoutParams(w,if (!horizontal && weight) 0 else -2,if (weight) 1f else 0f).apply {
            val m = dp(margin); setMargins(m,m,m,m)
        })
    }
    internal fun page(title: String, up: (() -> Unit)? = null) {
        gameChanged=null
        announcements=null
        alertBanner=null
        leaveChat?.invoke()
        leaveChat=null
        onTyping=null
        generation++
        current = ""
        emoteRefresh=null
        refreshChat = null
        voiceDirectoryChanged=null
        connectionChanged=null
        inboxJob?.cancel()
        updateDock=null
        presenceChanged=null
        refreshRail=null
        refreshInbox=null
        socketLabel = null
        back = up
        screen.setBackgroundColor(CANVAS)
        screen.removeAllViews()
        screen.layoutDirection = if (fa) View.LAYOUT_DIRECTION_RTL else View.LAYOUT_DIRECTION_LTR
        if(title.isEmpty()) { calls.banner();return }
        val bar = row().apply { setPadding(dp(6),dp(4),dp(6),dp(4)) }
        if(title=="Dorham") {
            bar.addView(ImageView(this).apply {
                setImageResource(R.mipmap.ic_launcher)
                importantForAccessibility=View.IMPORTANT_FOR_ACCESSIBILITY_NO
            },LinearLayout.LayoutParams(dp(36),dp(36)).apply { marginStart=dp(8) })
        }
        if (up != null) bar.addView(icon(Mark.BACK,t("Back","بازگشت"),up))
        add(bar,text(if(fa && title=="Dorham")"دورهم" else title,21).apply { maxLines = 1; ellipsize=android.text.TextUtils.TruncateAt.END; isAccessibilityHeading=true },true,0)
        if (me.has("id")) {
            socketLabel = text(if (connected) "●" else "○",18,if(connected)MINT else SUB).apply {
                contentDescription=if(connected)t("Connected","متصل") else t("Disconnected","قطع اتصال")
            }
            bar.addView(socketLabel)
        }
        add(screen,bar,false,2)
        calls.banner()
    }
    internal fun body(): LinearLayout {
        val items = column()
        add(screen,ScrollView(this).apply { addView(items); isFillViewport=true },true,8)
        return items
    }
    internal fun notice(message: String) = Toast.makeText(this,message,Toast.LENGTH_LONG).show()
    internal fun problem(e: Exception) {
        if (e is CancellationException && e !is TimeoutCancellationException) return
        if (e is Refused && e.code=="REFRESH_INVALID") { reset(); return }
        notice(if (e is Refused) e.message.orEmpty() else t("Could not finish. Check your connection and retry.","عملیات انجام نشد. اتصال را بررسی و دوباره تلاش کنید."))
    }
    internal fun task(block: suspend () -> Unit) {
        if (busy) { notice(t("Please wait for the current action","لطفاً تا پایان عملیات فعلی صبر کنید"));return }
        busy = true
        scope.launch {
            try { block() } catch (e: Exception) { problem(e) } finally { busy = false }
        }
    }
    internal suspend fun request(path:String, payload:Obj?=null, verb:String=if(payload==null)"GET" else "POST") =
        withContext(Dispatchers.IO) { api.call(path,payload,verb) }
    internal fun prompt(title: String, initial: String = "", secret: Boolean=false, accept: (String) -> Unit) {
        val field = input(title,initial,secret)
        activeDialog = AlertDialog.Builder(this).setTitle(title).setView(field)
            .setPositiveButton(android.R.string.ok) { _,_ -> if (field.text.isNotBlank()) accept(field.text.toString()) }
            .setNegativeButton(android.R.string.cancel,null).show()
    }
    internal fun choices(title:String, items:List<Pair<String,()->Unit>>) {
        optionSheet(title,items)
    }
    internal fun confirm(title:String, act:()->Unit) {
        activeDialog = AlertDialog.Builder(this).setMessage(title).setPositiveButton(android.R.string.ok) { _,_ -> act() }
            .setNegativeButton(android.R.string.cancel,null).show()
    }
    internal fun copy(value:String) {
        getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("Dorham",value))
        notice(t("Copied","کپی شد"))
    }
    internal fun reset() {
        if(me.has("id"))files.clearAccount()
        speechStatus.clear()
        lastOpened=""
        selectedServer=""
        unreadOnly=false
        railOffset=0
        present.clear()
        pendingPresence=null
        presenceFetch?.cancel()
        socketGeneration++
        recovery?.cancel()
        retryDrain?.cancel()
        drain?.cancel()
        retryDelay=3000L
        files.shared=null
        pendingConversation=""
        pendingPermission=null
        offline=false
        prefs.edit().apply { prefs.all.keys.filter { it.startsWith("draft.") || it.startsWith("quote.") }.forEach { remove(it) } }.apply()
        current=""
        activeDialog?.dismiss()
        calls.close()
        live?.stop()
        live = null
        emotes=emptyList();emoteLoad?.cancel();files.reset();thumbs.evictAll();inviteNames.evictAll();messageTarget=""
        data = Obj()
        connected = false
        signIn()
    }
    internal fun resumeSession() {
        page("Dorham")
        val box = body()
        val status = text(t("Restoring your account…","در حال بازیابی حساب…"),18)
        add(box,status)
        task {
            try {
                if (withContext(Dispatchers.IO) { api.restore() }) loadHome() else reset()
            } catch (e: Exception) {
                if(e is java.io.IOException && e !is Refused) {
                    val saved=runCatching { withContext(Dispatchers.IO) { if(vault.read()!=null)cache.read("home") else null } }.getOrNull()
                    if(saved!=null && saved.child("me").str("id").isNotBlank()) {
                        offline=true
                        data=saved
                        fa=me.str("language")=="fa-IR"
                        home()
                        scheduleRecovery()
                        return@task
                    }
                }
                status.text = t("Unlock your phone and check your connection.","قفل گوشی و اتصال اینترنت را بررسی کنید.")
                add(box,button(t("Retry","تلاش دوباره"),PRIMARY) { resumeSession() })
                add(box,button(t("Switch connection","تغییر مسیر اتصال")) { switchRoute() })
                throw e
            }
        }
    }
    // Keep an open draft and the current scroll position while the network returns.
    internal fun scheduleRecovery() {
        if(!offline || recovery?.isActive==true)return
        val account=me.str("id")
        recovery=scope.launch {
            var wait=3000L
            while(isActive && offline && account==me.str("id")) {
                delay(wait)
                if(busy || !DorhamNotificationService.appVisible)continue
                try {
                    val snapshot=request("/bootstrap?sync=1")
                    if(!offline || me.str("id")!=account)return@launch
                    if(busy)continue
                    if(snapshot.child("me").str("id")!=account) { reset();return@launch }
                    data=snapshot
                    offline=false
                    if(me.flag("mustChangePassword")) { passwordChange();return@launch }
                    if(current.isNotBlank() && entries().none { it.id==current })home()
                    updateDock?.invoke()
                    refreshRail?.invoke()
                    refreshInbox?.invoke()
                    voiceDirectoryChanged?.invoke()
                    connectionChanged?.invoke()
                    startRealtime()
                    runCatching { remember("home",snapshot) }
                } catch(e:Refused) {
                    if(e.code=="REFRESH_INVALID") { reset();return@launch }
                    if(e.code=="PASSWORD_CHANGE_REQUIRED") { passwordChange();return@launch }
                } catch(e:Exception) { ensureActive() }
                wait=(wait*2).coerceAtMost(60000L)
            }
        }
    }
    internal fun switchRoute() {
        task {
            val backup = !DorhamRoutePlugin.backup
            val proxy = withContext(Dispatchers.IO) { if (backup) DorhamRoutePlugin.proxy() else java.net.Proxy.NO_PROXY }
            api.client = api.client.newBuilder().proxy(proxy).build()
            DorhamRoutePlugin.backup = backup
            socketGeneration++
            connected=false
            live?.stop()
            live = null
            if (me.has("id")) loadHome() else screen.post { resumeSession() }
        }
    }
    internal fun refresh() { if(offline)resumeSession() else task { loadHome() } }
    internal suspend fun loadHome() {
        try { data = request("/bootstrap?sync=1") }
        catch(e: Refused) {
            if (e.code != "PASSWORD_CHANGE_REQUIRED") throw e
            passwordChange()
            return
        }
        fa = me.str("language").ifBlank { if (fa) "fa-IR" else "en-US" } == "fa-IR"
        if (me.flag("mustChangePassword")) { passwordChange(); return }
        offline=false
        recovery?.cancel()
        runCatching { remember("home",data) }
        if(prefs.all.keys.any { it.startsWith("alerts.") })syncAlertPolicy()
        startRealtime()
        val uri=channelUri
        channelUri=null
        val id = pendingConversation
        pendingConversation = ""
        val target = entries().find { it.id == id }
        if (target != null) chat(target) else if(uri==null || !openChannelLink(uri)) home()
        maybeImportLegacy()
        if (invite.isNotEmpty()) {
            val code = invite
            invite = ""
            confirm(t("Join invited server?","عضویت در سرور دعوت‌شده؟")) { acceptInvite(code) }
        }
    }
    private fun startRealtime() {
        if (live == null) {
            val account = me.str("id")
            val serial=++socketGeneration
            live = Realtime(api) { name, payload ->
                scope.launch {
                    if (serial!=socketGeneration || account != me.str("id")) return@launch
                    calls.receive(name,payload)
                    gameChanged?.invoke(name,payload)
                    when (name) {
                        "revoked" -> reset()
                        "features:changed" -> {
                            emoteLoad?.cancel()
                            emotes=emptyList()
                            loadEmotes()
                            announcements?.let { showAnnouncements(it) }
                        }
                        "connection:latencies" -> emoteRefresh?.invoke()
                        "voice:tts-loading","voice:tts-progress","voice:tts" -> {
                            val key=payload.str("messageId").ifEmpty { payload.str("id").substringBefore("-tts-") }
                            if(name=="voice:tts")speechStatus.remove(key)
                            else if(key.isNotBlank()) {
                                while(speechStatus.size>=20)speechStatus.remove(speechStatus.keys.first())
                                val label=if(name=="voice:tts-loading")t("Loading…","در حال بارگیری…") else payload.str("percent")+"%"
                                speechStatus[key]=label
                                launch {
                                    delay(60000)
                                    if(speechStatus[key]==label) { speechStatus.remove(key);emoteRefresh?.invoke() }
                                }
                            }
                            emoteRefresh?.invoke()
                        }
                        "presence" -> {
                            val uid=payload.str("userId")
                            val online=payload.flag("online")
                            pendingPresence?.put(uid,online)
                            if(online)present.add(uid) else present.remove(uid)
                            presenceChanged?.invoke()
                        }
                        "typing" -> if(payload.str("conversationId")==current)onTyping?.invoke(payload)
                        "voice:directory" -> {
                            data.add("voicePresence",payload.get("items"))
                            voiceDirectoryChanged?.invoke()
                        }
                        "connected","disconnected" -> {
                            connected = name=="connected"
                            if(connected)loadPresence() else {
                                presenceFetch?.cancel()
                                pendingPresence=null
                                present.clear()
                                presenceChanged?.invoke()
                            }
                            socketLabel?.text = if (connected) "●" else "○"
                            socketLabel?.setTextColor(if(connected)MINT else SUB)
                            socketLabel?.contentDescription=if(connected)t("Connected","متصل") else t("Disconnected","قطع اتصال")
                            updateDock?.invoke()
                            connectionChanged?.invoke()
                            if (connected) { refreshChat?.invoke();updateInbox();flush() }
                        }
                        "state:changed" -> updateInbox()
                        "conversation:event","message","message:new" -> {
                            updateInbox()
                            if(name=="conversation:event")messageAlert(payload)
                            if(payload.str("conversationId").let { it.isEmpty() || it==current })refreshChat?.invoke()
                        }
                        else -> if (payload.str("conversationId") == current && current.isNotEmpty()) refreshChat?.invoke()
                    }
                }
            }.also { it.start(scope) }
        }
    }
    internal fun mutate(path:String, payload:Obj, method:String="POST") = task { request(path,payload,method); loadHome() }
}
