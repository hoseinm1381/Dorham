package com.dorham.chat

import android.Manifest
import android.os.Build
import android.widget.*
import com.google.gson.JsonParser
import kotlinx.coroutines.*

internal class Calls(private val host: MainActivity) {
    private var name=""
    private var channel=""
    @Volatile private var inCall=false
    @Volatile private var pressure=false
    @Volatile private var fetchingSpeech=false
    fun pauseFiles()=pauseForVoice(inCall,pressure,host.prefs.getBoolean("dataSaver",false),fetchingSpeech)
    private var latencies=emptyMap<String,Int>()
    private val pingViews=java.util.WeakHashMap<android.widget.TextView,String>()
    fun ping(uid:String)=latencies[uid]?.let { " · $it ms" }.orEmpty()
    fun bindPing(view:android.widget.TextView,uid:String) {
        pingViews[view]=uid
        view.text=ping(uid).removePrefix(" · ")
    }
    private fun updateLatencies(values:Map<String,Int>) {
        latencies=values
        pingViews.forEach { (view,id)->view.text=ping(id).removePrefix(" · ") }
    }
    private val speakerCards=mutableMapOf<String,LinearLayout>()
    private var speakingLabel:android.widget.TextView?=null
    private fun updateSpeakers() {
        speakerCards.forEach { (uid,card)->
            card.background=host.round(if(uid in speakers)0xff116b51.toInt() else PANEL,14)
            card.isActivated=uid in speakers
        }
        val names=room.rows("members").map { it.child("user") }.filter { it.str("id") in speakers }
            .map { it.str("displayName") }.filter { it.isNotBlank() }
        speakingLabel?.text=when {
            lost->host.t("Reconnecting voice…","اتصال دوباره به تماس…")
            speechProgress.isNotEmpty()->"TTS · $speechProgress"
            names.isNotEmpty()->names.joinToString("، ")
            else->host.t("Voice connected","اتصال صوتی")
        }
    }
    private fun voiceLevel(uid:String)=host.prefs.getInt(voiceVolumeKey(host.me.str("id"),uid),100).coerceIn(0,200)
    private fun applyLevels(members:List<Obj>) {
        for(member in members) {
            val uid=member.child("user").str("id")
            if(uid.isEmpty() || uid=="dorham-music" || uid==host.me.str("id"))continue
            media.setVolume(MediaCommand(obj("userId" to uid,"volume" to voiceLevel(uid)/100.0)))
        }
    }
    val panels=MediaPanels(host)
    private var sharePolicy=Obj()
    private var previewJob:Job?=null
    private var previewDialog:android.app.Dialog?=null
    private var previewLease=""
    private var previewRequest=0
    private var lastSpeech=""
    private val speakers=mutableSetOf<String>()
    private var musicLevel=30
    private var timer:Job?=null
    private fun applyMusic() {
        val reduction=if(speakers.isEmpty())1.0 else when(host.prefs.getInt("duck",0)) { 1->0.55;2->0.2;else->1.0 }
        val params=obj("userId" to "dorham-music","volume" to musicLevel*reduction/100.0)
        if(channel.isNotEmpty())media.setVolume(MediaCommand(params))
    }
    fun listening()=with(host) {
        val muted=prefs.getBoolean("startMusicMuted",false)
        choices(t("Your music","موسیقی شما"),listOf(
            t("Personal volume","صدای موسیقی برای شما") to {
                slider(t("Music","موسیقی"),musicLevel,100) { v->
                    musicLevel=v;prefs.edit().putInt("musicLevel",v).apply();applyMusic()
                }
            },
            (if(muted)"✓ " else "")+t("Start muted","ورود با موسیقی بی‌صدا") to { prefs.edit().putBoolean("startMusicMuted",!muted).apply() },
            t("Lower music during speech","کاهش موسیقی هنگام صحبت") to {
                choices(t("Level","شدت"),listOf(t("Off","خاموش"),t("Light","کم"),t("Strong","زیاد")).mapIndexed { i,label ->
                    label to { prefs.edit().putInt("duck",i).apply();applyMusic() }
                })
            },
            t("Sleep timer","تایمر خواب") to {
                choices(t("Minutes","دقیقه"),listOf(0,15,30,45,60,90).map { min ->
                    (if(min==0)t("Off","خاموش") else "$min") to {
                        timer?.cancel()
                        if(min>0)timer=scope.launch { delay(min*60000L);musicLevel=0;applyMusic() }
                    }
                })
            }
        ))
    }
    private var speechProgress=""
    private var muted=true
    private var deaf=false
    internal val gameAudioSilenced:Boolean get()=deaf || room.rows("members").any {
        it.child("user").str("id")==host.me.str("id") && it.flag("serverDeafened")
    }
    private var listenOnly=false
    private var joined=Obj()
    private var room=Obj()
    private var lease=""
    private var direct=""
    private var ringing:android.app.AlertDialog?=null
    private val playback=kotlinx.coroutines.sync.Mutex()
    private var panel:LinearLayout?=null
    private var lost=false
    private var recovering:Job?=null
    private var reporting:Job?=null
    private var restartMedia=false
    private var joining=false
    private var attempt=0
    private var audienceJob:Job?=null
    private var leaseRevision=0
    private var soundShared=false
    private fun watchedIds()=room.rows("shares").filter { it.str("userId") in watching }.map { it.str("id") }.take(3)
    private fun announceWatch() {
        audienceJob?.cancel()
        audienceJob=host.scope.launch {
            do {
                if(host.connected)runCatching { ack("share:audience",obj("watching" to watchedIds())) }
                if(watching.isEmpty())break
                delay(4500)
            } while(isActive && channel.isNotEmpty())
        }
    }
    private val watching=mutableSetOf<String>()
    fun speechTarget():Obj? {
        val epoch=joined.str("epoch")
        if(direct.isNotEmpty() || channel.isBlank() || epoch.isBlank())return null
        return obj("channelId" to channel,"epoch" to epoch)
    }
    val media by lazy { DorhamMediaPlugin(host) { type,value ->
        val payload=JsonParser.parseString(value.toString()).asJsonObject
        host.scope.launch { onMedia(type,payload) }
    } }
    private suspend fun run(body:Obj=Obj(),action:(MediaCommand)->Unit):Obj {
        val cmd=MediaCommand(body)
        action(cmd)
        return cmd.result.await()
    }
    private suspend fun ack(key:String,body:Obj=Obj())=requireNotNull(host.live).ack(key,body)
    private suspend fun onMedia(type:String,payload:Obj) {
        if(channel.isEmpty())return
        try {
            when(type) {
                "networkPressure" -> pressure=payload.flag("poor")
                "speaking" -> if(payload.str("userId")!="dorham-music") {
                    val id=payload.str("userId")
                    if(payload.flag("speaking"))speakers.add(id) else speakers.remove(id)
                    updateSpeakers()
                    if(host.prefs.getInt("duck",0)>0)applyMusic()
                }
                "signal" -> {
                    payload.addProperty("channelId",channel)
                    payload.addProperty("epoch",joined.str("epoch"))
                    ack("voice:signal",payload)
                }
                "pulse" -> if(direct.isEmpty() && host.connected)ack("voice:heartbeat",obj("eligible" to true))
                "listenOnly" -> { listenOnly=true;muted=true;state() }
                "nativeMuted" -> { muted=payload.flag("muted");state() }
                "voiceStopped" -> close()
                "voiceMediaDisconnected" -> if(!joining) {
                    if(payload.flag("terminal") || direct.isNotEmpty())close()
                    else recover(true)
                }
                "captureStopped" -> if(lease.isNotBlank())stopShare()
                "error" -> host.notice(payload.str("message"))
                "stoppedViewing" -> { watching.remove(payload.str("userId"));announceWatch() }
                "pointer" -> media.pointer(ack("share:pointer",payload))
                "video" -> if(payload.str("userId") in watching)
                    run(obj("userId" to payload.str("userId")),media::showVideo)
            }
        } catch(e:Exception) { if(type!="pulse" && type!="signal")host.problem(e) }
    }
    fun receive(type:String,payload:Obj) {
        when(type) {
            "connection:latencies" -> updateLatencies(latencySamples(payload.rows("items")))
            "disconnected" -> updateLatencies(emptyMap())
            "music:changed","soundboard:changed","features:changed","connected" -> panels.receive(type,payload)
        }
        if(type=="dm:call-state") { directState(payload);return }
        if(direct.isNotEmpty()) {
            if(type=="disconnected") close(false)
            return
        }
        if(channel.isEmpty())return
        host.scope.launch {
            try {
                when(type) {
                    "share:pointer" -> media.pointer(payload)
                    "share:preview:changed" -> if(previewLease.isNotBlank() && payload.str("leaseId")==previewLease) {
                        previewDialog?.dismiss()
                        host.notice(host.t("Preview updated. Open it again.","پیش‌نمایش تغییر کرد. دوباره بازش کنید."))
                    }
                    "voice:tts-progress" -> if(payload.str("channelId")==channel) {
                        speechProgress=payload.str("percent")+"%";render()
                    }
                    "voice:tts","voice:tts-loading","soundboard:play" -> {
                        if(type=="voice:tts") {
                            lastSpeech=payload.str("messageId").ifEmpty { payload.str("id") }
                            speechProgress="";updateSpeakers()
                        }
                        play(type,payload)
                    }
                    "voice:tts-notice" -> { speechProgress="";updateSpeakers();host.notice(payload.str("text")) }
                    "voice:room" -> if(payload.str("channelId")==channel) {
                        val before=memberIds(room)
                        val after=memberIds(payload)
                        if(!lost && before.isNotEmpty()) {
                            if((after-before).isNotEmpty())host.cue("voice",android.media.ToneGenerator.TONE_PROP_ACK)
                            if((before-after).isNotEmpty())host.cue("voice",android.media.ToneGenerator.TONE_PROP_NACK)
                        }
                        room=payload
                        speakers.retainAll(after)
                        if(previewLease.isNotEmpty() && room.rows("shares").none { it.str("id")==previewLease })previewDialog?.dismiss()
                        watching.retainAll(room.rows("shares").map { it.str("userId") }.toSet())
                        run(obj("room" to room),media::updateRoom)
                        applyLevels(room.rows("members").filter { it.child("user").str("id") !in before })
                        participantRefresh?.invoke()
                        applyMusic()
                        render()
                    }
                    "voice:signal" -> if(payload.str("channelId")==channel) run(obj("signal" to payload),media::signal)
                    "voice:removed" -> if(payload.str("epoch").let { it.isEmpty() || it==joined.str("epoch") }) close(false)
                    "voice:move" -> {
                        val next=host.data.rows("channels").firstOrNull { it.str("id")==payload.str("channelId") }
                        close(false)
                        if(next!=null)join(next)
                    }
                    "disconnected" -> recover(false)
                    "connected" -> if(lost)recover(false)
                }
            } catch(e:Exception) { if(type=="connected")close();host.problem(e) }
        }
    }
    /** Rebind the existing epoch. Never rejoin a removed member or restart screen capture silently. */
    private fun recover(restart:Boolean) {
        if(channel.isEmpty() || direct.isNotEmpty() || joining)return
        if(joined.str("resumeToken").isEmpty()) { close();return }
        if(restart)restartMedia=true
        lost=true
        updateSpeakers()
        if(recovering?.isActive==true)return
        val serial=attempt
        val id=channel
        val epoch=joined.str("epoch")
        recovering=host.scope.launch {
            var deadline=android.os.SystemClock.elapsedRealtime()+30000
            var backoff=500L
            while(isActive && serial==attempt && lost) {
                if(android.os.SystemClock.elapsedRealtime()>=deadline) {
                    val alive=runCatching { run(action=media::voiceKeepaliveStatus).flag("alive") }.getOrDefault(false)
                    if(!alive || host.connected)break
                    deadline=android.os.SystemClock.elapsedRealtime()+30000
                }
                if(!host.connected) { delay(500);continue }
                try {
                    val result=ack("voice:resume",obj("channelId" to id,"epoch" to epoch,
                        "resumeToken" to joined.str("resumeToken"),"nativeKeepalive" to true))
                    if(result.str("epoch")!=epoch || serial!=attempt)break
                    room=result.child("room")
                    if(restartMedia) {
                        if(lease.isNotEmpty())runCatching { stopShare() }
                        val args=mediaJoinArgs(id,true)
                        if(serial!=attempt || !isActive)break
                        watching.clear()
                        speakers.clear()
                        val connected=run(args,media::join)
                        if(serial!=attempt || !isActive)break
                        listenOnly=listenOnly || connected.flag("listenOnly")
                        restartMedia=false
                    }
                    run(obj("room" to room),media::updateRoom)
                    applyLevels(room.rows("members"))
                    if(lease.isNotEmpty())publishStill()
                    state()
                    if(host.connected && !restartMedia) {
                        lost=false
                        updateSpeakers()
                        participantRefresh?.invoke()
                        return@launch
                    }
                } catch(_:Exception) {
                    if(!isActive)break
                }
                delay(backoff)
                backoff=minOf(4000L,backoff*2)
            }
            if(isActive && attempt==serial) {
                close(false)
                host.notice(host.t("Voice disconnected. Rejoin to reconnect.","تماس قطع شد. دوباره وارد اتاق شوید."))
            }
        }
    }

