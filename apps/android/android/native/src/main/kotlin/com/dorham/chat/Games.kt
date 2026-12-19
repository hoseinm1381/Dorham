package com.dorham.chat

import android.graphics.*
import android.view.*
import android.widget.*
import kotlinx.coroutines.*

internal fun gameUrl(path:String) = path + (if ('?' in path) "&" else "?") + "clientVersion=2.7.4"

internal val games=linkedMapOf("poker" to 8,"domino" to 4,"telephone" to 8,"drawing" to 8,"words" to 8,
        "ludo" to 4,"four" to 2,"rps" to 16,"high-low" to 16,"target-dice" to 16,"odd-one" to 16,
        "color-sequence" to 16,"memory-match" to 8,"number-hunt" to 8,"treasure-grid" to 4)
internal fun gameSettings(key:String,fa:Boolean) = obj("maxPlayers" to games.getValue(key),"seconds" to if(key in listOf("telephone","words"))90 else 60,
    "rounds" to 1,"language" to if(fa)"fa" else "en","domino" to "draw","chips" to 1000,"blind" to 20)

internal class Games(private val host: MainActivity, private val channel: String) {
    private var id=""
    private var chess=false
    private var game=Obj()
    private var watch:Job?=null
    private var selected:Int?=null
    private var buy=""
    private var revision=0
    private var rendering=0
    private var flipped=false
    private var penColor="#20232b"
    private var penWidth=7
    private val events=kotlinx.coroutines.channels.Channel<Unit>(kotlinx.coroutines.channels.Channel.CONFLATED)
    private var clock:Job?=null
    private val title get()=host.t("Games","بازی‌ها")
    private fun name(key:String):String {
        val fa=mapOf("poker" to "پوکر","domino" to "دومینو","telephone" to "تلفن نقاشی","drawing" to "نقاشی و حدس","words" to "سرنخ تیمی","ludo" to "منچ","four" to "دوز چهار‌تایی","rps" to "سنگ کاغذ قیچی","high-low" to "بالاتر یا پایین‌تر","target-dice" to "تاس هدف","odd-one" to "متفاوت را پیدا کن","color-sequence" to "ترتیب رنگ‌ها","memory-match" to "حافظه","number-hunt" to "حدس عدد","treasure-grid" to "گنج‌یابی","chess" to "شطرنج")
        return host.t(key.replace('-',' ').replaceFirstChar { it.uppercase() },fa[key]?:key)
    }
    private val route get()=if(chess)"/chess/$id" else gameUrl("/games/$id")

