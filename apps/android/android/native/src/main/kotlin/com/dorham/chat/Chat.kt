package com.dorham.chat

import android.view.*
import android.widget.*
import androidx.core.widget.doAfterTextChanged
import kotlinx.coroutines.*
import java.net.URLEncoder
import java.text.DateFormat
import java.util.Date
import androidx.core.text.BidiFormatter

internal fun MainActivity.chat(entry:InboxEntry) {
    fun leave() { home();syncInbox() }
    page("",::leave)
    val token = generation
    val id = entry.id
    val account=me.str("id")
    val cacheKey="history.$account.$id"
    current = id
    var targetMessage=messageTarget.ifBlank { prefs.getString("flag.$account.$id","").orEmpty() }
    messageTarget=""
    prefs.edit().remove("flag.$account.$id").apply()
    loadEmotes()
    lastOpened=id
    val connection=text(t("Reconnecting · messages will be queued","در حال اتصال مجدد · پیام‌ها در صف می‌مانند"),13,LILAC)
    fun showConnection() { connection.visibility=if(!connected || offline)View.VISIBLE else View.GONE }
    connectionChanged=::showConnection
    showConnection()

    val controls=row().apply {
        setBackgroundColor(SURFACE)
        setPadding(dp(2),dp(4),dp(2),dp(4))
        addView(icon(Mark.BACK,t("Back","بازگشت"),::leave))
    }
    val dm=data.rows("dms").firstOrNull { it.str("id")==id }
    val channel=data.rows("channels").firstOrNull { it.str("conversationId")==id }
    val writable=if(dm!=null)!dm.flag("blocked") && !dm.child("user").flag("deleted")
        else channel?.child("permissions")?.let { !it.has("write") || it.flag("write") }?:false
    if(dm!=null)controls.addView(Face(this,32).apply {
        bind(entry.title,dm.child("user").str("avatar"))
        setOnClickListener { profileCard(dm.child("user")) }
    },LinearLayout.LayoutParams(dp(32),dp(32)))
    add(controls,text(entry.title,18).apply {
        if(channel!=null) {
            text=channel.str("name")
            setCompoundDrawablesRelativeWithIntrinsicBounds(symbol(Mark.HASH,SUB,22),null,null,null)
            compoundDrawablePadding=dp(8)
        }
        if(dm!=null)setOnClickListener { profileCard(dm.child("user")) }
        setPadding(dp(8),0,dp(4),0)
        maxLines=1
        ellipsize=android.text.TextUtils.TruncateAt.END
    },true,0)
    if(data.flag("directCalls") && dm!=null && !me.flag("guest") && !dm.child("user").flag("guest")) {
        controls.addView(icon(Mark.CALL,t("Call","تماس")) { calls.dial(id) })
    }
    add(screen,controls,false,0)
    add(screen,connection,false,0)
    val messages = mutableListOf<Obj>()
    val byId=mutableMapOf<String,Obj>()
    val list = MessageList(this).apply {
        backToRooms=::leave
        isStackFromBottom=true
        divider=null
        setPadding(dp(9),dp(8),dp(9),dp(6))
        clipToPadding=false
    }
    add(screen,list,true)
    val typing=text("",13,MINT).apply { visibility=View.GONE;maxLines=1 }
    add(screen,typing,false,0)
    val activeTypers=mutableMapOf<String,Job>()
    fun showTyping() {
        typing.visibility=if(activeTypers.isEmpty())View.GONE else View.VISIBLE
        val names=activeTypers.keys.mapNotNull { uid ->
            data.rows("users").firstOrNull { it.str("id")==uid }?.str("displayName")
        }.take(3)
        typing.text=if(names.isEmpty())t("Typing…","در حال نوشتن…") else names.joinToString("، ")+
            t(if(names.size==1)" is typing…" else " are typing…"," در حال نوشتن…")
    }
    onTyping={ payload ->
        val uid=payload.str("userId")
        activeTypers.remove(uid)?.cancel()
        if(payload.flag("active") && uid!=account)activeTypers[uid]=scope.launch {
            delay(5500)
            activeTypers.remove(uid)
            showTyping()
        }
        showTyping()
    }
    var lastTyping=0L
    var idleTyping:Job?=null
    fun announce(active:Boolean) {
        val now=android.os.SystemClock.elapsedRealtime()
        if(!writable || offline || !connected || (active && lastTyping!=0L && now-lastTyping<2500L) || (!active && lastTyping==0L))return
        val wire=live?:return
        lastTyping=if(active)now else 0L
        scope.launch { runCatching { wire.ack("typing",obj("active" to active,"conversationId" to id)) } }
    }
    leaveChat={
        idleTyping?.cancel()
        activeTypers.values.forEach { it.cancel() }
        announce(false)
    }
    val hint=text("",14,LILAC).apply { visibility=View.GONE;maxLines=2;background=shape(PANEL) }
    add(screen,hint)
    val inputRow=row().apply { setPadding(0,dp(5),0,dp(5)) }
    val draft = "draft."+me.str("id")+"."+id
    val composeHint=t("Message ","پیام به ")+entry.title
    val suggestions=column()
    var mentionJob:Job?=null
    val field=input(composeHint,prefs.getString(draft,"").orEmpty()).apply {
        background=round(HIGHLIGHT,23)
        minHeight=dp(46)
        setSingleLine(false)
        maxLines=4
        doAfterTextChanged {
            if(generation!=token)return@doAfterTextChanged
            suggestions.removeAllViews()
            mentionJob?.cancel()
            val raw=it.toString()
            val query=Regex("(?:^|\\s)@([^\\s@]*)$").find(raw)?.groupValues?.get(1)
            if(channel!=null && query!=null)mentionJob=scope.launch {
                delay(180)
                val users=runCatching { request("/servers/"+channel.str("serverId")+"/members").rows("items") }.getOrNull() ?: return@launch
                if(generation!=token || text.toString()!=raw)return@launch
                for(user in users.map { row->row.child("user") }.filter { u->u.str("id")!=account && !u.flag("deleted") && u.str("kind")!="music" && (u.str("displayName")+" "+u.str("username")).contains(query,true) }.take(3)) {
                    add(suggestions,button(user.str("displayName")+" @"+user.str("username")) {
                        setText(raw.dropLast(query.length)+user.str("username")+" ");setSelection(length())
                    },false,0)
                }
            }
            prefs.edit().putString(draft,it.toString()).apply()
            val active=!it.isNullOrBlank()
            announce(active)
            idleTyping?.cancel()
            if(active)idleTyping=scope.launch { delay(4000);announce(false) }
        }
    }
    val saved=chatDraft(account,id)
    var reply=saved.str("replyId").ifBlank { null }
    val attachments=linkedMapOf<String,String>()
    for(file in saved.rows("files")) attachments[file.str("id")]=file.str("name")
    fun saveContext() {
        saveDraftContext(account,id,reply,attachments)
    }
    fun replyLabel() {
        hint.visibility=if(reply==null)View.GONE else View.VISIBLE
        hint.text=t("Reply","پاسخ")+" · "+saved.str("quote")+"   ×"
    }
    replyLabel()
    val filesLabel=text("",14,LILAC).apply { visibility=View.GONE }
    add(screen,suggestions,false,0)
    add(screen,filesLabel)
    fun showFiles() {
        saveContext()
        filesLabel.text=attachments.values.joinToString("   ")
        filesLabel.visibility=if(attachments.isEmpty()) View.GONE else View.VISIBLE
    }
    showFiles()
    fun received(key:String,name:String) {
        if(generation!=token || me.str("id")!=account)return
        if(attachments.size<4 || attachments.containsKey(key)) {
            attachments[key]=name
            showFiles()
            files.ackUpload(id,key)
        }
    }
    files.bindUploads(id,::received)
    filesLabel.setOnClickListener {
        choices(t("Remove attachment","حذف پیوست"),attachments.map { (key,name) ->
            name to { task { request("/attachments/$key",Obj(),"DELETE");attachments.remove(key);showFiles() } }
        })
    }
    fun attach(uri:android.net.Uri) {
        if(generation!=token || attachments.size>=4)return
        files.send(uri,id,::received)
    }
    var speech:Obj?=null
    val locale=if(fa)java.util.Locale.forLanguageTag("fa-IR") else java.util.Locale.US
    val timeFormat=DateFormat.getTimeInstance(DateFormat.SHORT,locale)
    val dateFormat=DateFormat.getDateInstance(DateFormat.MEDIUM,locale)
    val bidi=BidiFormatter.getInstance(fa)
    var lastPayload:Obj?=null
    fun patch(message:Obj,body:Obj) = task { request("/messages/"+message.str("id"),body,"PATCH");refreshChat?.invoke() }
    fun reactTo(m:Obj,emoji:String) {
        val removed=m.rows("reactions").firstOrNull { it.str("emoji")==emoji }?.getAsJsonArray("userIds")?.any { it.asString==account }==true
        patch(m,obj("emoji" to emoji,"removeReaction" to removed))
    }
    val adapter=object:BaseAdapter() {
        override fun getCount()=messages.size
        override fun getItem(position:Int)=messages[position]
        override fun getItemId(position:Int)=position.toLong()
        override fun getView(position:Int,old:View?,parent:ViewGroup):View {
            val item=getItem(position)
            val author=item.child("author")
            val mine=author.str("id")==me.str("id")
            val view=old as? LinearLayout ?: column().apply {
                val divider=row()
                fun rule()=divider.addView(View(this@chat).apply { setBackgroundColor(HIGHLIGHT) },
                    LinearLayout.LayoutParams(0,dp(1),1f))
                rule()
                divider.addView(text("",12,SUB).apply { gravity=Gravity.CENTER;textAlignment=View.TEXT_ALIGNMENT_CENTER })
                rule()
                addView(divider,LinearLayout.LayoutParams(-1,-2))
                val bubble=column().apply {
                    setPadding(dp(10),0,dp(3),dp(3))
                    fun line(size:Int,color:Int)=text("",size,color).apply {
                        setPadding(0,dp(1),0,dp(2))
                        maxWidth=(resources.displayMetrics.widthPixels*0.75f).toInt()
                    }
                    addView(line(15,INK).apply { setTypeface(null,android.graphics.Typeface.BOLD) })
                    addView(line(13,SUB).apply { maxLines=2;ellipsize=android.text.TextUtils.TruncateAt.END })
                    addView(line(if(prefs.getBoolean("largeChat",false))20 else 16,INK))
                    addView(line(14,MINT))
                    addView(line(11,SUB))
                }
                val message=row().apply {
                    gravity=Gravity.TOP
                    setPadding(dp(3),dp(6),dp(3),dp(5))
                    addView(Face(this@chat,38),LinearLayout.LayoutParams(dp(38),dp(38)))
                    addView(bubble,LinearLayout.LayoutParams(0,-2,1f))
                }
                addView(message,LinearLayout.LayoutParams(-1,-2))
            }
            val message=view.getChildAt(1) as LinearLayout
            val bubble=message.getChildAt(1) as LinearLayout
            val name=author.str("displayName").ifBlank { if(mine)t("You","شما") else entry.title }
            (message.getChildAt(0) as Face).bind(name,author.str("avatar"),border=author.str("profileFrame"))
            fun line(index:Int,value:String) {
                (bubble.getChildAt(index) as TextView).apply {
                    text=value
                    visibility=if(value.isBlank())View.GONE else View.VISIBLE
                }
            }
            val date=Date(item.str("createdAt").toLongOrNull()?:0L)
            val day=dateFormat.format(date)
            val previous=messages.getOrNull(position-1)?.str("createdAt")?.toLongOrNull()
            (view.getChildAt(0) as LinearLayout).apply {
                (getChildAt(1) as TextView).text=day
                visibility=if(previous==null || dateFormat.format(Date(previous))!=day)View.VISIBLE else View.GONE
            }
            val mention=item.rows("mentions").any { it.str("userId")==account }
            message.background=if(mention)round(0xff413927.toInt(),8) else null
            val stamp=timeFormat.format(date)
            val heading=android.text.SpannableStringBuilder(name)
            val start=heading.length
            heading.append(rankLabel(author)).append(calls.ping(author.str("id"))).append("   ").append(bidi.unicodeWrap(stamp))
            heading.setSpan(android.text.style.ForegroundColorSpan(SUB),start,heading.length,33)
            heading.setSpan(android.text.style.RelativeSizeSpan(.76f),start,heading.length,33)
            (bubble.getChildAt(0) as TextView).apply {
                text=heading
                setTextColor(if(mine)LILAC else INK)
            }
            val ref=item.str("replyTo")
            bubble.getChildAt(1).setOnClickListener {
                val pos=messages.indexOfFirst { it.str("id")==ref }
                if(pos>=0)list.setSelectionFromTop(pos,dp(45)) else {
                    targetMessage=ref
                    refreshChat?.invoke()
                }
            }
            val prior=messages.getOrNull(position-1)
            val group=prior!=null && previous!=null && date.time-previous in 0L..300000L &&
                dateFormat.format(Date(previous))==day && ref.isBlank() && !item.flag("deleted") && !prior.flag("deleted") &&
                author.str("id").isNotBlank() && prior.child("author").str("id")==author.str("id")
            message.getChildAt(0).apply {
                visibility=if(group)View.INVISIBLE else View.VISIBLE
                layoutParams=layoutParams.apply { height=if(group)0 else dp(38) }
            }
            message.setPadding(dp(3),if(group)0 else dp(9),dp(3),0)
            bubble.getChildAt(0).visibility=if(group)View.GONE else View.VISIBLE
            val original=byId[ref]
            val quote=if(original==null)t("Reply","پاسخ") else if(original.flag("deleted"))t("Deleted","حذف شده")
                else original.child("author").str("displayName")+"  ·  "+original.str("content").take(100)
            line(1,if(ref.isBlank() || item.flag("deleted"))"" else "↩  "+bidi.unicodeWrap(quote))
            val reactions=item.rows("reactions").joinToString("   ") {
                it.str("emoji")+" "+(it.get("userIds")?.takeIf { a -> a.isJsonArray }?.asJsonArray?.size()?:0)
            }
            val attachments=item.rows("attachments").joinToString("  ") { "📎 "+files.describe(it) }
            line(2,if(item.flag("deleted")) t("Deleted","حذف شده") else listOf(item.str("content"),attachments).filter { it.isNotBlank() }.joinToString("\n"))
            if(!item.flag("deleted")) {
                val content=bubble.getChildAt(2) as TextView
                content.text=highlightMentions(content.text,item,account)
                renderEmoji(content)
            }
            line(3,if(item.flag("deleted") || writable)"" else reactions)
            (bubble.getChildAt(3) as TextView).apply {
                background=round(HIGHLIGHT,9)
                setTextColor(INK)
                setPadding(dp(8),dp(3),dp(8),dp(3))
                layoutParams=LinearLayout.LayoutParams(-2,-2).apply { topMargin=dp(4) }
            }
            line(4,if(item.str("editedAt").isBlank() || item.flag("deleted"))"" else t("edited","ویرایش شده"))
            if(!item.flag("deleted"))renderEmoji(bubble.getChildAt(3) as TextView)
            while(bubble.childCount>5)bubble.removeViewAt(5)
            if(!item.flag("deleted") && writable && reactions.isNotBlank()) {
                val strip=HorizontalScrollView(this@chat)
                val group=row()
                for(r in item.rows("reactions")) {
                    val emoji=r.str("emoji")
                    val users=r.getAsJsonArray("userIds") ?: continue
                    add(group,text("$emoji  ${users.size()}",14,INK).apply {
                        background=round(if(users.any { it.asString==account })PRIMARY else HIGHLIGHT,12)
                        setPadding(dp(9),dp(7),dp(9),dp(7))
                        setOnClickListener { reactTo(item,emoji) }
                        renderEmoji(this)
                    },false,2)
                }
                strip.addView(group);bubble.addView(strip)
            }
            speechStatus[item.str("id")]?.let { bubble.addView(text("TTS · $it",13,MINT)) }
            if(!item.flag("deleted"))inviteCard(bubble,item.str("content"))
            if(!item.flag("deleted") && !prefs.getBoolean("dataSaver",false))for(file in item.rows("attachments").filter { it.flag("available") && it.image() }.take(4))inlinePicture(bubble,file)
            return view
        }
    }
    list.adapter=adapter
    var fetching=false
    var repeatLoad=false
    fun reload(older:Boolean=false,forceBottom:Boolean=false) {
        if (generation!=token) return
        if(fetching) { repeatLoad=true;return }
        fetching=true
        scope.launch {
            try {
                if(messages.isEmpty()) {
                    val local=runCatching { cached(cacheKey) }.getOrNull()
                    if(generation!=token)return@launch
                    if(local!=null) {
                        messages.addAll(local.rows("messages"))
                        messages.associateByTo(byId) { it.str("id") }
                        adapter.notifyDataSetChanged()
                        list.setSelection((messages.size-1).coerceAtLeast(0))
                    }
                }
                if(offline)return@launch
                val before=if(older && messages.isNotEmpty()) "?before="+messages.first().str("sequence") else ""
                val target=targetMessage
                val page=if(target.isBlank() || older)request("/conversations/$id/messages$before") else {
                    targetMessage=""
                    try { request("/conversations/$id/messages?around=$target") }
                    catch(e:Refused) { request("/conversations/$id/messages") }
                }
                if(generation!=token)return@launch
                val incoming=page.rows("messages")
                val bottom=forceBottom || messages.isEmpty() || list.lastVisiblePosition>=messages.lastIndex
                val index=list.firstVisiblePosition
                val offset=list.getChildAt(0)?.top ?: 0
                val combined=(if(older)incoming+messages else if(!page.flag("hasMore"))incoming else messages+incoming).associateBy { it.str("id") }.values.sortedBy { it.str("sequence").toLongOrNull()?:0L }
                val added=combined.size-messages.size
                messages.clear()
                messages.addAll(combined)
                byId.clear()
                messages.associateByTo(byId) { it.str("id") }
                adapter.notifyDataSetChanged()
                if(!older)runCatching { remember(cacheKey,obj("messages" to incoming.takeLast(80))) }
                if(generation!=token)return@launch
                val highlight=messages.indexOfFirst { it.str("id")==target }
                if(highlight>=0)list.setSelectionFromTop(highlight,dp(45))
                else if(older) list.setSelectionFromTop(index+added,offset)
                else if(bottom && messages.isNotEmpty()) {
                    list.setSelection(messages.lastIndex)
                    val seq=page.str("sequence").toLongOrNull() ?: 0L
                    if(seq>0 && hasWindowFocus() && DorhamNotificationService.appVisible) {
                        request("/conversations/$id/read",obj("sequence" to seq))
                        if(account==me.str("id")) {
                            val cursor=data.child("unread").child(id)
                            if(seq>(cursor.str("readSequence").toLongOrNull()?:0L))cursor.addProperty("readSequence",seq)
                            updateDock?.invoke()
                            refreshRail?.invoke()
                            refreshInbox?.invoke()
                        }
                    }
                }
            } catch(e:Exception) { if(generation==token) problem(e) }
            finally { fetching=false; if(repeatLoad) { repeatLoad=false;reload() } }
        }
    }
    emoteRefresh={ adapter.notifyDataSetChanged() }
    refreshChat={ reload() }

    fun respond(m:Obj) {
        if(!writable || m.flag("deleted"))return
        reply=m.str("id")
        prefs.edit().putString("quote.$account.$id",m.child("author").str("displayName")+" · "+m.str("content").take(70)).apply()
        saveContext()
        hint.visibility=View.VISIBLE
        hint.text=t("Replying to ","پاسخ به ")+m.child("author").str("displayName")+"   ·   "+m.str("content").take(70)
        hint.setCompoundDrawablesRelativeWithIntrinsicBounds(symbol(Mark.REPLY,LILAC,18),null,symbol(Mark.CLOSE,SUB,16),null)
        hint.compoundDrawablePadding=dp(8)
        field.requestFocus()
        field.post { if(generation==token)getSystemService(android.view.inputmethod.InputMethodManager::class.java).showSoftInput(field,0) }
    }
    if(writable)list.replyAt={ index -> messages.getOrNull(index)?.let { respond(it) } }
    fun options(m:Obj) {
        if(m.flag("deleted"))return
        val mid=m.str("id")
        val content=m.str("content")
        val actions=mutableListOf<Pair<String,()->Unit>>()
        actions+=t("Mark unread","علامت‌گذاری به‌عنوان خوانده‌نشده") to {
            prefs.edit().putString("flag.$account.$id",mid).apply();leave()
        }
        actions+=t("Profile","پروفایل") to { profileCard(m.child("author")) }
        if(content.isNotBlank())actions+=t("Copy","کپی") to { copy(content) }
        Regex("https?://[^\\s<>]+",RegexOption.IGNORE_CASE).findAll(content).take(6).forEach { match ->
            val link=android.net.Uri.parse(match.value.trimEnd('.',',','،',')'))
            if(link.host!=null && link.userInfo==null)actions+=(t("Open link · ","باز کردن پیوند · ")+link.host) to {
                if(!openChannelLink(link))confirm(link.toString()) {
                    try { startActivity(android.content.Intent(android.content.Intent.ACTION_VIEW,link).addCategory(android.content.Intent.CATEGORY_BROWSABLE)) }
                    catch(_:android.content.ActivityNotFoundException) { notice(t("No browser found","مرورگری پیدا نشد")) }
                }
            }
        }
        for(file in m.rows("attachments")) if(file.flag("available")) {
            if (file.str("name").substringAfterLast('.').lowercase() in listOf("jpg","jpeg","png","webp","gif")) {
                actions+=(t("View ","نمایش ")+file.str("name")) to { previewImage(file) }
            }
            if(files.saved(file))actions+=t("Open saved file","باز کردن فایل ذخیره‌شده") to { files.openSaved(file) }
            if(file.video())actions+=(t("Play ","پخش ")+file.str("name")) to { files.watch(file) }
            if(file.video() || file.image())actions+=(t("Save to gallery","ذخیره در گالری")+" · "+file.str("name")) to { files.gallery(file) }
            actions+=(t("Save ","ذخیره ")+file.str("name")) to { files.save(file) }
        }
        val react:(String)->Unit={ emoji -> reactTo(m,emoji) }
        if(writable)actions.add(0,t("Reply","پاسخ") to { respond(m) })
        actions+=t("Pin","سنجاق") to { task { request("/conversations/$id/pins/$mid",obj("pinned" to true),"PATCH");notice(t("Pinned","سنجاق شد")) } }
        if(m.child("author").str("id")==me.str("id")) {
            actions+=t("Edit","ویرایش") to { editMessage(id,mid,content) }
        }
        if(m.child("author").str("id")==me.str("id") || channel?.child("permissions")?.flag("moderate")==true) {
            actions+=t("Delete","حذف") to { confirm(t("Delete message?","حذف پیام؟")) { patch(m,obj("delete" to true)) } }
        }
        optionSheet(content.take(60),actions,react=if(writable)react else null)
    }
    list.setOnItemLongClickListener { _,_,i,_ -> options(messages[i]);true }
    list.setOnItemClickListener { _,_,i,_ -> options(messages[i]) }
    fun find(path:String):Unit = task {
        val result=request(path)
        val matches=result.rows("messages")
        val cursor=result.child("cursor")
        val extra=mutableListOf<Pair<String,()->Unit>>()
        if(cursor.has("before"))extra+=t("Search older messages","جستجوی پیام‌های قدیمی‌تر") to {
            find(path.substringBefore("&before=")+"&before="+cursor.str("before")+"&beforeId="+cursor.str("beforeId"))
        }
        if(matches.isEmpty() && extra.isEmpty()) notice(t("No results","نتیجه‌ای یافت نشد"))
        else choices(t("Messages","پیام‌ها"),extra+matches.map { item ->
            item.str("content").take(100) to {
                val pos=messages.indexOfFirst { it.str("id")==item.str("id") }
                fun jump() {
                    val destination=item.str("conversationId").ifBlank { id }
                    if(destination!=id) {
                        entries().firstOrNull { it.id==destination }?.let { messageTarget=item.str("id");chat(it) }
                    } else if(pos>=0)list.setSelection(pos)
                    else task {
                        val context=request("/conversations/$id/messages?around="+item.str("id")).rows("messages")
                        if(generation!=token)return@task
                        val box=column()
                        for(message in context)add(box,button(message.child("author").str("displayName")+"\n"+message.str("content"),
                            if(message.str("id")==item.str("id"))PRIMARY else PANEL) { activeDialog?.dismiss();options(message) })
                        val pane=ScrollView(this).apply { addView(box) }
                        activeDialog=android.app.AlertDialog.Builder(this@chat).setView(pane).setNegativeButton(android.R.string.cancel,null).show()
                        val target=context.indexOfFirst { it.str("id")==item.str("id") }
                        if(target>=0)pane.post { pane.scrollTo(0,box.getChildAt(target).top) }
                    }
                }
                if(path.endsWith("/pins"))choices(t("Pinned message","پیام سنجاق‌شده"),listOf(
                    t("Show message","نمایش پیام") to { jump() },
                    t("Unpin","برداشتن سنجاق") to { task {
                        request("/conversations/$id/pins/"+item.str("id"),obj("pinned" to false),"PATCH")
                        notice(t("Unpinned","سنجاق برداشته شد"))
                    } }
                )) else jump()
            }
        })
    }
    pendingEdit(id)?.let { pending ->
        add(screen,button(t("Resume message edit","ادامهٔ ویرایش پیام")) { editMessage(id,pending.str("editingId"),pending.str("editText")) },false,1)
    }
    controls.addView(icon(Mark.SEARCH,t("Search","جستجو")) {
        prompt(t("Search","جستجو")) { find("/messages/search?conversation=$id&q="+URLEncoder.encode(it,"UTF-8")) }
    })
    controls.addView(icon(Mark.MORE,t("Conversation options","گزینه‌های گفت‌وگو")) {
        val actions=mutableListOf<Pair<String,()->Unit>>()
        actions+=t("Notifications","اعلان‌ها") to { alertRules(id) }
        if(channel!=null)actions+=t("Search this server","جستجو در کل سرور") to {
            prompt(t("Search","جستجو")) { find("/messages/search?server="+channel.str("serverId")+"&q="+URLEncoder.encode(it,"UTF-8")) }
        }
        actions+=t("Message retention","مدت نگهداری پیام‌ها") to { retention() }
        actions+=t("Pins","سنجاق‌ها") to { find("/conversations/$id/pins") }
        actions+=t("Earlier messages","پیام‌های قبلی") to { reload(true) }
        if(dm!=null) {
            actions+=t("Profile","پروفایل") to { profileCard(dm.child("user")) }
            actions+=t("Close chat","بستن گفت‌وگو") to { confirm(t("Hide this chat?","گفت‌وگو پنهان شود؟")) { mutate("/dms/$id/close",Obj()) } }
        }
        choices(entry.title,actions)
    })
    hint.setOnClickListener { reply=null;saveContext();hint.visibility=View.GONE }
    add(inputRow,icon(Mark.PLUS,t("Message options","گزینه‌های پیام")) {
        val actions=mutableListOf<Pair<String,()->Unit>>()
        if(!me.flag("guest"))actions+=t("Attach file","پیوست فایل") to { files.chooseMany(4-attachments.size,::attach) }
        if(channel!=null)actions+=t("Mention someone","اشاره به کاربر") to { task {
            val members=request("/servers/"+channel.str("serverId")+"/members").rows("items")
                .map { it.child("user") }.filter { it.str("id")!=account && !it.flag("deleted") && it.str("kind")!="music" }
            if(generation==token)choices(t("Mention someone","اشاره به کاربر"),members.map { user ->
                (user.str("displayName")+"   @"+user.str("username")) to {
                    val start=field.selectionStart.coerceAtLeast(0)
                    val space=if(start>0 && !field.text[start-1].isWhitespace())" " else ""
                    field.text.replace(start,field.selectionEnd.coerceAtLeast(start),space+"@"+user.str("username")+" ")
                    field.requestFocus()
                }
            })
        } }
        if(channel!=null)actions+=(if(speech!=null)t("Disable speech","خاموش کردن خواندن") else t("Read aloud","خواندن پیام")) to {
            if(speech==null) {
                speech=calls.speechTarget()
                if(speech==null)notice(t("Join voice first","اول وارد یک کانال صوتی شو"))
            } else speech=null
            field.hint=if(speech!=null)t("Read aloud","خواندن پیام") else composeHint
        }
        choices(t("Message options","گزینه‌های پیام"),actions)
    }.apply { background=round(HIGHLIGHT) },false,2)
    val compose=row().apply {
        background=round(HIGHLIGHT,24)
        field.background=null
        field.setPaddingRelative(dp(13),dp(6),0,dp(6))
        add(this,field,true,0)
        addView(icon(Mark.SMILE,t("Emoji","شکلک")) {
            emojiPicker { emoji ->
                val start=field.selectionStart.coerceAtLeast(0)
                field.text.replace(start,field.selectionEnd.coerceAtLeast(start),emoji)
                field.setSelection(start+emoji.length)
            }
        })
    }
    add(inputRow,compose,true)
    add(inputRow,icon(Mark.SEND,t("Send","ارسال")) {
        if(files.uploading(id)) {
            notice(t("Finish the upload first","ابتدا آپلود را کامل کنید"));return@icon
        }
        val value=field.text.toString().trim()
        if(value.isNotEmpty() || attachments.isNotEmpty())task {
            val command=channel!=null && Regex("^/tts(?:\\s|$)",RegexOption.IGNORE_CASE).containsMatchIn(value)
            val content=if(command)value.drop(4).trim() else value
            if(content.isEmpty() && attachments.isEmpty())return@task
            val target=speech ?: if(command)calls.speechTarget() else null
            if((command || speech!=null) && (target==null || target!=calls.speechTarget())) {
                speech=null
                field.hint=composeHint
                notice(t("Voice room changed. Check the room and retry.","اتاق صوتی تغییر کرد. اتاق رو بررسی کن و دوباره بفرست."))
                return@task
            }
            val payload=obj("conversationId" to id,"content" to content,"tts" to false,"replyTo" to reply,"attachmentIds" to attachments.keys.toList())
            if(target!=null)payload.add("speech",target.deepCopy().apply { addProperty("sentAt",System.currentTimeMillis()) })
            val previous=lastPayload
            if(previous!=null && previous.deepCopy().apply { remove("requestId") }==payload) payload.addProperty("requestId",previous.str("requestId"))
            else payload.addProperty("requestId",uuid())
            lastPayload=payload
            if(offline || !connected) {
                withContext(Dispatchers.IO) { cache.enqueue("outbox.$account",payload) }
                notice(t("Queued for reconnect","در صف ارسال پس از اتصال"))
                flush()
            } else {
                try { request("/messages?sender=$account",payload) }
                catch(e:java.io.IOException) {
                    if(e is Refused)throw e
                    withContext(Dispatchers.IO) { cache.enqueue("outbox.$account",payload) }
                    notice(t("Saved to outbox","در صف ارسال ذخیره شد"))
                    scheduleRetry()
                }
            }
            val sent=payload.getAsJsonArray("attachmentIds").map { it.asString }.toSet()
            if(generation==token) {
                if(reply==payload.str("replyTo"))reply=null
                attachments.keys.removeAll(sent)
                showFiles()
            } else if(account==me.str("id")) {
                val active=chatDraft(account,id)
                saveDraftContext(account,id,active.str("replyId").takeIf { it.isNotBlank() && it!=payload.str("replyTo") },
                    active.rows("files").filterNot { it.str("id") in sent }.associate { it.str("id") to it.str("name") })
            }
            lastPayload=null
            if(generation==token && field.text.toString().trim()==value) {
                field.text.clear()
                if(reply==null)hint.visibility=View.GONE
                if(speech==null)field.hint=composeHint
            } else if(prefs.getString(draft,null)?.trim()==value)prefs.edit().remove(draft).apply()
            if(connected && generation==token)reload(forceBottom=true)
        }
    }.apply { background=round(PRIMARY) },false,2)
    if(writable)add(screen,inputRow)
    else add(screen,text(t("This conversation is read-only.","این گفت‌وگو فقط خواندنی است."),14,SUB))
    if(writable && !me.flag("guest"))files.shared?.let { uri ->
        files.shared=null
        confirm(t("Attach the shared photo?","عکس اشتراکی پیوست شود؟")) { attach(uri) }
    }
    reload()
}