    private suspend fun mediaJoinArgs(id:String,recovering:Boolean):Obj {
        val args=obj("selfId" to host.me.str("id"),"epoch" to joined.str("epoch"),"room" to room,
            "initialMusicVolume" to musicLevel/100.0,"recovering" to recovering,
            "dataSaver" to host.prefs.getBoolean("dataSaver",false),
            "iceServers" to joined.get("iceServers"),"channelName" to name,"muted" to (muted || listenOnly || deaf),
            "deafened" to deaf,"language" to host.me.str("language"))
        if(room.str("transport")=="livekit")args.add("credentials",ack("voice:sfu",obj("channelId" to id)))
        if(joined.str("nativeVoiceToken").isNotBlank())args.add("backgroundVoice",obj("origin" to BASE,"token" to joined.str("nativeVoiceToken")))
        return args
    }

    private fun reportQuality(serial:Int) {
        reporting?.cancel()
        reporting=host.scope.launch {
            var previous=0
            while(isActive && serial==attempt) {
                delay(30000)
                if(!host.connected || lost || memberIds(room).size<2)continue
                try {
                    val info=withTimeoutOrNull(4500) { run(action=media::getStats) }?.child("connectionQuality") ?: continue
                    val loss=info.str("speechLoss").toDoubleOrNull()?.takeIf { it.isFinite() } ?: continue
                    val freezes=info.str("streamFreezes").toIntOrNull() ?: continue
                    if(serial!=attempt || !isActive)break
                    host.request("/connection/quality",obj("concealmentBasisPoints" to (loss.coerceIn(0.0,1.0)*10000).toInt(),
                        "streamFreezes" to (freezes-previous).coerceIn(0,1000)))
                    previous=freezes
                } catch(_:Exception) { if(!isActive)break }
            }
        }
    }
    private fun memberIds(state:Obj)=state.rows("members").map { it.child("user").str("id") }
        .filter { it.isNotEmpty() && it!="dorham-music" }.toSet()
    fun dial(conversation:String) {
        if(channel.isNotEmpty() || direct.isNotEmpty())return
        host.permission(Manifest.permission.RECORD_AUDIO) {
            host.task { ack("dm:call",obj("action" to "start","conversationId" to conversation)) }
        }
    }
    private fun directState(call:Obj) = with(host) {
        val id=call.str("id")
        if(id.isEmpty())return@with
        when(call.str("phase")) {
            "incoming","outgoing" -> {
                if(channel.isNotEmpty() || direct.isNotEmpty())return@with
                direct=id
                val dialog=android.app.AlertDialog.Builder(host).setTitle(call.str("peerName"))
                    .setMessage(t("Voice call","تماس صوتی")).setCancelable(false)
                    .setNegativeButton(t("End","پایان")) { _,_->close() }
                if(call.str("phase")=="incoming")dialog.setPositiveButton(t("Answer","پاسخ"),null)
                ringing=dialog.show()
                ringing?.getButton(android.app.AlertDialog.BUTTON_POSITIVE)?.setOnClickListener {
                    permission(Manifest.permission.RECORD_AUDIO) {
                        if(direct==id)task { ack("dm:call",obj("action" to "accept","id" to id)) }
                    }
                }
            }
            "active" -> if(direct==id && channel.isEmpty()) {
                ringing?.dismiss()
                channel=call.str("conversationId")
                inCall=true
                name=call.str("peerName")
                room=obj("channelId" to channel,"transport" to "livekit")
                muted=false
                deaf=false
                scope.launch {
                    try {
                        val credentials=ack("dm:call",obj("action" to "credentials","id" to id))
                        if(direct!=id)return@launch
                        val result=run(obj("credentials" to credentials,"room" to room,"selfId" to me.str("id"),
                            "language" to me.str("language"),"channelName" to name,"muted" to false),media::join)
                        if(direct!=id)return@launch
                        listenOnly=result.flag("listenOnly")
                        home()
                    } catch(e:Exception) { close();problem(e) }
                }
            }
            "ended" -> if(direct==id)close(false)
            else -> Unit
        }
    }
    private val seenSpeech=linkedSetOf<String>()
    private suspend fun play(kind:String,value:Obj) {
        val sound=kind=="soundboard:play"
        val loading=kind=="voice:tts-loading"
        val expires=value.str("expiresAt").toLongOrNull() ?: return
        val epoch=joined.str("epoch")
        val item=value.str("id")
        val sender=value.str(if(sound)"senderId" else "userId")
        fun allowed()=!deaf && value.str("channelId")==channel && epoch==joined.str("epoch") &&
            expires>System.currentTimeMillis() && host.prefs.getBoolean(if(sound)"sounds" else "speech",true) &&
            (!sound || value.str("epoch")==epoch && !host.prefs.getBoolean("muteSound."+host.me.str("id")+"."+sender,host.prefs.getBoolean("muteSound.$sender",false))) &&
            !host.data.rows("blockedUsers").any { it.str("id")==sender }
        if(!allowed())return
        if(loading) {
            host.notice(host.t("TTS is loading…","در حال آماده‌سازی صدا…"))
            if(pauseFiles())return
        }
        val path=if(sound)value.str("url") else speechPath(item) ?: return
        if(sound && !Regex("/catalog/[a-f0-9-]{36}/[a-f0-9]{64}").matches(path))return
        if(!sound) {
            if(!seenSpeech.add("$kind:$item"))return
            if(seenSpeech.size>128)seenSpeech.remove(seenSpeech.first())
            playback.lock()
        }
        try {
            if(!allowed() || loading && (lastSpeech==item || pauseFiles()))return
            if(!sound && !loading)fetchingSpeech=true
            val raw=try {
                withContext(Dispatchers.IO) {
                    val bytes=if(loading) {
                        val asset=if(host.fa)"tts-loading-fa.wav" else "tts-loading-en.wav"
                        host.assets.open(asset).use { it.readBytes() }
                    } else {
                        val request=if(sound)okhttp3.Request.Builder().url(BASE+path) else host.api.mediaRequest(path)
                        host.api.client.newCall(request.build()).execute().use { response ->
                            if(!response.isSuccessful)return@withContext null
                            val source=requireNotNull(response.body).source()
                            require(!source.request(if(sound)65537L else 4194305L))
                            source.readByteArray()
                        }
                    }
                    android.util.Base64.encodeToString(bytes,android.util.Base64.NO_WRAP)
                }
            } finally { if(!sound && !loading)fetchingSpeech=false }
            if(raw!=null && allowed() && (!loading || lastSpeech!=item)) {
                val gain=if(sound)host.prefs.getInt("soundLevel",45) else voiceLevel(sender).coerceAtMost(100)
                run(obj("wav" to raw,"epoch" to epoch,"channelId" to channel,"volume" to gain/100.0),
                    if(sound)media::playSoundboard else media::playSpeech)
            }
        } finally { if(!sound)playback.unlock() }
    }
    fun transferHere()=host.task {
        check(channel.isEmpty() && direct.isEmpty())
        val target=ack("voice:transfer-target").child("target")
        val destination=host.data.rows("channels").find { it.str("id")==target.str("channelId") }
        if(destination==null || target.str("epoch").isEmpty())host.notice(host.t("No active call on another device","تماس فعالی در دستگاه دیگر نیست"))
        else host.confirm(host.t("Move call here?","تماس به این دستگاه منتقل شود؟")+" · "+destination.str("name")) {
            join(destination,target)
        }
    }
    fun join(target:Obj,transfer:Obj?=null) = with(host) {
        if(channel.isNotEmpty()) { notice(t("Leave the current call first","ابتدا از تماس فعلی خارج شوید"));return@with }
        val start={ connect(target,transfer) }
        if(checkSelfPermission(Manifest.permission.RECORD_AUDIO)==android.content.pm.PackageManager.PERMISSION_GRANTED)start()
        else choices(t("Voice","تماس صوتی"),listOf(
            t("Enable microphone","فعال کردن میکروفون") to { permission(Manifest.permission.RECORD_AUDIO,start) },
            t("Listen only","فقط شنیدن") to start))
    }
    private fun connect(target:Obj,transfer:Obj?) = host.task {
        val id=target.str("id")
        val serial=++attempt
        try {
            val joinBody=obj("channelId" to id,"eligible" to true,"recoverable" to true,"nativeKeepalive" to true)
            if(transfer!=null)joinBody.addProperty("transferEpoch",transfer.str("epoch"))
            joined=ack("voice:join",joinBody)
            channel=id
            inCall=true
            name=target.str("name")
            room=joined.child("room")
            muted=true
            deaf=false
            lost=false
            musicLevel=if(host.prefs.getBoolean("startMusicMuted",false))0 else host.prefs.getInt("musicLevel",30)
            listenOnly=false
            joining=true
            val args=mediaJoinArgs(id,false)
            check(serial==attempt)
            val result=run(args,media::join)
            check(serial==attempt)
            joining=false
            applyLevels(room.rows("members"))
            listenOnly=result.flag("listenOnly")
            deaf=transfer?.flag("deafened")==true
            state()
            reportQuality(serial)
            host.cue("voice",android.media.ToneGenerator.TONE_PROP_ACK)
            host.home()
        } catch(e:Exception) { if(serial==attempt) close();throw e }
    }
    private suspend fun state() {
        val params=obj("muted" to (muted || listenOnly || deaf),"deafened" to deaf)
        run(params,media::setState)
        render()
        if(direct.isEmpty())ack("voice:state",params)
    }
    private suspend fun stopShare() {
        lease=""
        previewJob?.cancel()
        sharePolicy=Obj()
        soundShared=false
        run(action=media::stopShare)
        ack("share:stop")
    }
    private fun publishStill() {
        previewJob?.cancel()
        val target=lease
        if(target.isEmpty() || !room.flag("sharePreviews"))return
        previewJob=host.scope.launch {
            try {
                ack("share:preview",obj("leaseId" to target,"image" to ""))
                if(!host.prefs.getBoolean("shareStill",false))return@launch
                delay(550)
                val image=run(obj("leaseId" to target),media::captureSharePreview).str("image")
                if(lease==target && isActive && host.prefs.getBoolean("shareStill",false) && room.flag("sharePreviews"))
                    ack("share:preview",obj("leaseId" to target,"image" to image))
            } catch(e:Exception) {
                if(isActive && lease==target)host.notice(host.t("Could not update the room preview","پیش‌نمایش اتاق به‌روز نشد"))
            }
        }
    }
    private fun showStill(id:String,name:String,watch:()->Unit)=host.task {
        val serial=++previewRequest
        val image=ack("share:preview:get",obj("leaseId" to id)).str("image")
        if(serial!=previewRequest || !room.flag("sharePreviews") || room.rows("shares").none { it.str("id")==id })return@task
        if(image.isBlank()) {
            host.notice(host.t("No preview available","پیش‌نمایش موجود نیست"))
            return@task
        }
        require(image.length<=36*1024)
        val bytes=android.util.Base64.decode(image,android.util.Base64.DEFAULT)
        val picture=ImageView(host).apply {
            adjustViewBounds=true
            setImageBitmap(requireNotNull(android.graphics.BitmapFactory.decodeByteArray(bytes,0,bytes.size)))
            contentDescription=name
        }
        previewLease=id
        previewDialog=android.app.AlertDialog.Builder(host).setTitle(name).setView(picture)
            .setPositiveButton(host.t("Watch","تماشا")) { _,_-> watch() }
            .setNegativeButton(android.R.string.cancel,null)
            .setOnDismissListener { previewDialog=null;previewLease="" }.show()
        host.activeDialog=previewDialog
    }
    private fun shareSettings()=with(host) {
        val origin=channel
        val existing=lease
        val adjust=existing.isNotEmpty()
        val fields=column()
        fun select(label:String,values:List<String>,index:Int):Spinner {
            add(fields,text(label,14,SUB))
            val control=Spinner(host).apply {
                contentDescription=label
                adapter=ArrayAdapter(host,android.R.layout.simple_spinner_dropdown_item,values)
                setSelection(index.coerceAtLeast(0))
            }
            add(fields,control)
            return control
        }
        val mode=select(t("Quality","کیفیت"),shareQualities,shareQualities.indexOf(prefs.getString("shareQuality","720p15").orEmpty()))
        val rate=select(t("Screen bandwidth","پهنای باند تصویر"),shareRates.map { (it/1000).toString()+" kbps" },
            shareRates.indexOf(prefs.getInt("shareBandwidth",450000)))
        val max=data.child("screenPolicy").str("maxBitrate").toIntOrNull()
        if(max!=null)add(fields,text(t("Server limit","سقف سرور")+" · "+max/1000+" kbps",13,SUB))
        val still=checkRow(t("Show a preview to everyone in this call","نمایش یک تصویر از صفحه به تمام اعضای تماس"),prefs.getBoolean("shareStill",false))
        if(room.flag("sharePreviews"))add(fields,still)
        val audio=checkRow(t("Include device audio","با صدای دستگاه"),false)
        if(!adjust && !listenOnly && room.str("transport")=="livekit")add(fields,audio)
        activeDialog=android.app.AlertDialog.Builder(host).setTitle(t("Screen sharing","اشتراک صفحه"))
            .setView(ScrollView(host).apply { addView(fields) })
            .setNegativeButton(android.R.string.cancel,null)
            .setPositiveButton(if(adjust)t("Apply","اعمال") else t("Share","اشتراک")) { _,_->
                if(origin==channel && existing==lease) {
                    val quality=shareQualities[mode.selectedItemPosition]
                    val bandwidth=shareRates[rate.selectedItemPosition]
                    prefs.edit().putString("shareQuality",quality).putInt("shareBandwidth",bandwidth)
                        .putBoolean("shareStill",still.isChecked).apply()
                    if(adjust) {
                        publishStill()
                        task {
                            val args=obj("leaseId" to existing,"expectedRevision" to leaseRevision,
                                "frameRate" to quality.substringAfter("p").toInt())
                            if(quality.startsWith("1080"))args.addProperty("height",1080)
                            else if(sharePolicy.str("maxHeight")=="1080")args.addProperty("height",720)
                            val next=ack("share:update",args).child("lease")
                            if(lease!=existing)return@task
                            rememberPolicy(next)
                            val config=captureConfig(quality,bandwidth,next,data.child("screenPolicy"),soundShared)
                            run(config,media::setShareQuality)
                            notice(config.str("quality")+" · "+(config.str("bitrate").toInt()/1000)+" kbps")
                        }
                    } else share(quality,bandwidth,audio.isChecked)
                }
            }.show()
    }
    private fun rememberPolicy(value:Obj) {
        check(value.str("id")==lease)
        sharePolicy=value
        leaseRevision=value.str("policyRevision").toInt()
    }
    private fun share(quality:String,bandwidth:Int,audio:Boolean) = host.task {
        val args=obj("protocolVersion" to 2,"includeAudio" to audio)
        if(quality.startsWith("1080"))args.addProperty("height",1080)
        val serial=attempt
        var policy=ack("share:start",args).child("lease")
        if(serial!=attempt)return@task
        lease=policy.str("id")
        try {
            if(quality.endsWith("30") && policy.str("maxFrameRate")=="30")policy=ack("share:update",
                obj("leaseId" to lease,"expectedRevision" to policy.str("policyRevision").toInt(),"frameRate" to 30)).child("lease")
            rememberPolicy(policy)
            val config=captureConfig(quality,bandwidth,policy,host.data.child("screenPolicy"),audio)
            if(audio)config.add("audioCredentials",ack("voice:sfu",obj("channelId" to channel,"purpose" to "screenAudio","leaseId" to lease)))
            if(serial!=attempt)return@task
            run(config,media::startShare)
            soundShared=audio
            publishStill()
        } catch(e:Exception) { if(serial==attempt)runCatching { stopShare() };throw e }
    }
    private var participantRefresh:(()->Unit)?=null
    fun banner() {
        speakerCards.clear()
        participantRefresh=null
        speakingLabel=null
        panels.leavePage()
        panel=null
        if(channel.isEmpty())return
        panel=host.row().also { host.add(host.screen,it) }
        render()
    }
    private fun menu()=with(host) {
        val actions=mutableListOf<Pair<String,()->Unit>>()
        actions+=(if(deaf)t("Listen","شنیدن") else t("Deafen","قطع دریافت")) to { task { deaf=!deaf; state() } }
        actions+=t("Audio output","خروجی صدا") to { task {
            val devices=run(action=media::getAudioRoutes).rows("devices")+obj("id" to "system","name" to t("System","سیستم"))
            choices(t("Audio output","خروجی صدا"),devices.map { device ->
                device.str("name") to {
                    val route={ task { run(obj("deviceId" to device.str("id")),media::setDevice);Unit } }
                    if(Build.VERSION.SDK_INT>=31 && device.str("name")=="Bluetooth")permission(Manifest.permission.BLUETOOTH_CONNECT,route) else route()
                }
            })
        } }
        if(direct.isNotEmpty()) { choices(name,actions);return@with }
        for((pref,label) in listOf("speech" to t("Read aloud playback","پخش پیام‌های خواندنی"),
            "sounds" to t("Sound effects","پخش افکت‌های صوتی"))) {
            val enabled=prefs.getBoolean(pref,true)
            actions+=((if(enabled)"✓  " else "○  ")+label) to {
                prefs.edit().putBoolean(pref,!enabled).apply()
                if(enabled)task { run(action=if(pref=="speech")media::stopSpeech else media::stopSoundboard) }
            }
        }
        val saver=prefs.getBoolean("dataSaver",false)
        actions+=(if(saver)t("Disable data saver","خاموش کردن صرفه‌جویی اینترنت") else t("Data saver","صرفه‌جویی اینترنت")) to {
            task {
                run(obj("enabled" to !saver),media::setDataSaver)
                prefs.edit().putBoolean("dataSaver",!saver).apply()
            }
        }
        actions+=t("Call participants","اعضای تماس") to { participants() }
        actions+=t("Connection diagnostics","وضعیت اتصال") to { diagnostics() }
        actions+=t("Soundboard volume","بلندی صدای افکت‌ها") to {
            slider(t("Soundboard","افکت‌ها"),prefs.getInt("soundLevel",45),100) { prefs.edit().putInt("soundLevel",it).apply() }
        }
        actions+=t("Music","موسیقی") to { music(channel) }
        actions+=t("Games","بازی‌ها") to { Games(host,channel).catalog() }
        actions+=t("Soundboard","افکت‌های صوتی") to { soundboard(channel) }
        actions+=(if(lease.isEmpty())t("Share screen","اشتراک صفحه") else t("Adjust screen sharing","تنظیم اشتراک صفحه")) to { shareSettings() }
        if(lease.isNotEmpty())actions+=t("Stop sharing","توقف اشتراک") to { task { stopShare() } }
        if(lease.isNotEmpty()) {
            actions+=t("Preview my screen","پیش‌نمایش صفحهٔ من") to { task {
                val image=run(obj("leaseId" to lease),media::captureSharePreview).str("image")
                val bytes=android.util.Base64.decode(image,android.util.Base64.DEFAULT)
                imageDialog(requireNotNull(android.graphics.BitmapFactory.decodeByteArray(bytes,0,bytes.size)))
            } }
            if(soundShared)actions+=t("Stop sharing sound","توقف پخش صدای دستگاه") to { task {
                media.silenceScreen();soundShared=false
                rememberPolicy(ack("share:update",obj("leaseId" to lease,"expectedRevision" to leaseRevision,"includeAudio" to false)).child("lease"))
            } }
            actions+=t("Live pointers","نشانگر زنده") to {
                choices(t("Live pointers","نشانگر زنده"),listOf(true,false).map { enabled ->
                    (if(enabled)t("Allow","مجاز") else t("Disable","غیرفعال")) to { task { ack("share:pointer-policy",obj("leaseId" to lease,"enabled" to enabled)) } }
                })
            }
        }
        if(room.rows("shares").isNotEmpty())actions+=t("Stream viewers","بینندگان پخش") to { audience() }
        for(item in room.rows("shares")) {
            val uid=item.str("userId")
            if(uid==me.str("id"))continue
            val user=room.rows("members").firstOrNull { it.child("user").str("id")==uid }?.child("user")?.str("displayName").orEmpty()
            fun watch(replace:String?=null):Unit=task {
                if(!room.rows("shares").any { it.str("id")==item.str("id") })return@task
                if(replace!=null) {
                    val old=room.rows("shares").firstOrNull { it.str("userId")==replace } ?: return@task
                    run(obj("userId" to replace,"leaseId" to old.str("id"),"enabled" to false),media::subscribe)
                    watching.remove(replace)
                    announceWatch()
                }
                if(uid !in watching && watching.size>=3) {
                    choices(t("Replace a stream","جایگزینی پخش"),watching.map { userId->
                        val memberName=room.rows("members").firstOrNull { it.child("user").str("id")==userId }
                            ?.child("user")?.str("displayName").orEmpty()
                        memberName to { watch(userId) }
                    })
                    return@task
                }
                run(obj("userId" to uid,"leaseId" to item.str("id"),"enabled" to true),media::subscribe)
                watching.add(uid);announceWatch()
                if(uid in watching)runCatching { run(obj("userId" to uid),media::showVideo) }
            }
            if(room.flag("sharePreviews") && uid !in watching)
                actions+=(t("Preview ","پیش‌نمایش ")+user) to { showStill(item.str("id"),user) { watch() } }
            actions+=(t("Watch ","تماشا ")+user) to { watch() }
            if(uid in watching) {
                actions+=(t("Stream volume · ","صدای پخش · ")+user) to {
                    slider(user,100,200) { level-> task { run(obj("leaseId" to item.str("id"),"volume" to level/100.0),media::setStreamVolume) } }
                }
                actions+=(t("Stop watching · ","توقف تماشا · ")+user) to { task {
                    run(obj("userId" to uid,"leaseId" to item.str("id"),"enabled" to false),media::subscribe)
                    watching.remove(uid);announceWatch()
                } }
            }
        }
        for(member in room.rows("members")) {
            val user=member.child("user")
            if(user.str("id")==me.str("id"))continue
            actions+=user.str("displayName") to {
                val key="muteSound."+me.str("id")+"."+user.str("id")
                val silent=prefs.getBoolean(key,prefs.getBoolean("muteSound."+user.str("id"),false))
                choices(user.str("displayName"),listOf(
                    t("Volume","بلندی صدا") to { slider(user.str("displayName"),voiceLevel(user.str("id")),200) { volume->
                        task {
                            run(obj("userId" to user.str("id"),"volume" to volume/100.0),media::setVolume)
                            prefs.edit().putInt(voiceVolumeKey(me.str("id"),user.str("id")),volume).apply()
                        }
                    } },
                    (if(silent)t("Unmute soundboard","فعال کردن افکت") else t("Mute soundboard","قطع افکت")) to { prefs.edit().putBoolean(key,!silent).apply() }
                ))
            }
        }
        choices(name,actions)
    }
    private fun participants()=with(host) {
        page(name) { home() }
        val list=body()
        val grid=android.widget.GridLayout(this).apply { columnCount=2 }
        fun redraw() {
            speakerCards.clear()
            grid.removeAllViews()
            for(member in room.rows("members")) {
                val user=member.child("user")
                val card=column().apply {
                    gravity=android.view.Gravity.CENTER;background=round(PANEL,14)
                    addView(Face(host,62).apply { bind(user.str("displayName"),user.str("avatar"),border=user.str("profileFrame")) },
                        LinearLayout.LayoutParams(dp(62),dp(62)))
                    addView(text((if(member.flag("muted") || member.flag("serverMuted"))"🔇 " else "")+user.str("displayName"),14))
                    addView(text("",12,SUB).also { bindPing(it,user.str("id")) })
                    setOnClickListener { profileCard(user) }
                }
                speakerCards[user.str("id")]=card
                grid.addView(card,android.widget.GridLayout.LayoutParams().apply {
                    width=(resources.displayMetrics.widthPixels-dp(72))/2;height=dp(134);setMargins(dp(4),dp(4),dp(4),dp(4))
                })
            }
            updateSpeakers()
        }
        participantRefresh=::redraw
        redraw()
        add(list,grid)
    }
    private fun diagnostics()=host.task {
        val start=android.os.SystemClock.elapsedRealtime()
        host.request("/auth/me")
        val elapsed=android.os.SystemClock.elapsedRealtime()-start
        val stats=withTimeoutOrNull(4500) { run(action=media::getStats) } ?: Obj()
        val summary=listOf("API · $elapsed ms",room.str("transport"),qualitySummary(stats,host.fa)).filter { it.isNotEmpty() }.joinToString("\n")
        val serial=attempt
        var latest=summary
        val dialog=android.app.AlertDialog.Builder(host).setTitle(host.t("API response & media","زمان پاسخ سرور و رسانه"))
            .setMessage(summary).setPositiveButton(host.t("Copy","کپی")) { _,_->host.copy(latest) }.show()
        host.activeDialog=dialog
        host.scope.launch {
            while(dialog.isShowing && serial==attempt) {
                delay(5000)
                if(!dialog.isShowing || serial!=attempt)break
                val update=runCatching { withTimeoutOrNull(4500) { run(action=media::getStats) } }.getOrNull() ?: continue
                latest=listOf("API · $elapsed ms",room.str("transport"),qualitySummary(update,host.fa)).filter { it.isNotBlank() }.joinToString("\n")
                if(dialog.isShowing && serial==attempt)dialog.setMessage(latest)
            }
        }
    }
    private fun audience()=host.task {
        val watched=watchedIds()
        val result=ack("share:audience",obj("watching" to watched))
        val users=room.rows("members").map { it.child("user") }.associate { it.str("id") to it.str("displayName") }
        val names=result.child("roomViewers").entrySet().map { e->
            val source=room.rows("shares").firstOrNull { it.str("id")==e.key }?.str("userId")
            users[source].orEmpty()+" · "+e.value.asJsonArray.joinToString("، ") { users[it.asString]?:"—" }.ifBlank { "0" }
        }
        val viewers=if(names.isEmpty())result.getAsJsonArray("viewers")?.map { users[it.asString]?:"—" }.orEmpty() else emptyList()
        host.activeDialog=android.app.AlertDialog.Builder(host).setTitle(host.t("Viewers","بینندگان"))
            .setMessage((viewers+names).distinct().joinToString("\n").ifBlank { "0" }).setPositiveButton(android.R.string.ok,null).show()
    }
    private fun render() = with(host) {
        val view=panel ?: return@with
        view.removeAllViews()
        view.background=round(0xff183c32.toInt(),14)
        val info=column()
        info.addView(text("",13,MINT).apply {
            maxLines=1
            ellipsize=android.text.TextUtils.TruncateAt.END
            speakingLabel=this
            updateSpeakers()
            setPadding(dp(12),dp(4),dp(10),0)
            setCompoundDrawablesRelativeWithIntrinsicBounds(symbol(Mark.SOUND,MINT,15),null,null,null)
            compoundDrawablePadding=dp(6)
        })
        info.addView(text(if(direct.isNotEmpty())name else name+" · "+room.rows("members").size,14).apply {
            maxLines=1
            ellipsize=android.text.TextUtils.TruncateAt.END
            setPadding(dp(12),0,dp(10),dp(4))
        })
        info.setOnClickListener { menu() }
        add(view,info,true,0)
        if(direct.isEmpty() && room.flag("musicAvailable"))add(view,icon(Mark.SOUND,t("Music","موسیقی")) { music(channel) }.apply {
            setOnLongClickListener { listening();true }
        })
        val label=if(listenOnly)t("Listen only","شنونده") else if(muted)t("Unmute","میکروفن") else t("Mute","قطع صدا")
        add(view,icon(if(muted || listenOnly)Mark.MUTED else Mark.MIC,label) {
            if(listenOnly)notice(t("Rejoin with microphone access","با دسترسی میکروفن دوباره وارد شوید"))
            else task { muted=!muted;state();cue("voice") }
        }.apply { background=round(0x24ffffff) })
        add(view,icon(Mark.END,t("Leave","خروج")) { close() }.apply { background=round(0xffc53947.toInt()) })
    }
    fun close(notify:Boolean=true) {
        if(channel.isEmpty() && direct.isEmpty())return
        if(notify)host.cue("voice",android.media.ToneGenerator.TONE_PROP_NACK)
        val dm=direct
        direct=""
        ringing?.dismiss()
        ringing=null
        attempt++
        recovering?.cancel()
        reporting?.cancel()
        joining=false
        lost=false
        restartMedia=false
        inCall=false
        pressure=false
        channel=""
        room=Obj()
        deaf=false
        previewJob?.cancel()
        previewDialog?.dismiss()
        panels.leavePage()
        speakerCards.clear()
        participantRefresh=null
        speakingLabel=null
        seenSpeech.clear()
        lastSpeech=""
        timer?.cancel();speakers.clear()
        speechProgress=""
        joined=Obj()
        lease=""
        audienceJob?.cancel();watching.clear()
        panel?.let { host.screen.removeView(it) }
        panel=null
        val wire=host.live
        media.leave(MediaCommand(Obj()))
        if(notify)host.scope.launch { runCatching {
            if(dm.isEmpty())wire?.ack("voice:leave") else wire?.ack("dm:call",obj("action" to "end","id" to dm))
        } }
    }
}