    fun catalog() {
        watch?.cancel()
        clock?.cancel()
        val previous=id
        if(!chess && previous.isNotEmpty())host.scope.launch { runCatching { host.live?.ack("game:unwatch",obj("id" to previous)) } }
        host.task {
            val list=host.request(gameUrl("/games?channelId=$channel"))
            host.page(title) { host.home() }
            val box=host.body()
            val page=host.generation
            var refresh:Job?=null
            host.gameChanged={ type,event ->
                if(type=="connected" || (type in listOf("game:changed","chess:changed") &&
                    event.str("channelId")==channel && event.flag("directoryChanged"))) {
                    refresh?.cancel()
                    refresh=host.scope.launch {
                        delay(350)
                        if(page==host.generation && !host.busy && host.hasWindowFocus())catalog()
                    }
                }
            }
            host.add(box,host.button(host.t("Refresh","تازه‌سازی")) { catalog() })
            for(section in listOf("chess","games")) for(session in list.rows(section)) {
                val label=if(section=="chess") {
                    val mode=if(session.str("mode")=="elixer")say("Elixer","الیکسیر") else name("chess")
                    val seat=if(session.flag("openSeat"))say("Open seat","جای خالی") else session.str("status")
                    mode+" · "+session.str("hostName")+"   "+session.str("minutes")+"+"+session.str("increment")+"   "+seat
                }
                else name(session.str("kind"))+" · "+session.str("hostName")+"  "+session.str("players")+"/"+session.str("maxPlayers")
                host.add(box,host.button(label,PRIMARY) {
                    chess=section=="chess";id=session.str("id")
                    host.task { open(host.request(route)) }
                })
            }
            host.add(box,host.text(host.t("Start a game","ساخت بازی"),18))
            host.add(box,host.button(host.t("Chess","شطرنج")) {
                host.choices(title,listOf("standard","elixer").map { mode ->
                    (if(mode=="standard")say("Standard","معمولی") else say("Elixer","الیکسیر")) to { host.choices(title,listOf("Open seat","Easy","Medium","Hard").map { option ->
                        option to { setup("chess",mode,option) }
                    }) }
                })
            })
            for(key in games.keys) host.add(box,host.button(name(key)) { setup(key) })
        }
    }
    private fun setup(key:String,mode:String="",option:String="") {
        host.page(name(key)) { catalog() }
        box=host.body()
        note(gameGuide(key,host.fa))
        val settings=if(key=="chess")obj("minutes" to 10,"increment" to 0) else gameSettings(key,host.fa)
        fun choice(field:String,title:String,values:List<Any>) {
            val selector=host.button("") {}
            fun update() { selector.text=title+"  ·  "+settings.str(field) }
            update()
            selector.setOnClickListener {
                host.choices(title,values.map { value -> value.toString() to {
                    settings.add(field,gson.toJsonTree(value))
                    update()
                } })
            }
            host.add(box,selector)
        }
        if(key=="chess") {
            choice("minutes",host.t("Minutes","دقیقه"),listOf(3,5,10,15))
            choice("increment",host.t("Increment (seconds)","افزایش زمان (ثانیه)"),listOf(0,2,5,10))
        } else {
            val min=when(key) { "telephone"->3;"words"->4;else->2 }
            choice("maxPlayers",host.t("Players","بازیکنان"),(min..games.getValue(key)).toList())
            if(key=="domino")choice("domino",host.t("Mode","حالت"),listOf("draw","block"))
            if(key in listOf("drawing","telephone","words")) {
                choice("seconds",host.t("Round seconds","زمان هر دور (ثانیه)"),listOf(45,60,90))
                if(key!="telephone")choice("language",host.t("Word language","زبان واژه‌ها"),listOf("fa","en"))
                if(key=="drawing")choice("rounds",host.t("Rounds per player","دور برای هر بازیکن"),listOf(1,2,3))
            }
            if(key=="poker") {
                note(host.t("Play chips only. No cash value.","ژتون‌ها فقط برای بازی‌اند و ارزش پولی ندارند."))
                choice("chips",host.t("Starting chips","ژتون اولیه"),listOf(1000,2000))
                choice("blind",host.t("Big blind","بیگ بلایند"),listOf(10,20,50))
            }
        }
        host.add(box,host.button(host.t("Create game","ساخت بازی"),PRIMARY) {
            host.task {
                chess=key=="chess"
                if(chess) {
                    val server=host.data.rows("channels").first { it.str("id")==channel }.str("serverId")
                    val payload=settings.deepCopy()
                    payload.addProperty("serverId",server)
                    payload.addProperty("channelId",channel)
                    payload.addProperty("mode",mode)
                    if(option=="Open seat")payload.addProperty("openSeat",true) else payload.addProperty("difficulty",option)
                    open(host.request("/chess",payload))
                } else open(host.request(gameUrl("/games"),obj("channelId" to channel,"kind" to key,"settings" to settings)))
            }
        })
    }
    private fun subscribe() {
        val current=id
        host.scope.launch {
            val response=runCatching { host.live?.ack("game:watch",obj("id" to current,"clientVersion" to "2.7.4","deltas" to true)) }.getOrNull()
            if(current==id && host.generation==rendering && response!=null && response.str("id")==id && response.number("revision")>revision &&
                !host.busy && !drawingTouch && host.hasWindowFocus())draw(response)
        }
    }
    private fun open(value:Obj) {
        draw(value)
        watch?.cancel()
        watch=host.scope.launch {
            val watchId=id
            val needsWatch=!chess
            if(needsWatch)subscribe()
            while(isActive && rendering==host.generation && game.str("status")!="finished") {
                withTimeoutOrNull(4000) { events.receive() }
                if(!host.hasWindowFocus() || host.busy || drawingTouch || rendering!=host.generation)continue
                val update=runCatching { host.request(route) }.getOrNull() ?: continue
                if(!host.busy && !drawingTouch && update.str("id")==id && rendering==host.generation && (update.str("revision").toIntOrNull()?:0)>revision)draw(update)
            }
            if(needsWatch)runCatching { host.live?.ack("game:unwatch",obj("id" to watchId)) }
        }
    }
    private fun command(kind:String,action:Obj?=null) {
        val payload=obj("kind" to kind,"revision" to revision)
        if(action!=null)payload.add("action",action)
        host.task {
            val before=rendering
            val updated=try { host.request(route,payload) } catch(e:Refused) {
                if(e.status==409)events.trySend(Unit)
                throw e
            }
            if(before!=rendering || updated.str("id")!=id)return@task
            if(host.generation!=rendering)return@task
            if(kind in listOf("leave","close","cancel"))host.screen.post { catalog() }
            else draw(updated)
        }
    }
    private fun act(type:String,vararg values:Pair<String,Any?>) = command("action",obj("type" to type,*values))
    private lateinit var box: LinearLayout
    private fun note(label:String) { if(label.isNotBlank())host.add(box,host.text(label,16,SUB)) }
    private fun button(label:String,click:()->Unit) { host.add(box,host.button(label,PANEL,click)) }
    private fun grid(labels:List<String>, columns:Int, color:(Int)->Int={ PANEL }, enabled:(Int)->Boolean={ true }, hit:(Int)->Unit) {
        for(line in labels.indices.chunked(columns)) {
            val row=host.row().apply { layoutDirection=View.LAYOUT_DIRECTION_LTR }
            for(i in line)host.add(row,host.button(labels[i],color(i)) { hit(i) }.apply {
                setPadding(0,0,0,0)
                textSize=if(columns>=7)20f else 15f
                stateListAnimator=null
                isEnabled=enabled(i)
                alpha=.55f;animate().alpha(1f).setDuration(140).start()
                minWidth=0; minimumWidth=0
                contentDescription=labels[i]+" "+(i+1)
            },true,1)
            if(line.size<columns)row.addView(Space(host),LinearLayout.LayoutParams(0,1,(columns-line.size).toFloat()))
            host.add(box,row,false,0)
        }
    }
    private fun say(en:String,fa:String)=host.t(en,fa)
    private fun lead(line:String,color:Int=LILAC) {
        host.add(box,host.text(line,17,color).apply {
            background=host.round(SURFACE,12)
            setTypeface(null,Typeface.BOLD)
        })
    }
    private fun details(title:String, body:String) {
        if(body.isBlank())return
        button(title) {
            val scroll=ScrollView(host).apply { addView(host.text(body).apply { setTextIsSelectable(true) }) }
            host.activeDialog=android.app.AlertDialog.Builder(host).setTitle(title).setView(scroll)
                .setPositiveButton(android.R.string.ok,null).show()
        }
    }
    private fun tools(kind:String) {
        val row=host.row()
        host.add(row,host.button(say("How to play","راهنمای بازی")) {
            host.activeDialog=android.app.AlertDialog.Builder(host).setTitle(name(kind)).setMessage(gameGuide(kind,host.fa))
                .setPositiveButton(android.R.string.ok,null).show()
        },true)
        host.add(row,host.button(say("Game sounds","صدای بازی")) {
            val enabled=host.prefs.getBoolean("cue.game",true)
            host.choices(say("Game sounds","صدای بازی"),listOf(
                (if(enabled)say("Mute","بی‌صدا") else say("Unmute","فعال")) to {
                    host.prefs.edit().putBoolean("cue.game",!enabled).apply()
                    sound("turn")
                },
                say("Volume","بلندی صدا") to {
                    host.slider(say("Game volume","بلندی صدای بازی"),host.prefs.getInt("game.volume",55),100) {
                        host.prefs.edit().putInt("game.volume",it).apply()
                        sound("success")
                    }
                }
            ))
        },true)
        host.add(box,row,false,0)
    }
    private var tune:Job?=null
    private fun sound(cue:String) {
        if(host.calls.gameAudioSilenced || !host.prefs.getBoolean("cue.game",true) || host.me.str("status")=="busy" || !host.hasWindowFocus())return
        val volume=host.prefs.getInt("game.volume",host.prefs.getInt("cue.level",55)).coerceIn(0,100)
        if(volume==0)return
        val notes=when(cue) {
            "roll" -> listOf(2,5,8)
            "card" -> listOf(9,4)
            "turn" -> listOf(1,6)
            "success" -> listOf(2,6,9)
            "finish" -> listOf(1,4,6,9)
            "clock" -> listOf(5,5)
            "miss" -> listOf(7,1)
            "capture" -> listOf(8,3)
            "deploy" -> listOf(3,5,7)
            "check" -> listOf(9,2,9)
            "promote" -> listOf(1,6,8,9)
            else -> listOf(4)
        }
        tune?.cancel()
        tune=host.scope.launch {
            val player=runCatching { android.media.ToneGenerator(android.media.AudioManager.STREAM_MUSIC,volume) }.getOrNull()?:return@launch
            try {
                for(tone in notes) {
                    if(!host.hasWindowFocus())break
                    player.startTone(tone,62)
                    delay(90)
                }
            } finally { player.release() }
        }
    }
    private fun eventCue(previous:Obj,next:Obj):String? {
        val s=next.child("state")
        val past=previous.child("state")
        val self=next.number("self")
        val last=next.array("log").lastOrNull()?.asString.orEmpty()
        return when {
            next.str("status")=="finished" -> "finish"
            chess && next.flag("check") -> "check"
            chess && last.contains("=") -> "promote"
            chess && last.contains("@") -> "deploy"
            chess && next.child("position").array("board").count { it.asString!="" } <
                previous.child("position").array("board").count { it.asString!="" } -> "capture"
            s.str("phase")=="quick-reveal" && self>=0 -> if((s.at("gains",self).toIntOrNull()?:0)>0)"success" else "miss"
            s.str("phase")=="quick-pair" -> if(s.numbers("flipped").all { it!=null && s.at("matched",it)=="true" })"success" else "miss"
            s.str("die")!=past.str("die") || s["dice"]!=past["dice"] -> "roll"
            next.str("kind")=="poker" || s["cards"]!=past["cards"] -> "card"
            next.canAct() && !previous.canAct() -> "turn"
            s["scores"]!=past["scores"] -> "success"
            s["picture"]!=past["picture"] -> null
            else -> "move"
        }
    }
    private var warned=""
    private fun countdown() {
        clock?.cancel()
        if(game.str("status")=="finished" || game.gameSeconds(0)<=0)return
        val label=when {
            game.reconnecting() -> say("Reconnecting","اتصال مجدد")
            game.str("status")=="waiting" -> say("Lobby closes in","بسته شدن اتاق")
            game.child("state").str("phase") in listOf("reveal","quick-reveal") -> say("Next round","دور بعد")
            else -> say("Remaining","زمان باقی‌مانده")
        }
        val timer=host.text("",15,MINT)
        val bar=ProgressBar(host,null,android.R.attr.progressBarStyleHorizontal).apply { max=game.gameSeconds(0).toInt() }
        host.add(box,timer,false,0)
        host.add(box,bar,false,0)
        val version=rendering
        val start=android.os.SystemClock.elapsedRealtime()
        clock=host.scope.launch {
            while(version==host.generation) {
                val seconds=game.gameSeconds(android.os.SystemClock.elapsedRealtime()-start).toInt()
                val warning=seconds in 1..5 && game.canAct()
                timer.text=label+"   %d:%02d".format(seconds/60,seconds%60)
                timer.setTextColor(if(warning)ALERT else MINT)
                bar.progress=seconds
                if(warning && warned!=game.str("deadline")) {
                    warned=game.str("deadline")
                    sound("clock")
                }
                if(seconds==0) { events.trySend(Unit);break }
                delay(240)
            }
        }
    }
    internal fun draw(value:Obj) {
        id=value.str("id")
        chess=value.has("position")
        val same=game.str("id")==value.str("id") && rendering==host.generation && ::box.isInitialized
        val offset=if(same)(box.parent as? ScrollView)?.scrollY?:0 else 0
        if(same && value.str("revision")!=game.str("revision"))eventCue(game,value)?.let(::sound)
        if(!same) {
            drawingTouch=false
            flipped=chess && host.me.str("id")==value.str("blackId")
            warned=""
        }
        selected=null
        buy=""
        game=value
        revision=value.number("revision",0)
        val kind=if(chess)"chess" else value.str("kind")
        host.page(name(kind)) { catalog() }
        rendering=host.generation
        host.gameChanged={ type,event->
            if(type=="connected") {
                if(!chess)subscribe()
                events.trySend(Unit)
            } else if(type in listOf("game:changed","game:canvas","chess:changed") && event.str("id")==id &&
                (chess || event.number("revision")>revision)) {
                val next=if(!chess && !host.busy && !drawingTouch && host.hasWindowFocus())
                    runCatching { game.advanceGame(event,type=="game:canvas") }.getOrNull() else null
                if(next!=null)draw(next) else events.trySend(Unit)
            }
        }
        box=host.body()
        if(offset>0)(box.parent as? ScrollView)?.let { scroller-> scroller.post { scroller.scrollTo(0,offset) } }
        val status=value.str("status")
        if(value.str("result").isNotBlank())lead(value.str("result"),MINT)
        if(chess) {
            drawChess()
            tools(kind)
            return
        }
        val state=value.child("state")
        val self=value.number("self")
        val turn=state.number("turn")
        val playing=status=="playing"
        if(status=="waiting")lead(say("Lobby","اتاق انتظار")+" · "+value.str("players")+" / "+value.str("maxPlayers"))
        if(self<0)note(say("Spectating","تماشاگر"))
        if(playing && !game.reconnecting()) {
            val message=when {
                value.canAct() -> say("Your turn","نوبت توست")
                state.str("phase")=="quick-watch" -> say("Watch the pattern","ترتیب را به خاطر بسپار")
                state.str("phase")=="between" -> say("Waiting for the host","منتظر میزبان")
                turn>=0 -> say("Turn","نوبت")+" · "+value.seat(turn)
                else -> say("Waiting for players","منتظر بازیکنان")
            }
            lead(message,if(value.canAct())MINT else LILAC)
        }
        countdown()
        val seats=value.rows("seats")
        val scores=seats.mapIndexed { i,seat ->
            val score=state.at("scores",i)
            val suffix=when {
                seat.flag("left")->" ×"
                seat.str("missingAt").toLongOrNull()?.let { it>0 }==true->" …"
                else -> if(score.isEmpty())"" else " $score"
            }
            (if(self==i)"★ " else "")+seat.str("name")+suffix
        }.joinToString("  ·  ")
        if(seats.size>5 && playing)details(say("Players & scores","بازیکنان و امتیازها"),scores) else note(scores)
        if(value.flag("canPlay"))button(say("Join","ورود")) { command("join") }
        if(status=="waiting") {
            if(value.str("hostId")==host.me.str("id")) {
                if(value.flag("canStart"))button(say("Start","شروع")) { command("start") }
                button(say("Close lobby","بستن اتاق")) { command("close") }
            }
        } else if(state.str("phase")!="lobby") {
            when(kind) {
                "poker" -> poker(state)
                "words" -> words(state)
                "domino" -> domino(state)
                "telephone","drawing" -> drawing(state,kind=="telephone")
                "four" -> {
                    val winning=state.numbers("winning")
                    val board=state.numbers("board")
                    grid(board.map { when(it) { 0->"●";1->"○";else->"·" } },7,
                        { when(it) { in winning->0xff19714b.toInt();state.number("last")->PRIMARY;else->PANEL } },
                        { game.canAct() && board[it%7]==-1 }) { act("drop","column" to it%7) }
                }
                "ludo" -> ludo(state)
                else -> quick(state,kind)
            }
        }
        tools(kind)
        if(status=="finished")button(say("Play again","بازی دوباره")) { setup(kind) }
        else if(self>=0)button(say("Leave game","ترک بازی")) { host.confirm(say("Leave?","خارج شوید؟")) { command("leave") } }
    }
    private var patternKey=""
    private var patternDraft=""
    private fun quick(s:Obj,kind:String) {
        val token=s.str("token")
        val self=game.number("self")
        val can=game.canAct()
        val answer=s.number("answer")
        val symbols="●◆▲■★✚♥☾"
        val dice=kind=="target-dice"
        val keep=say("Bank","نگه دار")
        val roll=say("Roll","تاس بریز")
        fun entry(x:String):String {
            if(x.isBlank())return "—"
            return when(kind) {
                "rps" -> listOf("✊","✋","✌").getOrNull(x.toIntOrNull()?:-1)?:"—"
                "high-low" -> if(x=="1")"↑" else "↓"
                "target-dice" -> if(x=="0")keep else roll
                "odd-one" -> "#${(x.toIntOrNull()?:-1)+1}"
                else -> x
            }
        }
        fun pick(n:Int) {
            if(!can)return
            if(token.isNotEmpty())act("quick-pick","token" to token,"choice" to n)
            else act("quick-pick","choice" to n)
        }
        if(s.has("round")) {
            note(say("Round","دور")+" ${s.str("round")} / ${s.str("roundCount")}  ·  ✓ "+
                s.array("submitted").count { it.asBoolean }+" / "+game.str("players"))
            if(s.str("ownEntry").isNotEmpty())note(say("Your pick","انتخاب تو")+" · "+entry(s.str("ownEntry")))
        }
        val controls:(Int)->Boolean={ can }
        when(kind) {
            "rps" -> grid(listOf("✊","✋","✌"),3,enabled=controls,hit=::pick)
            "high-low" -> {
                val ranks=listOf("A","2","3","4","5","6","7","8","9","10","J","Q","K")
                lead("♠   "+ranks.getOrNull(s.number("rank")-1)+"     →     "+(ranks.getOrNull(answer-1)?:"?"))
                grid(listOf(say("Lower ↓","پایین‌تر ↓"),say("Higher ↑","بالاتر ↑")),2,enabled=controls,hit=::pick)
            }
            "target-dice" -> {
                lead(diceStart(s))
                note(say("Target 12 · over 12 busts","هدف ۱۲ · بیشتر از ۱۲ می‌بازی"))
                grid(listOf(keep,roll),2,enabled=controls,hit=::pick)
            }
            "odd-one" -> grid(s.numbers("symbols").map { symbols.getOrNull(it?:-1)?.toString()?:"?" },5,
                { if(it==answer)0xff187550.toInt() else PANEL },controls,::pick)
            "memory-match" -> {
                val cards=s.numbers("cards")
                val matched=s.array("matched").map { it.asBoolean }
                val flipped=s.numbers("flipped").filterNotNull()
                note(say("Pairs","جفت‌ها")+" · "+matched.count { it }/2+" / "+cards.size/2)
                if(flipped.size==2)lead(if(flipped.all { matched[it] })say("Match!","جفت شد!") else say("Try again","یک بار دیگر"))
                val faces="●◆▲■★✚♥☾☀☂♣♠"
                grid(cards.mapIndexed { i,c -> if(c==null)"?" else faces[c].toString()+if(matched[i])" ✓" else "" },4,
                    { if(matched[it])0xff16704d.toInt() else if(it in flipped)PRIMARY else PANEL },
                    { can && cards[it]==null },::pick)
            }
            "treasure-grid" -> {
                val tiles=s.numbers("tiles")
                val last=s.number("last")
                note(say("Gems remaining","جواهرهای باقی‌مانده")+" · "+s.str("remaining"))
                grid(tiles.map { when(it) { null->"?";-1->"💎";else->it.toString() } },TREASURE_WIDTH,
                    { i -> when {
                        i==last -> PRIMARY
                        (tiles.getOrNull(last)?:-1)>=0 && nearGemClue(i,last) -> 0xff225371.toInt()
                        tiles[i]!=null -> SURFACE
                        else -> PANEL
                    } },{ can && tiles[it]==null },::pick)
            }
            "number-hunt" -> {
                val last=s.child("last")
                if(last.has("choice"))lead(game.seat(last.number("seat"))+" · "+last.str("choice")+"  "+
                    when(last.str("hint")) { "higher" -> "↑";"lower" -> "↓";else -> "✓" })
                val low=s.number("low",1)
                val high=s.number("high",50)
                note("$low … $high")
                grid((low..high).map { it.toString() },5,enabled=controls) { pick(low+it) }
            }
            "color-sequence" -> {
                val colors=intArrayOf(0xffac3447.toInt(),0xff475cd4.toInt(),0xff248058.toInt(),0xffa57212.toInt())
                val pattern=host.row().apply { layoutDirection=View.LAYOUT_DIRECTION_LTR }
                for((index,number) in s.str("sequence").withIndex()) {
                    val chip=host.text(number.toString(),16,Color.WHITE).apply {
                        background=host.round(colors[number.digitToInt()-1],8)
                        gravity=Gravity.CENTER;textAlignment=View.TEXT_ALIGNMENT_CENTER;setPadding(0,host.dp(8),0,host.dp(8))
                        if(s.str("phase")=="quick-watch") {
                            alpha=.15f;animate().alpha(1f).setStartDelay(index*140L).setDuration(160).start()
                        }
                    }
                    host.add(pattern,chip,true,1)
                }
                host.add(box,pattern)
                if(can) {
                    if(patternKey!=id+token) { patternKey=id+token;patternDraft="" }
                    val length=s.number("length",3)
                    val field=host.text(patternDraft.padEnd(length,'·'),18).apply { textDirection=View.TEXT_DIRECTION_LTR }
                    host.add(box,field)
                    fun update(text:String) { patternDraft=text.take(length);field.text=patternDraft.padEnd(length,'·') }
                    grid(listOf("1","2","3","4"),4,{ colors[it] }) { update(patternDraft+(it+1)) }
                    button(say("Undo","برگشت")) { update(patternDraft.dropLast(1)) }
                    button(say("Submit","ثبت")) {
                        if(patternDraft.length==length)act("quick-pick","token" to token,"text" to patternDraft)
                        else host.notice(say("Complete the pattern","ترتیب را کامل کن"))
                    }
                }
            }
        }
        if(s.has("entries")) {
            lead(say("Round results","نتیجهٔ دور"))
            for((i,seat) in game.rows("seats").withIndex()) {
                if(seat.flag("left"))continue
                val result=buildString {
                    append(game.seat(i)+"  ·  "+entry(s.at("entries",i)))
                    if(dice && s.at("totals",i).isNotBlank()) {
                        if(s.at("rolls",i).isNotBlank())append(" + "+s.at("rolls",i))
                        append(" = "+s.at("totals",i))
                        if((s.at("totals",i).toIntOrNull()?:0)>12)append(" ×")
                    }
                    append("   +"+s.at("gains",i))
                }
                note(result)
            }
        }
    }
    private fun ludo(s:Obj) {
        val legal=if(game.canAct())s.numbers("legal").filterNotNull() else emptyList()
        fun move(piece:Int) { act("token","piece" to piece) }
        box.addView(LudoBoard(host,s,game,legal,::move))
        if(s.str("phase")=="roll" && game.canAct())button(say("🎲 Roll","🎲 تاس")) { act("roll") }
        if(s.number("die")>0)lead("🎲 "+s.str("die"))
        for(piece in legal)button(say("Move token","حرکت مهره")+" "+(piece+1)) { move(piece) }
        for((i,positions) in s.array("tokens").withIndex()) {
            val color=listOf("🔴","🟢","🟡","🔵")[(s.at("offsets",i).toIntOrNull()?:0)/13]
            note(color+" "+game.seat(i)+"   "+positions.asJsonArray.joinToString("  ") {
                when(it.asInt) { -1->"⌂";56->"✓";else->it.asString }
            })
        }
    }
    private fun domino(s:Obj) {
        val counts=s.numbers("counts")
        lead(say("Round","دور")+" "+s.str("round")+"  ·  "+say("Tiles left to draw","ذخیره")+" "+s.str("boneyard"))
        note(counts.indices.joinToString("   ·   ") { game.seat(it)+"  ▥ "+counts[it] })
        note(s.str("roundResult"))
        val chain=s.array("chain").joinToString(" ") { it.asJsonArray.joinToString("|","[","]") }
        if(chain.isNotEmpty())host.add(box,host.text(chain,17).apply { textDirection=View.TEXT_DIRECTION_LTR })
        val pairs=(0..6).flatMap { a -> (a..6).map { b -> "[$a | $b]" } }
        if(s.array("hand").isNotEmpty())note(say("Hand","دست تو")+"  "+s.array("hand").joinToString("   ") { pairs[it.asInt] })
        if(!game.canAct())return
        if(s.str("phase")=="between") { button(say("Next round","دور بعد")) { act("next") };return }
        val legal=s.rows("legal")
        for(move in legal)button(pairs[move.number("tile")]+" "+if(move.str("end")=="left")say("Left","چپ") else say("Right","راست")) {
            act("tile","tile" to move.number("tile"),"end" to move.str("end"))
        }
        if(legal.isEmpty()) {
            if(s.str("mode")=="draw" && s.number("boneyard")>0)button(say("Draw","برداشتن")) { act("draw") }
            else button(say("Pass","رد کردن")) { act("pass") }
        }
    }
    private fun poker(s:Obj) {
        val board=s.numbers("board").filterNotNull()
        val pot=s.potTotal()
        val phase=when(board.size) {
            0 -> say("Pre-flop","پیش از فلاپ")
            3 -> say("Flop","فلاپ")
            4 -> say("Turn","ترن")
            else -> say("River","ریور")
        }
        note(say("Hand","دست")+" #"+s.str("hand")+" · "+phase+"  ·  "+say("Big blind","بیگ بلایند")+" "+s.str("blind"))
        lead(say("Pot","مجموع ژتون‌ها")+" $pot    ·    "+say("Bet","شرط")+" "+s.str("bet"))
        val ranks=if(host.fa)listOf("کارت بالا","یک جفت","دو جفت","سه‌تایی","ردیف","هم‌خال","فول هاوس","چهارتایی","ردیف هم‌خال")
            else listOf("High card","One pair","Two pair","Three of a kind","Straight","Flush","Full house","Four of a kind","Straight flush")
        fun cards(values:List<Int>) {
            val row=host.row().apply { layoutDirection=View.LAYOUT_DIRECTION_LTR }
            for(card in values)host.add(row,host.text(if(card == -2)"·" else pokerCard(card),19,when(card) {
                -2,-1 -> SUB
                in 13..38 -> 0xffc12437.toInt()
                else -> 0xff182336.toInt()
            }).apply {
                setPadding(0,host.dp(11),0,host.dp(11))
                gravity=Gravity.CENTER;textAlignment=View.TEXT_ALIGNMENT_CENTER
                background=host.round(if(card<0)PANEL else Color.WHITE,9)
            },true,2)
            host.add(box,row)
        }
        cards(board+List((5-board.size).coerceAtLeast(0)) { -2 })
        val self=game.number("self")
        val holes=s.array("holes")
        fun player(i:Int) {
            val line=buildString {
                if(i==s.number("dealer"))append("Ⓓ ")
                if(i==self)append("★ ")
                append(game.seat(i))
                append("   ·   "+s.at("stack",i)+" "+say("chips","ژتون")+"  ·  "+say("Bet","شرط")+" "+s.at("street",i))
                if(s.at("folded",i)=="true")append("  "+say("Folded","کنار کشید"))
                if(s.at("departed",i)=="true")append("  ×")
            }
            val hand=holes.getOrNull(i)?.takeIf { it.isJsonArray }?.asJsonArray?.map { if(it.isJsonNull)-1 else it.asInt }.orEmpty()
            val rank=ranks.getOrNull(s.at("handRanks",i).toIntOrNull()?:-1).orEmpty()
            if(i==self && hand.isNotEmpty()) {
                lead(line)
                cards(hand)
                note(rank)
            } else note(line+"\n"+hand.joinToString("  ") { pokerCard(it) }+"   "+rank)
        }
        if(self>=0)player(self)
        val controls=s.child("controls")
        if(game.canAct() && controls.has("call")) {
            if(controls.flag("canCheck"))button(say("Check","چک")) { act("check") }
            else button(say("Call","برابر کردن")+"  "+controls.str("call")) { act("call") }
            button(say("Fold","کنار کشیدن")) { act("fold") }
            val range=s.raiseRange()
            if(!range.isEmpty()) {
                val base=s.number("bet")
                val total=pot+controls.number("call")
                val raise=say("Raise to","افزایش تا")
                button("$raise  ${range.first} – ${range.last}") {
                    val options=listOf(say("Minimum","کمترین") to range.first,
                        say("Half pot","نصف پات") to base+total/2, say("Pot","پات") to base+total,
                        say("All in","تمام ژتون‌ها") to range.last)
                    val choices=mutableListOf<Pair<String,()->Unit>>()
                    for((label,amount) in options)if(amount in range)choices+="$label  ·  $amount" to { act("raise","to" to amount) }
                    choices+=say("Custom amount","مبلغ دلخواه") to {
                        host.prompt(raise,range.first.toString()) { answer->
                            val n=answer.toIntOrNull()
                            if(n!=null && n in range)act("raise","to" to n) else host.notice("${range.first} – ${range.last}")
                        }
                    }
                    host.choices(raise,choices)
                }
            }
        }
        if(s.str("handResult").isNotEmpty())lead(s.str("handResult"),MINT)
        for((i,amount) in s.numbers("payouts").withIndex())if(amount!=null && amount>0)
            lead("🏆  "+game.seat(i)+"   +$amount",MINT)
        if(s.str("phase")=="between" && game.canAct())button(say("Next hand","دست بعدی")) { act("next") }
        for(i in game.rows("seats").indices)if(i!=self)player(i)
        val log=s.array("log").map { it.asString }
        note(log.lastOrNull().orEmpty())
        details(say("Hand history","تاریخچهٔ دست"),log.joinToString("\n"))
    }
    private fun words(s:Obj) {
        val captains=s.numbers("captains")
        val team=s.number("team")
        val self=game.number("self")
        val captain=say("Captain","کاپیتان")
        val guesser=say("Guesser","حدس‌زن")
        fun teamLabel(i:Int)=say("Team","تیم")+" "+(i+1)
        for(i in 0..1) {
            val cap=captains.getOrNull(i)?:continue
            val members=game.rows("seats").indices.filter { it%2==i && it!=cap }.joinToString("، ") { game.seat(it) }
            lead((if(team==i)"▶ " else "")+teamLabel(i)+" · "+s.at("remaining",i)+" "+say("left","باقی‌مانده")+
                "\n"+captain+" · "+game.seat(cap)+"\n"+members,if(team==i)MINT else SUB)
        }
        if(self>=0)note(say("Your role","نقش تو")+" · "+teamLabel(self%2)+" · "+if(self in captains)captain else guesser)
        val clue=s.child("clue")
        if(clue.has("text"))lead(clue.str("text")+" × "+clue.str("count")+" · "+say("Guesses left","حدس باقی‌مانده")+" "+s.str("guesses"))
        val active=game.canAct()
        val guessing=active && s.str("phase")=="guess"
        if(active && s.str("phase")=="clue")button(say("Give a clue","سرنخ بده")) {
            host.prompt(say("A single word","یک واژه")) { word->
                if(word.trim().length !in 1..40 || word.trim().any { it.isWhitespace() })host.notice(say("Enter one word","فقط یک واژه وارد کن"))
                else host.choices(say("Count","تعداد"),(1..9).map { count -> count.toString() to {
                    act("clue","text" to word.trim(),"count" to count)
                } })
            }
        }
        val roles=s.numbers("roles")
        val names=listOf(teamLabel(0),teamLabel(1),say("Neutral","خنثی"),say("Danger","خطر"))
        val colors=intArrayOf(0xff9f3849.toInt(),0xff325fac.toInt(),0xff675e48.toInt(),0xff241e34.toInt())
        val revealed=s.array("revealed").map { it.asBoolean }
        grid(s.array("board").mapIndexed { i,w ->
            (if(revealed[i])"✓ " else "")+w.asString+(roles[i]?.let { "\n"+names[it] }?:"")
        },3,{ i->roles[i]?.let { colors[it] }?:PANEL },{ guessing && !revealed[it] }) { act("word","index" to it) }
        if(guessing)button(say("End guesses","پایان حدس‌ها")) { act("pass") }
        details(say("Clue history","تاریخچهٔ سرنخ‌ها"),s.rows("history").joinToString("\n") {
            teamLabel(it.number("team"))+"  ·  "+it.str("text")+" × "+it.str("count")
        })
    }
    private fun drawing(s:Obj,phone:Boolean) {
        val token=s.str("token")
        val self=game.number("self")
        val phase=s.str("phase")
        val can=game.canAct()
        val drawer=if(phone)phase=="draw" else s.number("drawer")==self
        if(phone) {
            if(phase=="reveal") {
                for((i,album) in s.array("albums").withIndex())if(album.isJsonArray) {
                    lead(say("Album","آلبوم")+" · "+game.seat(i))
                    for(entry in album.asJsonArray)if(entry.isJsonObject) {
                        val item=entry.asJsonObject
                        note(game.seat(item.number("author"))+"   "+item.str("text"))
                        if(item.has("picture"))canvas(item.child("picture"),null)
                    }
                }
                return
            }
            val done=s.numbers("done")
            val title=when(phase) {
                "draw" -> say("Draw the sentence","جمله را بکش")
                "describe" -> say("Describe the drawing","نقاشی را توصیف کن")
                else -> say("Write a sentence","جمله بنویس")
            }
            lead(title+"  ·  "+(s.number("step")+1)+" / "+s.str("total"))
            note(game.rows("seats").mapIndexed { i,p -> (if(p.flag("left"))"× " else if(i in done)"✓ " else "… ")+p.str("name") }.joinToString("  ·  "))
            if(s.flag("submitted"))note(say("Submitted","ثبت شد"))
            val previous=s.child("previous")
            note(previous.str("text"))
            if(previous.has("picture"))canvas(previous.child("picture"),null)
        } else {
            note(say("Round","دور")+" "+s.str("round")+" / "+s.str("total")+" · "+say("Drawing","نقاش")+" · "+game.seat(s.number("drawer")))
            lead(s.str("word").ifEmpty { s.str("wordLength")+" "+say("letters","حرف") })
        }
        if(!phone || drawer)canvas(s.child("picture"),if(drawer && can)token else null)
        if(can && drawer) {
            note(s.child("picture").str("points")+" / 1000")
            button(say("Undo","برگشت")) { act("undo","token" to token) }
            button(say("Eraser","پاک‌کن")) { penColor="#ffffff";penWidth=14;host.notice(say("Eraser selected","پاک‌کن انتخاب شد")) }
            button(say("Clear","پاک کردن")) { host.confirm(say("Clear drawing?","نقاشی پاک شود؟")) { act("clear","token" to token) } }
            if(phone)button(say("Submit","ثبت")) { act("submit","token" to token) }
        } else if(can) {
            val label=if(phone)say("Submit text","ثبت متن") else say("Guess","حدس بزن")
            button(label) { host.prompt(label) { answer ->
                if(answer.length>(if(phone)180 else 80))host.notice(say("Text too long","متن طولانی است"))
                else act(if(phone)"submit" else "guess","token" to token,"text" to answer)
            } }
        }
        if(!phone) {
            val guesses=s.rows("guesses")
            note(say("Guesses","حدس‌ها")+" · "+guesses.size)
            for(guess in guesses.asReversed())note(game.seat(guess.number("seat"))+"   "+if(guess.flag("correct"))"✓" else guess.str("text"))
        }
    }
    private var drawingTouch=false
    private fun canvas(picture:Obj,token:String?) {
        if(token!=null) {
            val colors=host.row()
            for(ink in listOf("#20232b","#ffffff","#e45b63","#4a86e8","#43a477","#ecc64c","#9a69d5","#e78e48"))
                host.add(colors,host.button(if(ink==penColor)"●" else "",Color.parseColor(ink)) {
                    penColor=ink
                    for(i in 0 until colors.childCount)(colors.getChildAt(i) as Button).apply { text=if(contentDescription==ink)"●" else "" }
                }.apply { contentDescription=ink;setPadding(0,0,0,0);minWidth=0;minimumWidth=0;setTextColor(if(ink=="#ffffff")Color.BLACK else Color.WHITE) },true)
            host.add(box,colors)
            button(host.t("Brush size","اندازه قلم")) {
                host.choices(host.t("Brush size","اندازه قلم"),listOf(3,7,14).map { w-> "$w" to { penWidth=w } })
            }
        }
        val strokes=picture.rows("strokes")
        val view=object:View(host) {
            val pen=Paint(Paint.ANTI_ALIAS_FLAG).apply { strokeCap=Paint.Cap.ROUND }
            val points=mutableListOf<List<Int>>()
            override fun onDraw(canvas:Canvas) {
                canvas.drawColor(Color.WHITE)
                canvas.scale(width/1000f,height/1000f)
                fun path(values:List<List<Int>>) {
                    for(i in values.indices) {
                        val a=values[maxOf(i-1,0)];val b=values[i]
                        canvas.drawLine(a[0].toFloat(),a[1].toFloat(),b[0].toFloat(),b[1].toFloat(),pen)
                    }
                }
                for(s in strokes) {
                    pen.color=runCatching { Color.parseColor(s.str("color")) }.getOrDefault(Color.BLACK)
                    pen.strokeWidth=s.str("width").toFloatOrNull()?:7f
                    path(s.array("points").map { listOf(it.asJsonArray[0].asInt,it.asJsonArray[1].asInt) })
                }
                pen.color=Color.parseColor(penColor);pen.strokeWidth=penWidth.toFloat()
                path(points)
            }
            override fun onTouchEvent(event:MotionEvent):Boolean {
                if(token==null)return false
                if(event.action==MotionEvent.ACTION_DOWN) {
                    if(host.busy)return false
                    drawingTouch=true
                    points.clear()
                    parent.requestDisallowInterceptTouchEvent(true)
                }
                if(event.action==MotionEvent.ACTION_CANCEL) { drawingTouch=false;points.clear();invalidate();return true }
                if(event.action==MotionEvent.ACTION_UP)drawingTouch=false
                if(points.size==100)points.removeAt(99)
                points.add(listOf((1000*event.x/width).toInt().coerceIn(0,1000),(1000*event.y/height).toInt().coerceIn(0,1000)))
                if(event.action==MotionEvent.ACTION_UP)act("stroke","token" to token,"stroke" to obj("width" to penWidth,"color" to penColor,"points" to points))
                invalidate()
                return true
            }
        }
        box.addView(view,LinearLayout.LayoutParams(-1,host.dp(220)))
    }
    private fun drawChess() {
        val pos=game.child("position")
        val board=pos.array("board")
        val actions=game.rows("actions")
        val turn=pos.number("turn",0)
        val black=game.str("blackName").ifBlank { game.str("difficulty").ifBlank { say("Open seat","جای خالی") } }
        val participants=listOf(game.str("whiteName"),black)
        val elixer=pos.str("mode")=="elixer"
        val self=host.me.str("id")
        val color=listOf(game.str("whiteId"),game.str("blackId")).indexOf(self)
        val playing=game.str("status")=="playing"
        val paused=game.reconnecting()
        val pieces="KQRBNPkqrbnp"
        val symbols="♔♕♖♗♘♙♚♛♜♝♞♟"
        fun symbol(piece:String)=if(piece.isBlank())" " else symbols.getOrNull(pieces.indexOf(piece))?.toString()?:"?"
        fun pieceName(piece:String)=when(piece) {
            "p"->say("Pawn","سرباز")
            "b"->say("Bishop","فیل")
            "r"->say("Rook","رخ")
            "q"->say("Queen","وزیر")
            "n"->say("Knight","اسب")
            else->piece
        }
        note(participants.mapIndexed { i,name ->
            (if(i==0)"♔ " else "♚ ")+name+if(elixer)"  ✦ "+pos.at("coins",i) else ""
        }.joinToString("     ·     "))
        if(playing || paused)lead(when {
            paused -> say("Waiting to reconnect","در انتظار اتصال دوباره")
            color==turn -> say("Your turn","نوبت توست")
            else -> say("Turn","نوبت")+" · "+participants[turn]
        }+if(game.flag("check"))"  ·  "+say("Check","کیش") else "")
        if(color<0 && !game.flag("canPlay"))note(say("Spectating","تماشاگر"))
        val time=host.text("",18,LILAC)
        host.add(box,time)
        val token=rendering
        clock?.cancel()
        clock=host.scope.launch {
            val start=android.os.SystemClock.elapsedRealtime()
            while(token==host.generation) {
                val elapsed=android.os.SystemClock.elapsedRealtime()-start
                val running=playing && !paused
                time.text=game.array("remaining").mapIndexed { i,value ->
                    val ms=value.asLong-if(running && i==turn)elapsed else 0L
                    val sec=(ms.coerceAtLeast(0)+999)/1000
                    if(running && turn==i && color==i && sec in 1L..10L && warned!=pos.str("ply")) {
                        warned=pos.str("ply")
                        sound("clock")
                    }
                    (if(i==0)"♔ " else "♚ ")+"%02d:%02d".format(sec/60,sec%60)
                }.joinToString("     ·     ")+if(paused)"  ⏳ "+game.gameSeconds(elapsed) else ""
                if(!running && !paused)break
                delay(250)
            }
        }
        val cells=columnForChess()
        val selection=host.text("",14,MINT)
        host.add(box,selection,false,0)
        fun render() {
            cells.removeAllViews()
            val container=box
            box=cells
            val moves=chessMoves(actions,selected,buy)
            val targets=moves.map { it.number("to") }.toSet()
            val labels=board.mapIndexed { i,piece -> if(piece.asString.isBlank() && i in targets)"●" else symbol(piece.asString) }
            val source=if(buy.isNotEmpty())pieceName(buy) else selected?.let { chessSquare(it) }.orEmpty()
            selection.text=if(source.isEmpty())"" else source+"  →  "+targets.joinToString(" ") { chessSquare(it) }.ifBlank { say("No moves","حرکتی ندارد") }
            selection.visibility=if(source.isEmpty())View.GONE else View.VISIBLE
            grid(if(flipped)labels.reversed() else labels,8,{ i ->
                val square=if(flipped)63-i else i
                when {
                    square==selected -> PRIMARY
                    square in targets -> 0xff177453.toInt()
                    (i/8+i%8)%2==0 -> 0xff657494.toInt()
                    else -> 0xff2e3648.toInt()
                }
            },{ actions.isNotEmpty() }) { position ->
                val i=if(flipped)63-position else position
                val legal=moves.filter { it.number("to")==i }
                when {
                    legal.isEmpty() -> {
                        selected=if(selected==i || board[i].asString.isBlank())null else i
                        buy=""
                        render()
                    }
                    legal.size==1 -> command("action",legal.first())
                    else -> host.choices(say("Promotion","ارتقا"),legal.map { move ->
                        pieceName(move.str("promotion")) to { command("action",move) }
                    })
                }
            }
            box=container
        }
        render()
        val log=game.array("log").map { it.asString }
        log.lastOrNull()?.let { note(say("Last move","آخرین حرکت")+" · "+it) }
        if(elixer) {
            val coins=pos.at("coins",if(color<0)turn else color).toIntOrNull()?:0
            lead(say("Piece shop","فروشگاه مهره")+"   ✦ $coins")
            for((piece,cost) in chessPrices) {
                val allowed=actions.any { it.str("buy")==piece }
                val reason=when {
                    coins<cost -> "   ·   "+say("Need","نیاز به")+" +"+(cost-coins)
                    !allowed && actions.isNotEmpty() -> "   ·   "+say("No legal square","بدون خانهٔ مجاز")
                    else -> ""
                }
                host.add(box,host.button(symbol(piece)+" "+pieceName(piece)+"  ·  ✦ $cost"+reason,if(allowed)PRIMARY else PANEL) {
                    buy=if(buy==piece)"" else piece
                    selected=null
                    render()
                    cells.post { (box.parent as? ScrollView)?.smoothScrollTo(0,cells.top) }
                }.apply { isEnabled=allowed;tag=null })
            }
        }
        button(say("Flip board","چرخاندن صفحه")) { flipped=!flipped;render() }
        details(say("Move history","تاریخچهٔ حرکت‌ها")+"  ·  "+log.size,log.chunked(2).mapIndexed { i,pair ->
            "${i+1}.   "+pair.joinToString("      ")
        }.joinToString("\n").ifBlank { say("No moves yet","هنوز حرکتی ثبت نشده") })
        if(game.str("status")=="pending")when(self) {
            game.str("whiteId")->button(say("Cancel challenge","لغو دعوت")) { command("cancel") }
            game.str("blackId")->{
                button(say("Accept","پذیرش")) { command("accept") }
                button(say("Decline","رد کردن")) { command("decline") }
            }
            else->if(game.flag("canPlay"))button(say("Join","ورود")) { command("join") }
        }
        if(game.str("status")=="finished")button(say("Play again","بازی دوباره")) {
            setup("chess",pos.str("mode").ifBlank { "standard" },game.str("difficulty").ifBlank { "Open seat" })
        }
        if(playing && color>=0) {
            if(game.flag("canClaimDraw"))button(say("Claim draw","درخواست تساوی")) { command("claimDraw") }
            val draw=game.str("drawBy")
            when {
                draw.isBlank()->button(say("Offer draw","پیشنهاد تساوی")) { command("offerDraw") }
                draw!=self->{
                    button(say("Accept draw","پذیرش تساوی")) { command("acceptDraw") }
                    button(say("Decline draw","رد تساوی")) { command("declineDraw") }
                }
                else->note(say("Waiting for draw response","منتظر پاسخ به تساوی"))
            }
            button(say("Resign","تسلیم")) { host.confirm(say("Resign?","تسلیم می‌شوی؟")) { command("resign") } }
        }
    }
    private fun columnForChess()=host.column().also { host.add(box,it) }
}
