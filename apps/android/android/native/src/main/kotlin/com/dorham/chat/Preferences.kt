package com.dorham.chat

import android.app.*
import android.content.Intent
import android.graphics.Color
import android.media.*
import android.provider.Settings
import android.widget.*
import kotlinx.coroutines.*
import org.json.JSONObject

private val palettes=linkedMapOf(
    "Dark" to "1c1d23 121318 25262e 363844 2b2d36",
    "Ash" to "2b2d31 1c1d22 23242a 474a52 36393f",
    "Onyx" to "09090c 000000 111115 27272c 1c1c22",
    "Light" to "ffffff e3e5e8 f2f3f5 d5dbeb e8ebf1",
    "Dorham" to "19182a 0d0c18 232236 433e61 302d48",
    "Ocean" to "102334 091724 183649 2c536c 1f4055",
    "Forest" to "122720 081911 1a352b 31564a 254437",
    "Ember" to "2c1d1b 170d0c 3b2724 63403b 4c312c",
    "Dusk" to "271d32 191020 33263f 544367 413250",
    "High contrast" to "000000 000000 111111 444444 222222")
internal fun MainActivity.applyPalette() {
    val key=prefs.getString("palette","Dark")
    val colors=(palettes[key] ?: palettes.getValue("Dark")).split(" ").map { Color.parseColor("#"+it) }
    CANVAS=colors[0];RAIL=colors[1];SURFACE=colors[2];HIGHLIGHT=colors[3];PANEL=colors[4]
    val light=key=="Light"
    INK=if(light)0xff171920.toInt() else -0xb0a05
    SUB=if(light)0xff44495b.toInt() else if(key=="High contrast")Color.WHITE else -0x55513b
    LILAC=if(light)0xff4248ae.toInt() else -0x484d01
    MINT=if(light)0xff087354.toInt() else 0xff81e6c6.toInt()
}
internal fun MainActivity.interfaceSettings() {
    page(t("Interface & text","ظاهر و متن")) { settings() }
    val list=body()
    add(list,checkRow(t("Classic navigation","ناوبری کلاسیک"),prefs.getBoolean("classic",false)) { prefs.edit().putBoolean("classic",it).apply() })
    add(list,checkRow(t("Larger chat text","متن درشت‌تر در چت"),prefs.getBoolean("largeChat",false)) { prefs.edit().putBoolean("largeChat",it).apply() })
    for(name in palettes.keys)add(list,button(name,if(name==prefs.getString("palette","Dark"))PRIMARY else PANEL) {
        prefs.edit().putString("palette",name).apply();applyPalette();interfaceSettings()
    })
}
internal fun MainActivity.slider(title:String,value:Int,maxValue:Int,done:(Int)->Unit) {
    val panel=column()
    val label=text("$title · $value%",17)
    val seek=SeekBar(this).apply {
        max=maxValue;progress=value.coerceIn(0,maxValue)
        setOnSeekBarChangeListener(object:SeekBar.OnSeekBarChangeListener {
            override fun onProgressChanged(bar:SeekBar,v:Int,user:Boolean) { label.text="$title · $v%" }
            override fun onStartTrackingTouch(bar:SeekBar) {}
            override fun onStopTrackingTouch(bar:SeekBar) {}
        })
    }
    add(panel,label);add(panel,seek)
    activeDialog=AlertDialog.Builder(this).setView(panel).setPositiveButton(android.R.string.ok) { _,_-> done(seek.progress) }
        .setNegativeButton(android.R.string.cancel,null).show()
}
internal fun MainActivity.cue(kind:String,tone:Int=ToneGenerator.TONE_PROP_BEEP) {
    if(me.str("status")=="busy" || !prefs.getBoolean("cue.$kind",true))return
    val volume=prefs.getInt("cue.level",55)
    if(volume==0)return
    runCatching {
        val player=ToneGenerator(AudioManager.STREAM_NOTIFICATION,volume)
        player.startTone(tone,130)
        android.os.Handler(mainLooper).postDelayed({ player.release() },300)
    }
}
internal fun MainActivity.alerts() {
    page(t("Sounds & alerts","صدا و اعلان‌ها")) { settings() }
    val box=body()
    for((key,label) in listOf("game" to t("Game sounds","صدای بازی‌ها"),"messages" to t("Message sounds","صدای پیام"),"voice" to t("Voice join, leave and mute sounds","صدای ورود، خروج و قطع میکروفن")))
        add(box,checkRow(label,prefs.getBoolean("cue.$key",true)) { prefs.edit().putBoolean("cue.$key",it).apply() })
    add(box,button(t("Notification volume","بلندی صدا")) {
        slider(t("Volume","صدا"),prefs.getInt("cue.level",55),100) { prefs.edit().putInt("cue.level",it).apply();cue("messages") }
    })
    add(box,button(t("Preview","پیش‌نمایش")) { cue("messages") })
    add(box,button(t("Send test notification","ارسال اعلان آزمایشی")) {
        if(!DorhamNotificationService.permitted(this))notice(t("Enable notifications first","ابتدا اعلان‌ها را فعال کن"))
        else {
            val manager=getSystemService(NotificationManager::class.java)
            val channel="dorham.messages"
            manager.createNotificationChannel(NotificationChannel(channel,t("Messages","پیام‌ها"),NotificationManager.IMPORTANCE_DEFAULT))
            manager.notify(8115,Notification.Builder(this,channel).setSmallIcon(applicationInfo.icon).setContentTitle("Dorham")
                .setContentText(t("Test notification","اعلان آزمایشی")).setTimeoutAfter(15000).build())
        }
    })
    fun open(intent:Intent) { runCatching { startActivity(intent) }.onFailure { notice(t("Settings unavailable","تنظیمات در دسترس نیست")) } }
    add(box,button(t("Connection notice","اعلان اتصال")) {
        open(Intent(Settings.ACTION_CHANNEL_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE,packageName).putExtra(Settings.EXTRA_CHANNEL_ID,"dorham.connection"))
    })
    add(box,button(t("Background battery settings","تنظیمات باتری در پس‌زمینه")) { open(Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS)) })
}
internal fun MainActivity.alertSource(id:String):String {
    val uid=me.str("id")
    if(prefs.contains("alerts.$uid.$id"))return id
    return data.rows("channels").firstOrNull { it.str("conversationId")==id }?.str("serverId") ?: id
}
internal fun MainActivity.syncAlertPolicy() {
    val uid=me.str("id")
    val store=NotificationStore(this)
    val times=JSONObject()
    val muted=mutableSetOf<String>()
    for(entry in entries()) {
        val key=alertSource(entry.id)
        if(prefs.getString("alerts.$uid.$key","important")=="silent")muted.add(entry.id)
        times.put(entry.id,prefs.getLong("quiet.$uid.$key",0))
    }
    store.replaceRules(BASE,uid,muted,times)
}
internal fun MainActivity.alertRules(id:String,server:Boolean=false) {
    val uid=me.str("id")
    val key="alerts.$uid.$id"
    fun set(mode:String,minutes:Int=0) {
        val until=if(minutes==0)0L else System.currentTimeMillis()+minutes*60000L
        prefs.edit().putLong("quiet.$uid.$id",until).putString(key,mode).apply()
        syncAlertPolicy()
        notice(t("Saved","ذخیره شد"))
    }
    val old=prefs.getString("alerts.$uid."+alertSource(id),"important")?:"important"
    val inherited=mutableListOf<Pair<String,()->Unit>>()
    if(!server && data.rows("channels").any { it.str("conversationId")==id }) {
        inherited+=t("Use server settings","استفاده از تنظیمات سرور") to {
            prefs.edit().remove(key).remove("quiet.$uid.$id").apply()
            syncAlertPolicy()
        }
    }
    choices(t("Notifications","اعلان‌ها"),inherited+listOf(
        t("All messages in app","همهٔ پیام‌ها در برنامه") to { set("all") },
        t("Direct messages & mentions","پیام خصوصی و اشاره‌ها") to { set("important") },
        t("Silent","ساکت") to { set("silent") },
        t("Unmute","فعال کردن") to { set(if(old=="silent")"important" else old) }
    )+listOf(15,60,480).map { min-> t("Mute (minutes)","سکوت (دقیقه)")+" · $min" to { set(if(old=="silent")"important" else old,min) } })
}
internal fun MainActivity.messageAlert(event:Obj) {
    val id=event.str("conversationId")
    val msg=event.child("payload")
    val uid=me.str("id")
    if(!hasWindowFocus() || event.str("kind")!="message" || id==current || msg.str("id")==lastAlert || msg.child("author").str("id")==uid)return
    if(data.rows("blockedUsers").any { it.str("id")==msg.child("author").str("id") })return
    val rule=alertSource(id)
    val mode=prefs.getString("alerts.$uid.$rule","important")
    if(mode=="silent" || prefs.getLong("quiet.$uid.$rule",0)>System.currentTimeMillis())return
    if(mode=="all" || msg.rows("mentions").any { it.str("userId")==uid } || data.rows("dms").any { it.str("id")==id }) {
        lastAlert=msg.str("id")
        cue("messages")
        alertBanner?.let { screen.removeView(it) }
        val row=row().apply { background=round(HIGHLIGHT,12) }
        val sender=msg.child("author").str("displayName")
        val chatTitle=entries().find { it.id==id }?.title.orEmpty()
        add(row,button("$sender · $chatTitle",HIGHLIGHT) {
            entries().find { it.id==id }?.let { messageTarget=msg.str("id");chat(it) }
        },true,0)
        row.addView(icon(Mark.CLOSE,t("Dismiss","بستن")) { screen.removeView(row);alertBanner=null })
        screen.addView(row,0)
        alertBanner=row
        row.postDelayed({ if(alertBanner===row) { screen.removeView(row);alertBanner=null } },8000)
    }
}
