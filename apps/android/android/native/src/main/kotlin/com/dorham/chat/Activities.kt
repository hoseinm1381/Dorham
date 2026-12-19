package com.dorham.chat

import android.widget.*
import androidx.core.widget.doAfterTextChanged
import kotlinx.coroutines.*

/** Only the visible panel observes room invalidations. Keep queries and scroll position across refreshes. */
internal class MediaPanels(private val host:MainActivity) {
    private var channel=""
    private var musicRefresh:(suspend ()->Unit)?=null
    private var refresh:Job?=null
    private var fallback:Job?=null
    private var sound:android.app.Dialog?=null
    private var soundChannel=""
    fun leavePage() {
        refresh?.cancel()
        fallback?.cancel()
        musicRefresh=null
        channel=""
        sound=null
        soundChannel=""
    }
    fun sounds(id:String,dialog:android.app.Dialog?) {
        sound=dialog
        soundChannel=id
        dialog?.setOnDismissListener { if(sound===dialog)sound=null }
    }
    fun music(id:String,render:suspend ()->Unit) {
        channel=id
        musicRefresh=render
        fallback=host.scope.launch {
            while(isActive) {
                delay(15000)
                if(!host.connected && host.hasWindowFocus())receive("music:changed",obj("channelId" to id))
            }
        }
    }
    fun receive(type:String,event:Obj) {
        val id=event.str("channelId")
        val dialog=sound
        if(type!="music:changed" && dialog?.isShowing==true && host.activeDialog===dialog &&
            (id.isEmpty() || id==soundChannel)) {
            dialog.dismiss()
            val source=soundChannel
            val token=host.generation
            host.scope.launch {
                while(host.busy)delay(100)
                if(host.generation==token && source==soundChannel && host.activeDialog?.isShowing!=true)
                    host.soundboard(source)
            }
        }
        val update=musicRefresh ?: return
        if(type!="connected" && !(type=="music:changed" && channel==id))return
        refresh?.cancel()
        refresh=host.scope.launch {
            delay(180)
            while(host.busy || host.activeDialog?.isShowing==true || !host.hasWindowFocus())delay(250)
            try { update() } catch(e:CancellationException) { throw e }
            catch(e:Exception) { if(host.hasWindowFocus())host.problem(e) }
        }
    }
}

internal fun MainActivity.soundboard(channel:String) = task {
    val token=generation
    val server=data.rows("channels").firstOrNull { it.str("id")==channel }?.str("serverId")
    val policy=request("/features/soundboard/$channel")
    val options=mutableListOf<Pair<String,()->Unit>>()
    if(policy.flag("manageSounds"))options+=t("Toggle room sounds","تغییر وضعیت صداهای اتاق") to {
        task { request("/features/soundboard/$channel",obj("enabled" to !policy.flag("enabled")),"PUT") }
    }
    val catalog=request("/features")
    if(generation!=token)return@task
    if(policy.flag("manageSounds") && !server.isNullOrBlank()) {
        options+=t("Upload server sound","بارگذاری افکت سرور") to { soundUpload("/features/servers/$server/sounds") }
        options+=t("Remove server sound","حذف افکت سرور") to {
            choices(t("Remove","حذف"),catalog.rows("catalog").filter { it.str("kind")=="sound" && it.str("serverId")==server }.map { clip ->
                clip.str("label") to { confirm(clip.str("label")+"?") { task { request("/features/servers/$server/sounds/"+clip.str("id"),Obj(),"DELETE") } } }
            })
        }
    }
    if(catalog.child("grants").has("soundboardPlus"))options+=t("Submit sound","ارسال افکت برای تأیید") to { soundUpload("/features/sounds") }
    if(policy.flag("enabled"))for(clip in catalog.rows("catalog")) {
        if(clip.str("kind")!="sound" || !clip.flag("active") || !clip.flag("usable"))continue
        if(clip.str("serverId").isNotBlank() && clip.str("serverId")!=server)continue
        options+=clip.str("label") to { task { live?.ack("soundboard:play",obj("id" to clip.str("id"))) } }
    }
    val clips=options.toList()
    if(policy.flag("enabled"))options.add(0,t("Search sounds","جستجوی افکت") to {
        prompt(t("Search","جستجو")) { q->
            choices(q,clips.filter { it.first.contains(q,true) })
            calls.panels.sounds(channel,activeDialog)
        }
    })
    choices(t("Soundboard","افکت‌های صوتی")+if(policy.flag("enabled"))"" else t(" · Disabled"," · غیرفعال"),options)
    calls.panels.sounds(channel,activeDialog)
}

