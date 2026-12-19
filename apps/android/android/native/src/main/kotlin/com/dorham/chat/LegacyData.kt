package com.dorham.chat

private val legacyId=Regex("[A-Za-z0-9_-]{1,100}")
private fun Obj.strings(key:String)=get(key)?.takeIf { it.isJsonArray }?.asJsonArray
    ?.mapNotNull { it.takeIf { v->v.isJsonPrimitive }?.asString } ?: emptyList()

internal fun reviewedPayload(message:Obj,conversations:Set<String>):Obj? {
    val id=message.str("conversationId")
    val rid=message.str("requestId")
    val text=message.str("content")
    val files=message.strings("attachmentIds")
    if(id !in conversations || !rid.matches(legacyId) || text.length>4000 ||
        (text.isBlank() && files.isEmpty()) || files.size>4 || files.any { !it.matches(legacyId) })return null
    return obj("conversationId" to id,"requestId" to rid,"content" to text,"attachmentIds" to files,
        "replyTo" to message.str("replyTo").takeIf { it.matches(legacyId) },"tts" to false,"review" to true)
}

internal fun MainActivity.importDraft(account:String,id:String,draft:Obj) {
    val key="draft.$account.$id"
    val writer=prefs.edit()
    val content=draft.str("text").ifBlank { draft.child("pending").str("content") }.take(4000)
    if(!prefs.contains(key) && content.isNotEmpty())writer.putString(key,content)
    val mid=draft.str("editingId")
    if(mid.matches(legacyId) && pendingEdit(id)==null)writer.putString("draft.edit.$account.$id",
        obj("editingId" to mid,"editText" to draft.str("editText").take(4000)).toString())
    if(!prefs.contains("draft.context.$account.$id")) {
        val raw=draft.rows("files").filter {
            it.str("id").matches(legacyId) && (it.str("expiresAt").toLongOrNull() ?: 0L)>System.currentTimeMillis()
        }.take(4).associate { it.str("id") to it.str("name").take(255) }
        saveDraftContext(account,id,draft.str("replyId").takeIf { it.matches(legacyId) },raw)
    }
    writer.apply()
}

internal fun MainActivity.importPreferences(account:String,row:Obj) {
    val writer=prefs.edit()
    fun bool(key:String,value:Boolean) { if(!prefs.contains(key))writer.putBoolean(key,value) }
    fun int(key:String,value:Int) { if(!prefs.contains(key))writer.putInt(key,value) }
    fun str(key:String,value:String) { if(!prefs.contains(key))writer.putString(key,value) }
    bool("classic",row.flag("classic"))
    val palette=when(if(row.flag("classic"))row.str("palette") else row.str("theme")) {
        "default"->"Dorham";"contrast"->"High contrast"
        "ocean","ember","forest","dusk"->row.str("palette").replaceFirstChar { it.uppercase() }
        "ash","onyx","light"->row.str("theme").replaceFirstChar { it.uppercase() }
        else->"Dark"
    }
    str("palette",palette)
    bool("autoUpdate",row.str("auto")!="false")
    bool("largeChat",row.flag("large"))
    bool("shareStill",row.str("still")=="true")
    val quality=row.child("quality")
    if(quality.str("quality").matches(Regex("(480|720|1080)p(15|30)")))str("shareQuality",quality.str("quality"))
    quality.str("bandwidth").toIntOrNull()?.let { int("shareBandwidth",it.coerceIn(64000,1500000)) }
    val storage=row.child("storage")
    bool("dataSaver",storage.flag("dataSaver"))
    storage.str("limit").toIntOrNull()?.takeIf { it in listOf(25,50,100,250,500) }?.let { int("diskMediaMiB",it) }
    bool("cue.game",row.str("game")=="on")
    int("game.volume",(row.str("gameVolume").toIntOrNull()?:60).coerceIn(0,100))
    row.str("soundLevel").toIntOrNull()?.let { int("soundLevel",it.coerceIn(0,100)) }
    for(user in row.strings("muted"))if(user.matches(legacyId))bool("muteSound.$account.$user",true)
    val sounds=row.child("sounds")
    for(k in listOf("voice","messages"))bool("cue.$k",sounds.str(k)!="false")
    sounds.str("volume").toIntOrNull()?.let { int("cue.level",it.coerceIn(0,100)) }
    val music=row.child("music")
    bool("startMusicMuted",music.flag("startMuted"))
    int("duck",when(music.str("duck")) { "light"->1;"strong"->2;else->0 })
    music.str("level").toIntOrNull()?.let { int("musicLevel",it.coerceIn(0,100)) }
    for(track in music.strings("favorites").take(500))bool("musicFavorite.$account."+track.take(200),true)
    val levels=row.child("levels")
    for(user in levels.keySet().take(100))if(user.matches(legacyId))
        levels.str(user).toDoubleOrNull()?.let { int("voiceLevel.$account.$user",it.toInt().coerceIn(0,200)) }
    val servers=data.rows("servers").map { it.str("id") }.toSet()
    for(folder in row.rows("folders")) {
        val name=folder.str("name").take(32)
        for(sid in folder.strings("serverIds"))if(sid in servers)str("folder.$account.$sid",name)
        bool("collapsed.folder.$account.$name",!folder.flag("expanded"))
    }
    val chats=entries().map { it.id }.toSet()
    val activity=row.child("activity")
    val rules=activity.child("alerts")
    for(id in chats+servers) {
        val rule=rules.child(id)
        val mode=rule.str("mode")
        if(mode in setOf("silent","important","all") && !prefs.contains("alerts.$account.$id")) {
            str("alerts.$account.$id",mode)
            writer.putLong("quiet.$account.$id",rule.str("until").toLongOrNull()?:0L)
        }
        val mark=activity.child("flagged").str(id)
        if(mark.matches(legacyId))str("flag.$account.$id",mark)
    }
    writer.apply()
}