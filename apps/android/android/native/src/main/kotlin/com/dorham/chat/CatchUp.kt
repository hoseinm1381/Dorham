package com.dorham.chat

import android.widget.LinearLayout
import kotlinx.coroutines.*
import java.net.URLEncoder

internal fun MainActivity.acceptInvite(code:String)=task {
    val destination=request("/invites/join",obj("code" to code))
    selectedServer=destination.str("id")
    unreadOnly=false
    loadHome()
    val channel=data.rows("channels").find { it.str("id")==destination.str("channelId") }
    if(channel!=null) {
        if(channel.str("kind")=="voice")voicePreview(channel)
        else entries().find { it.id==channel.str("conversationId") }?.let { chat(it) }
    }
}
private val inviteUrl=Regex("https://dorhamapp[.]ir/[?]invite=([a-zA-Z0-9_-]{10,100})")
internal fun MainActivity.inviteCard(parent:LinearLayout,content:String) {
    val code=inviteUrl.find(content)?.groupValues?.get(1) ?: return
    val version=generation
    val button=button(t("Dorham invite","دعوت‌نامه دورهم"),PRIMARY) {
        confirm(t("Open invitation?","دعوت‌نامه باز شود؟")) { acceptInvite(code) }
    }
    add(parent,button)
    if(offline)return
    val existing=inviteNames[code]
    if(existing!=null) { button.text=existing;return }
    scope.launch {
        delay(300)
        if(generation!=version || button.parent==null)return@launch
        val result=runCatching { request("/invites/$code/preview") }.getOrNull() ?: return@launch
        if(generation!=version)return@launch
        val label=listOf(result.str("serverName"),result.str("channelName")).filter { it.isNotBlank() }.joinToString(" · ")
        if(label.isNotBlank()) { inviteNames.put(code,label);button.text=label }
    }
}
internal fun MainActivity.catchUp(kind:String,title:String) {
    page(title) { home() }
    val token=generation
    val list=body()
    val dms=data.rows("dms").map { it.str("id") }.toSet()
    val account=me.str("id")
    val targets=entries().filter { it.unread && (kind!="dm" || it.id in dms) }.iterator()
    val label=text(t("Loading…","در حال دریافت…"),14,SUB)
    add(list,label)
    fun more() {
        scope.launch {
            var failures=0
            var count=0
            while(generation==token && targets.hasNext() && count++<10) {
                val entry=targets.next()
                val id=entry.id
                val read=data.child("unread").child(id).str("readSequence").toLongOrNull()?:0L
                val marked=prefs.getString("flag.$account.$id","")
                try {
                    var suffix=""
                    var total=0
                    do {
                        val response=if(offline)cached("history.$account.$id") ?: Obj() else request("/conversations/$id/messages$suffix")
                        if(generation!=token)return@launch
                        val messages=response.rows("messages")
                        total+=messages.size
                        for(item in messages.asReversed()) {
                            if(item.flag("deleted") || item.child("author").str("id")==account)continue
                            if((item.str("sequence").toLongOrNull()?:0L)<=read && item.str("id")!=marked)continue
                            if(kind=="mentions" && item.rows("mentions").none { it.str("userId")==account })continue
                            if(kind=="replies" && item.str("replyTo").isBlank())continue
                            add(list,button(entry.title+" · "+item.child("author").str("displayName")+"\n"+item.str("content").take(200)) {
                                messageTarget=item.str("id");chat(entry)
                            })
                        }
                        val first=messages.firstOrNull()?.str("sequence")?.toLongOrNull()?:break
                        if(!response.flag("hasMore") || first<=read)break
                        suffix="?before=$first"
                    } while(total<500)
                } catch(e:Exception) { failures++ }
            }
            if(generation!=token)return@launch
            label.text=when { failures>0->t("Some chats were unavailable","بعضی گفتگوها در دسترس نبودند")
                list.childCount==1->t("No results","بدون نتیجه")
                else->title }
            if(targets.hasNext())add(list,button(t("More","بیشتر")) { list.removeViewAt(list.childCount-1);more() })
        }
    }
    more()
}