internal fun MainActivity.music(channel:String):Unit = task {
    val route="/voice/$channel/music"
    val start=generation
    val initial=request(route)
    if(start!=generation)return@task
    page(t("Music","موسیقی")) { home() }
    val token=generation
    val box=body()
    val scroll=box.parent as ScrollView
    val search=input(t("Title, artist or album","عنوان، خواننده یا آلبوم"))
    var filter="all"
    val library=column()
    var librarySource=initial
    val player=column()
    add(box,player)
    fun redraw() {
        library.removeAllViews()
        val tracks=librarySource.rows("library")
        val account=me.str("id")
        fun key(track:Obj)=musicFavoriteKey(account,track.str("id"))
        fun star(track:Obj)=prefs.getBoolean(key(track),false)
        val query=search.text.toString()
        val album=albumTrackIds(tracks,query)
        if(album.size>1 && librarySource.flag("canRequest"))add(library,button(t("Add album","افزودن آلبوم")+" · "+album.size,PRIMARY) {
            sendMusic(channel,"import",obj("tracks" to album))
        })
        val rows=tracks.filter { libraryMatches(it,query,filter,star(it)) }
        if(rows.isEmpty())add(library,text(t("No matching tracks","آهنگی پیدا نشد"),14,SUB))
        var shown=0
        fun next() {
            for(track in rows.drop(shown).take(40)) {
                val line=row()
                val label=listOf("title","artist","album").map { track.str(it) }.filter { it.isNotBlank() }.joinToString(" · ")
                add(line,button(label) {
                    val params=obj("track" to track.str("id"))
                    if(librarySource.flag("canDJ") && librarySource.child("state").child("current").has("id")) {
                        choices(track.str("title"),listOf(
                            t("Add to queue","افزودن به صف") to { sendMusic(channel,"add",params) },
                            t("Play next","پخش بعدی") to { params.addProperty("next",true);sendMusic(channel,"add",params) }
                        ))
                    } else sendMusic(channel,"add",params)
                }.apply { isEnabled=librarySource.flag("canRequest") },true)
                add(line,button(if(star(track))"♥" else "♡") {
                    prefs.edit().putBoolean(key(track),!star(track)).apply()
                    redraw()
                }.apply {
                    minWidth=dp(44)
                    minimumWidth=dp(44)
                    contentDescription=if(star(track))t("Remove from favorites","حذف از علاقه‌مندی‌ها") else t("Add to favorites","افزودن به علاقه‌مندی‌ها")
                })
                add(library,line)
                shown++
            }
            if(shown<rows.size)add(library,button(t("More tracks","آهنگ‌های بیشتر")) {
                library.removeViewAt(library.childCount-1)
                next()
            })
        }
        next()
    }
    add(box,search)
    add(box,button(t("All tracks · Favorites · Radio","همهٔ آهنگ‌ها · علاقه‌مندی‌ها · رادیو")) {
        choices(t("Library","کتابخانه"),listOf("all" to t("All tracks","همه"),"favorites" to t("Favorites","علاقه‌مندی‌ها"),"radio" to t("Radio","رادیو")).map { (id,title)->
            ((if(filter==id)"✓ " else "")+title) to { filter=id;redraw() }
        })
    })
    add(box,library)
    search.doAfterTextChanged { redraw() }
    redraw()
    fun render(result:Obj) {
        val y=scroll.scrollY
        val changed=librarySource.get("library")!=result.get("library") || librarySource.flag("canRequest")!=result.flag("canRequest")
        librarySource=result
        player.removeAllViews()
        renderPlayer(channel,player,result)
        if(changed)redraw()
        scroll.post { if(token==generation)scroll.scrollTo(0,y) }
    }
    render(initial)
    calls.panels.music(channel) {
        val update=request(route)
        if(token==generation && activeDialog?.isShowing!=true)render(update)
        else if(token==generation)calls.panels.receive("music:changed",obj("channelId" to channel))
    }
}
private fun MainActivity.sendMusic(channel:String,key:String,params:Obj) {
    params.addProperty("action",key)
    val serial=generation
    task {
        request("/voice/$channel/music",params)
        if(serial==generation)calls.panels.receive("music:changed",obj("channelId" to channel))
    }
}
private fun MainActivity.renderPlayer(channel:String,box:LinearLayout,result:Obj) {
    val state=result.child("state")
    val playing=state.child("current")
    val queue=state.rows("queue")
    fun command(key:String,params:Obj=Obj()) {
        sendMusic(channel,key,params)
    }
    add(box,text(playing.child("track").str("title").ifBlank { t("Queue","صف پخش") },19,LILAC))
    val status=when {
        state.flag("disconnected")->t("Music disconnected","اتصال موسیقی قطع شد")
        state.child("policy").flag("disabled")->t("Disabled in this channel","در این کانال غیرفعال است")
        else->state.str("status")
    }
    add(box,text(listOf(status,playing.str("name"),state.str("message")).filter { it.isNotBlank() }.joinToString(" · "),14,SUB))
    val controls=row()
    val actions = if(playing.has("id"))listOf("previous","pause","resume","skip") else listOf("start","shuffle","stop")
    for(key in actions) {
        val title=when(key) {
            "previous" -> "⏮"
            "pause" -> "Ⅱ"
            "start","resume" -> "▶"
            "skip" -> "⏭"
            "shuffle" -> t("Shuffle","تصادفی")
            else -> "■"
        }
        add(controls,button(title) { command(key,if(key=="skip")obj("entry" to playing.str("id")) else Obj()) }.apply { contentDescription=key },true)
    }
    add(box,controls)
    musicTools(channel,box,result,::command)
    add(box,button(t("Queue options","تنظیمات صف")) {
        choices(t("Music","موسیقی"),listOf(
            t("Shuffle","تصادفی") to { command("shuffle") },
            t("Undo","بازگردانی") to { command("undo") },
            t("Vote to skip","رأی به رد کردن") to { command("vote",obj("entry" to playing.str("id"))) },
            t("Repeat track","تکرار آهنگ") to { command("repeat",obj("value" to "track")) },
            t("Repeat queue","تکرار صف") to { command("repeat",obj("value" to "queue")) },
            t("Repeat off","بدون تکرار") to { command("repeat",obj("value" to "off")) },
            t("Add link","افزودن لینک") to { prompt("URL") { command("addLink",obj("url" to it)) } },
            t("Stop","توقف") to { command("stop") }
        ))
    })
    for(entry in queue)add(box,button(entry.child("track").str("title")) {
        choices(entry.child("track").str("title"),listOf(
            t("Move","جابجایی") to { prompt("1–"+queue.size) { index ->
                index.toIntOrNull()?.takeIf { it in 1..queue.size }?.let { command("move",obj("index" to it-1,"entry" to entry.str("id"),"revision" to state.get("revision"))) }
            } },
            t("Remove","حذف") to { command("remove",obj("entry" to entry.str("id"))) }
        ))
    })
}
