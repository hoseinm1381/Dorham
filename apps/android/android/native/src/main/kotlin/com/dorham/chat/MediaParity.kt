package com.dorham.chat

import java.util.Locale
import java.util.UUID

/** Account-specific volume keys deliberately match the one-time Android importer. */
internal fun voiceVolumeKey(account:String,user:String)="voiceLevel.$account.$user"
internal fun musicFavoriteKey(account:String,track:String)="musicFavorite.$account.$track"

internal fun latencySamples(items:List<Obj>)=items.mapNotNull { item ->
    val value=item.str("milliseconds").toIntOrNull()?.takeIf { it>=0 }
    val id=item.str("userId")
    if(id.isBlank() || value==null)null else id to value
}.toMap()

internal fun pauseForVoice(active:Boolean,congested:Boolean,saving:Boolean,speech:Boolean)=
    active && (congested || saving || speech)

// The first chunk uses the message UUID. Following chunks have a server-generated suffix.
internal fun speechPath(id:String):String? {
    val message=id.substringBefore("-tts-")
    if(runCatching { UUID.fromString(message).toString() }.getOrNull()!=message)return null
    if(id!=message && !Regex("-tts-[1-9][0-9]{0,5}").matches(id.removePrefix(message)))return null
    return "/voice/tts/$id/audio"
}

internal val shareQualities=listOf("480p15","480p30","720p15","720p30","1080p15","1080p30")
internal val shareRates=(300000..1500000 step 150000).toList()
internal fun captureConfig(quality:String,bandwidth:Int,policy:Obj,server:Obj,audio:Boolean):Obj {
    require(quality in shareQualities)
    val limit=minOf(server.str("maxBitrate").toIntOrNull()?:1500000,
        policy.str("maxBitrate").toIntOrNull()?:1500000,bandwidth.coerceIn(300000,1500000))
    val height=if(quality.startsWith("1080") && policy.str("maxHeight")!="1080")"720" else quality.substringBefore('p')
    val fps=minOf(quality.substringAfter('p').toInt(),server.str("maxFrameRate").toIntOrNull()?:30,
        policy.str("maxFrameRate").toIntOrNull()?:15)
    val sound=if(audio)minOf(48000,limit/4) else 0
    return obj("leaseId" to policy.str("id"),"includeAudio" to audio,"quality" to (height+"p"+fps),
        "fps" to fps,"bitrate" to limit-sound,"audioBitrate" to sound)
}

internal fun qualitySummary(stats:Obj,fa:Boolean):String {
    val info=stats.child("connectionQuality")
    val video=stats.child("publisherVideo")
    fun label(en:String,persian:String)=if(fa)persian else en
    return buildList<String> {
        fun metric(key:String,title:String,unit:String="",scale:Double=1.0,decimals:Int=0) {
            val value=info.str(key).toDoubleOrNull()?.takeIf { it.isFinite() } ?: return
            add(title+" · "+String.format(Locale.ROOT,"%."+decimals+"f",value*scale)+unit)
        }
        metric("roundTripMs",label("Media RTT","رفت و برگشت رسانه")," ms")
        metric("jitterMs",label("Jitter","نوسان تأخیر")," ms",decimals=1)
        metric("speechLoss",label("Concealed audio","اختلال صوتی"),"%",100.0,1)
        metric("audioPacketsLost",label("Lost audio packets","بسته‌های صوتی از دست‌رفته"))
        metric("screenLoss",label("Video packet loss","اتلاف بسته‌های تصویر"),"%",100.0,1)
        metric("streamFreezes",label("Video freezes","توقف تصویر"))
        metric("decodedFrames",label("Decoded frames","فریم‌های دریافتی"))
        if(video.str("frameWidth").isNotEmpty())add(label("Encoded","تصویر ارسالی")+" · "+
            video.str("frameWidth")+" × "+video.str("frameHeight")+"  "+video.str("framesPerSecond").let { if(it.isBlank())"" else "$it fps" })
    }.joinToString("\n")
}

internal fun libraryMatches(track:Obj,query:String,filter:String,favorite:Boolean):Boolean {
    if(filter=="favorites" && !favorite || filter=="radio" && !track.flag("live"))return false
    val term=query.trim()
    return term.isBlank() || track.str("id").equals(term,true) ||
        listOf("title","artist","album").joinToString(" ") { track.str(it) }.contains(term,true)
}

internal fun albumTrackIds(tracks:List<Obj>,query:String):List<String> =
    if(query.isBlank())emptyList() else tracks.filter { it.str("album").equals(query.trim(),true) }.map { it.str("id") }

internal fun musicSchedule(title:String,listId:String,at:Long,now:Long):Obj? {
    if(at !in (now+10000)..(now+30L*86400000) || title.trim().length !in 1..80 || listId.isBlank())return null
    return obj("title" to title.trim(),"playlist" to listId,"at" to at)
}

internal class MeshMetrics {
    private var rtt:Double?=null
    private var jitter:Double?=null
    private var samples=0L
    private var concealed=0L
    private var lost=0L
    private var freezes=0L
    private var decoded=0L
    private var video=false
    private var audio=false
    fun pair(seconds:Double?) {
        if(seconds!=null && seconds.isFinite() && seconds>=0)rtt=maxOf(rtt?:0.0,seconds*1000)
    }
    fun receive(values:Map<String,*>) {
        fun count(key:String)=((values[key] as? Number)?.toLong()?:0L).coerceAtLeast(0)
        when(values["kind"]) {
            "audio"-> {
                audio=true
                (values["jitter"] as? Number)?.toDouble()?.takeIf { it.isFinite() }?.let { jitter=maxOf(jitter?:0.0,it*1000) }
                samples+=count("totalSamplesReceived")
                concealed+=count("concealedSamples")
                lost+=count("packetsLost")
            }
            "video"-> {
                video=true
                freezes+=count("freezeCount")
                decoded+=count("framesDecoded")
            }
        }
    }
    fun summary()=obj("roundTripMs" to rtt,"jitterMs" to jitter,"speechLoss" to
        if(samples>0)(concealed.toDouble()/samples).coerceIn(0.0,1.0) else null,
        "audioPacketsLost" to lost.takeIf { audio },"streamFreezes" to freezes.takeIf { video },"decodedFrames" to decoded.takeIf { video })
}
