package com.dorham.chat

import android.widget.*
import kotlinx.coroutines.*
import okhttp3.*
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.RequestBody.Companion.toRequestBody
import java.net.URLEncoder

private typealias MusicAction=(String,Obj)->Unit
private fun escapeAudio(s:String)=URLEncoder.encode(s,"UTF-8")
internal fun MainActivity.soundUpload(path:String) {
    prompt(t("Sound name · WAV up to 3 seconds","نام افکت · WAV حداکثر ۳ ثانیه")) { name ->
        confirm(t("I have permission to share this sound","اجازهٔ انتشار این صدا را دارم")) {
            files.choose("audio/*") { uri->task {
                withContext(Dispatchers.IO) {
                    val bytes=requireNotNull(contentResolver.openInputStream(uri)).use { input ->
                        val buffer=java.io.ByteArrayOutputStream()
                        val part=ByteArray(4096)
                        while(true) {
                            val n=input.read(part)
                            if(n<0)break
                            require(buffer.size()+n<=65536)
                            buffer.write(part,0,n)
                        }
                        buffer.toByteArray()
                    }
                    val body=MultipartBody.Builder().setType(MultipartBody.FORM).addFormDataPart("label",name)
                        .addFormDataPart("file","sound.wav",bytes.toRequestBody("audio/wav".toMediaType())).build()
                    api.client.newCall(api.mediaRequest(path).post(body).build()).execute().use { check(it.isSuccessful) }
                }
                notice(t("Uploaded","ارسال شد"))
            } }
        }
    }
}
internal fun MainActivity.musicTools(channel:String,box:LinearLayout,result:Obj,command:MusicAction) {
    val state=result.child("state")
    val now=state.child("current").child("track")
    val duration=now.str("duration").toIntOrNull()?:0
    if(duration>100 && !now.flag("live")) {
        val seek=SeekBar(this).apply {
            max=duration-100;progress=state.str("position").toIntOrNull()?:0
            isEnabled=result.flag("canDJ");contentDescription=t("Playback position","موقعیت پخش")
            setOnSeekBarChangeListener(object:SeekBar.OnSeekBarChangeListener {
                override fun onProgressChanged(bar:SeekBar,v:Int,user:Boolean) {}
                override fun onStartTrackingTouch(bar:SeekBar) {}
                override fun onStopTrackingTouch(bar:SeekBar) { command("seek",obj("position" to bar.progress)) }
            })
        }
        add(box,seek)
        val token=generation
        if(state.str("status")=="playing")scope.launch {
            while(generation==token && seek.isAttachedToWindow && seek.progress<seek.max) {
                delay(1000);if(!seek.isPressed)seek.progress+=1000
            }
        }
    }
    if(result.flag("canDJ"))listeningParties(state,box,command)
    add(box,button(t("Listening preferences","تنظیمات شنیدن")) { calls.listening() })
    add(box,button(t("Playlists","لیست‌های پخش")) {
        val controls=mutableListOf<Pair<String,()->Unit>>()
        controls+=t("New playlist","لیست جدید") to { editTracks(result,null,command) }
        controls+=t("Community playlists","لیست‌های عمومی") to { communityMusic(channel,"",command) }
        for(list in state.rows("playlists"))controls+=list.str("name") to {
            val id=list.str("id")
            val actions=mutableListOf<Pair<String,()->Unit>>()
            actions+=t("Play","پخش") to { command("import",obj("playlist" to id)) }
            if(list.flag("manageable") || list.flag("collaborative"))actions+=t("Edit","ویرایش") to { editTracks(result,list,command) }
            if(list.flag("manageable"))actions+=t("Delete","حذف") to { confirm(list.str("name")+"?") { command("deletePlaylist",obj("playlist" to id)) } }
            if(result.flag("canDJ") && list.flag("shared"))actions+=t("Autoplay","پخش خودکار") to { command("autoplay",obj("playlist" to id)) }
            choices(list.str("name"),actions)
        }
        choices(t("Playlists","لیست‌های پخش"),controls)
    })
    add(box,button(t("Recently played","تاریخچهٔ پخش")) {
        choices(t("Add again","افزودن دوباره"),state.rows("history").map { e ->
            e.child("track").str("title") to { command("add",obj("track" to e.child("track").str("id"))) }
        })
    })
    for(entry in state.rows("pending"))add(box,button(t("Request","درخواست")+" · "+entry.child("track").str("title")) {
        val actions=if(result.flag("canDJ"))listOf("approve","reject") else listOf("remove")
        choices(entry.child("track").str("title"),actions.map { key->key to { command(key,obj("entry" to entry.str("id"),"pending" to true)) } })
    })
    if(result.flag("canDJ"))add(box,button(t("DJ controls","کنترل پخش اتاق")) {
        choices("DJ",listOf(
            t("Room volume","صدای اتاق") to { slider(t("Volume","صدا"),state.str("volume").toIntOrNull()?:30,state.child("policy").str("maxVolume").toIntOrNull()?:100) { command("volume",obj("value" to it)) } },
            t("Undo shuffle","لغو تصادفی") to { command("unshuffle",Obj()) },
            t("Clear queue","خالی کردن صف") to { confirm(t("Clear queue?","صف خالی شود؟")) { command("clear",Obj()) } },
            t("Stop autoplay","قطع پخش خودکار") to { command("autoplay",obj("playlist" to "")) },
            (if(state.flag("lowBandwidth"))"✓ " else "")+t("Low bandwidth","مصرف کمتر") to { command("quality",obj("lowBandwidth" to !state.flag("lowBandwidth"))) }
        ))
    })
    if(result.flag("canManage"))add(box,button(t("Music permissions","دسترسی‌های موسیقی")) {
        page(t("Music permissions","دسترسی‌های موسیقی")) { music(channel) }
        val form=body()
        val policy=state.child("policy").deepCopy()
        for(key in listOf("disabled","fair","allowUploads","allowExplicit","history"))add(form,checkRow(key,policy.flag(key)) { policy.addProperty(key,it) })
        add(form,button(t("Who can queue?","حق درخواست آهنگ")) {
            choices("DJ",listOf("open","dj","approval").map { mode->mode to { policy.addProperty("mode",mode) } })
        })
        add(form,button(t("DJ role","نقش دی‌جی")) {
            choices("DJ",(listOf(Obj())+result.rows("roles")).map { role->role.str("name").ifBlank { "—" } to { policy.addProperty("djRole",role.str("id")) } })
        })
        add(form,button(t("Volume limit","حد بلندی صدا")) { slider("Max",policy.str("maxVolume").toIntOrNull()?:100,100) { policy.addProperty("maxVolume",maxOf(10,it)) } })
        add(form,button(t("Save","ذخیره"),PRIMARY) { policy.addProperty("djRole",policy.str("djRole"));command("policy",policy) })
    })
}
private fun MainActivity.listeningParties(state:Obj,box:LinearLayout,command:MusicAction) {
    val disabled=state.child("policy").flag("disabled")
    val options=state.rows("playlists").filter { list->
        list.flag("shared") && list.get("tracks")?.takeIf { it.isJsonArray }?.asJsonArray?.size()?.let { it>0 }==true
    }
    val format=java.text.DateFormat.getDateTimeInstance(java.text.DateFormat.MEDIUM,java.text.DateFormat.SHORT)
    val title=t("Listening parties","جلسه‌های پخش گروهی")
    add(box,button(title+" · "+state.rows("events").size) {
        val actions=mutableListOf<Pair<String,()->Unit>>()
        for(event in state.rows("events")) {
            val at=event.str("at").toLongOrNull() ?: continue
            val name=event.str("title")+" · "+format.format(java.util.Date(at))
            actions+=name to {
                if(!disabled)confirm(t("Cancel session?","جلسه لغو شود؟")+" "+name) {
                    command("cancelEvent",obj("event" to event.str("id")))
                }
            }
        }
        if(!disabled)actions+=t("Schedule session","زمان‌بندی پخش") to {
            if(options.isEmpty())notice(t("Create a shared playlist with tracks first","ابتدا یک لیست اشتراکی دارای آهنگ بسازید"))
            else choices(t("Shared playlist","لیست اشتراکی"),options.map { list->
                list.str("name") to {
                    prompt(t("Session name","نام جلسه")) { name->
                        val calendar=java.util.Calendar.getInstance().apply {
                            add(java.util.Calendar.MINUTE,5)
                            set(java.util.Calendar.SECOND,0)
                            set(java.util.Calendar.MILLISECOND,0)
                        }
                        val token=generation
                        val picker=android.app.DatePickerDialog(this,{ _,year,month,day->
                            calendar.set(year,month,day)
                            activeDialog=android.app.TimePickerDialog(this,{ _,h,m->
                                calendar.set(java.util.Calendar.HOUR_OF_DAY,h)
                                calendar.set(java.util.Calendar.MINUTE,m)
                                val payload=musicSchedule(name,list.str("id"),calendar.timeInMillis,System.currentTimeMillis())
                                if(payload==null)notice(t("Use 1–80 characters and a time within the next 30 days","نام ۱ تا ۸۰ حرف و زمان در ۳۰ روز آینده باشد"))
                                else if(token==generation)confirm(name+" · "+format.format(calendar.time)) {
                                    if(token==generation)command("schedule",payload)
                                }
                            },calendar.get(java.util.Calendar.HOUR_OF_DAY),calendar.get(java.util.Calendar.MINUTE),true).also { it.show() }
                        },calendar.get(java.util.Calendar.YEAR),calendar.get(java.util.Calendar.MONTH),calendar.get(java.util.Calendar.DAY_OF_MONTH))
                        picker.datePicker.minDate=System.currentTimeMillis()
                        picker.datePicker.maxDate=System.currentTimeMillis()+30L*86400000
                        activeDialog=picker
                        picker.show()
                    }
                }
            })
        }
        choices(title,actions)
    })
}
private fun MainActivity.editTracks(result:Obj,list:Obj?,command:MusicAction) {
    val panel=column()
    val name=input(t("Playlist name","نام لیست"),list?.str("name").orEmpty())
    val shared=checkRow(t("Shared","اشتراکی"),false)
    val collab=checkRow(t("Allow editing","اجازه ویرایش برای اعضا"),false)
    val queue=checkRow(t("Save current queue","ذخیرهٔ صف فعلی"),false)
    if(list==null || list.flag("manageable"))add(panel,name)
    if(list==null) { add(panel,shared);add(panel,collab);add(panel,queue) }
    val ids=list?.get("tracks")?.takeIf { it.isJsonArray }?.asJsonArray?.map { it.asString }.orEmpty().toMutableSet()
    for(track in result.rows("library")) {
        val id=track.str("id")
        add(panel,checkRow(track.str("title"),id in ids) { if(it)ids.add(id) else ids.remove(id) })
    }
    activeDialog=android.app.AlertDialog.Builder(this).setView(ScrollView(this).apply { addView(panel) })
        .setNegativeButton(android.R.string.cancel,null).setPositiveButton(android.R.string.ok) { _,_ ->
            val value=obj("tracks" to ids)
            if(list==null || list.flag("manageable"))value.addProperty("name",name.text.toString())
            if(list!=null) {
                value.addProperty("playlist",list.str("id"));command("updatePlaylist",value)
            } else {
                value.addProperty("shared",shared.isChecked);value.addProperty("collaborative",shared.isChecked && collab.isChecked)
                value.addProperty("queue",queue.isChecked);command("savePlaylist",value)
            }
        }.show()
}
private fun MainActivity.communityMusic(channel:String,query:String,command:MusicAction):Unit=task {
    val base="/voice/$channel/music"
    val path="$base/community"
    val info=request(path+"?q="+escapeAudio(query))
    page(t("Community playlists","لیست‌های عمومی")) { music(channel) }
    val box=body()
    val allowance=info.child("allowance")
    if(allowance.has("limitBytes")) {
        fun amount(key:String)=android.text.format.Formatter.formatFileSize(this,allowance.str(key).toLongOrNull()?:0L)
        add(box,text(t("Storage used","فضای مصرف‌شده")+" · "+amount("usedBytes")+" / "+amount("limitBytes"),14,SUB))
    }
    fun edit(key:String,params:Obj) {
        params.addProperty("action",key)
        task { request(path,params);screen.post { communityMusic(channel,query,command) } }
    }
    add(box,button(t("Search","جستجو")) { prompt(t("Search","جستجو"),query) { communityMusic(channel,it,command) } })
    if(info.flag("canEdit"))add(box,button(t("Create playlist","ساخت لیست")) { prompt(t("Name","نام")) { name ->
        choices(name,listOf(true,false).map { public->(if(public)t("Public","عمومی") else t("Private","خصوصی")) to { edit("create",obj("name" to name,"public" to public)) } })
    } })
    for(list in info.rows("lists"))add(box,button(list.str("name")) {
        val id=list.str("id")
        val own=info.flag("canEdit") && list.flag("owned")
        val operations=mutableListOf<Pair<String,()->Unit>>()
        operations+=t("Play playlist","پخش لیست") to { command("import",obj("memberList" to id)) }
        if(own) {
            operations+=t("Rename","تغییر نام") to { prompt(t("Name","نام"),list.str("name")) { edit("rename",obj("list" to id,"name" to it)) } }
            operations+=t("Add URL","افزودن لینک") to { prompt("HTTPS") { edit("addLink",obj("list" to id,"url" to it)) } }
            operations+=(if(list.flag("public"))t("Make private","خصوصی کردن") else t("Make public","عمومی کردن")) to {
                confirm(list.str("name")+"?") { edit("visibility",obj("list" to id,"public" to !list.flag("public"))) }
            }
            operations+=t("Delete","حذف") to { confirm(list.str("name")+"?") { edit("delete",obj("list" to id)) } }
            if(info.flag("canUpload") && list.flag("public"))operations+=t("Upload audio","آپلود موسیقی") to { uploadTrack(base,id) { communityMusic(channel,query,command) } }
        }
        for(track in list.rows("tracks"))operations+=track.str("title") to {
            val tid=track.str("id")
            val items=mutableListOf<Pair<String,()->Unit>>()
            items+=t("Play","پخش") to { command("add",obj("track" to tid)) }
            if(own)items+=t("Remove","حذف") to { edit("remove",obj("list" to id,"track" to tid)) }
            choices(track.str("title"),items)
        }
        choices(list.str("name"),operations)
    })
}
private fun MainActivity.uploadTrack(base:String,id:String,refresh:()->Unit) {
    files.choose("audio/*") { uri->prompt(t("Title","نام آهنگ")) { name ->
        choices(t("Content","محتوا"),listOf("yes","no").map { explicit->
            (if(explicit=="yes")t("Explicit","محتوای بزرگسال") else t("Clean","عادی")) to {
                confirm(t("I have permission to publish this audio publicly","اجازه انتشار عمومی این آهنگ را دارم")) { task {
                    withContext(Dispatchers.IO) {
                        val path="$base/upload?list="+escapeAudio(id)+"&name="+escapeAudio(name)+"&rights=yes&explicit=$explicit"
                        val size=contentResolver.openAssetFileDescriptor(uri,"r")?.use { it.length }?:-1L
                        require(size in 1..31457280L)
                        val body=object:RequestBody() {
                            override fun contentLength()=size
                            override fun contentType()="application/octet-stream".toMediaType()
                            override fun writeTo(sink:okio.BufferedSink) {
                                requireNotNull(contentResolver.openInputStream(uri)).use { input->input.copyTo(sink.outputStream()) }
                            }
                        }
                        api.client.newCall(api.mediaRequest(path).post(body).build()).execute().use { check(it.isSuccessful) }
                    }
                    notice(t("Uploaded","آپلود شد"))
                    screen.post { refresh() }
                } }
            }
        })
    } }
}
