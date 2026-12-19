package com.dorham.chat

import android.widget.*
import androidx.core.widget.doAfterTextChanged
import android.view.View
import android.view.Gravity
import android.graphics.Typeface
import android.text.TextUtils

internal class InboxCell(private val host:MainActivity):LinearLayout(host) {
    private val title=host.text("",17).apply {
        setTypeface(null,Typeface.BOLD)
        setSingleLine()
        ellipsize=TextUtils.TruncateAt.END
        setPadding(0,0,0,host.dp(2))
    }
    private val subtitle=host.text("",13,SUB).apply {
        setSingleLine()
        ellipsize=TextUtils.TruncateAt.END
        setPadding(0,0,0,0)
    }
    private val counter=host.text("",12).apply {
        gravity=Gravity.CENTER
        minimumWidth=host.dp(26)
        setPadding(host.dp(7),host.dp(3),host.dp(7),host.dp(3))
        textAlignment=View.TEXT_ALIGNMENT_CENTER
        background=host.shape(ALERT)
    }
    private val badge=Face(host,42)
    private val frame=FrameLayout(host)
    private val time=host.text("",11,SUB).apply { setPadding(0,0,0,host.dp(4)) }
    init {
        orientation=HORIZONTAL
        gravity=Gravity.CENTER_VERTICAL
        setPadding(host.dp(16),host.dp(11),host.dp(16),host.dp(11))
        frame.addView(badge,FrameLayout.LayoutParams(host.dp(42),host.dp(42),Gravity.CENTER))
        addView(frame,LayoutParams(host.dp(44),host.dp(44)))
        addView(host.column().apply { addView(title);addView(subtitle) },LayoutParams(0,-2,1f).apply {
            marginStart=host.dp(13)
            marginEnd=host.dp(8)
        })
        addView(host.column().apply { gravity=Gravity.END;addView(time);addView(counter,LayoutParams(-2,-2)) })
    }
    fun bind(item:InboxEntry,picture:String,pinned:Boolean,dm:Obj?) {
        val name=item.title.trim()
        badge.bind(name.removePrefix("# "),picture)
        if(frame.childCount>1)frame.removeViewAt(1)
        if(dm!=null)frame.addView(host.statusDot(host.statusOf(dm.child("user")),16,CANVAS),
            FrameLayout.LayoutParams(host.dp(16),host.dp(16),Gravity.BOTTOM or Gravity.END))
        val last=dm?.str("lastMessageAt")?.toLongOrNull()?:0L
        time.visibility=if(last>0)View.VISIBLE else View.GONE
        if(last>0) {
            val minutes=((System.currentTimeMillis()-last)/60000).coerceAtLeast(0)
            time.text=when {
                minutes<1 -> host.t("now","الان")
                minutes<60 -> host.t("${minutes}m","$minutes د")
                minutes<1440 -> host.t("${minutes/60}h","${minutes/60} س")
                else -> host.t("${minutes/1440}d","${minutes/1440} روز")
            }
        }
        title.text=name
        title.setTextColor(if(item.unread)INK else 0xffd5d6e2.toInt())
        val note=dm?.child("user")?.str("bio").orEmpty().ifBlank { item.subtitle }
        subtitle.text=if(pinned)"★  "+note else note
        subtitle.setTextColor(if(pinned)LILAC else SUB)
        val cursor=host.data.child("unread").child(item.id)
        val delta=(cursor.str("sequence").toLongOrNull()?:0)-(cursor.str("readSequence").toLongOrNull()?:0)
        counter.text=if(delta>99)"99+" else delta.toString()
        counter.visibility=if(item.unread)View.VISIBLE else View.GONE
        counter.contentDescription=counter.text.toString()+" "+host.t("unread","خوانده‌نشده")
    }
}

internal fun MainActivity.entries():List<InboxEntry> {
    val servers = data.rows("servers").associate { it.str("id") to it.str("name") }
    fun unread(id:String):Boolean {
        if(prefs.contains("flag."+me.str("id")+"."+id))return true
        val record = data.child("unread").child(id)
        return (record.str("sequence").toLongOrNull() ?: 0) > (record.str("readSequence").toLongOrNull() ?: 0)
    }
    val dms = data.rows("dms").sortedByDescending { it.str("lastMessageAt").toLongOrNull()?:0L }.map {
        val id=it.str("id")
        val user=it.child("user")
        InboxEntry(id,user.str("displayName"),"@"+user.str("username"),unread(id))
    }
    return dms + data.rows("channels").mapNotNull {
        val id = it.str("conversationId")
        val server = servers[it.str("serverId")] ?: return@mapNotNull null
        if(id.isBlank() || it.str("kind") !in listOf("text","voice") || !it.child("permissions").flag("view")) null
        else InboxEntry(id,(if(it.str("kind")=="voice")"♫ " else "# ")+it.str("name"),server,unread(id))
    }
}

internal fun MainActivity.home() {
    val server=data.rows("servers").firstOrNull { it.str("id")==selectedServer }
    if(server!=null && !unreadOnly) { serverPage(server);return }
    if(!unreadOnly)selectedServer=""
    val box=workspace(null)
    val heading=row()
    add(heading,text(if(unreadOnly)t("Notifications","اعلان‌ها") else t("Messages","پیام‌ها"),22),true,0)
    heading.addView(icon(Mark.SEARCH,t("Quick switcher","دسترسی سریع")) { quickSwitch() })
    if(!unreadOnly)heading.addView(icon(Mark.INVITE,t("People","افراد")) { people() })
    heading.addView(icon(Mark.MORE,t("Options","گزینه‌ها")) {
        choices(t("Messages","پیام‌ها"),listOf(
            t("Refresh","تازه‌سازی") to { refresh() },
            t("Outbox","صف ارسال") to { outbox() },
            t("Add server","افزودن سرور") to { servers() },
            t("Move call here","انتقال تماس به این دستگاه") to { calls.transferHere() },
            t("Transfers","انتقال فایل‌ها") to { files.queue() }
        ))
    })
    add(box,heading,false,2)
    if(!unreadOnly) {
        val notes=column()
        add(box,notes,false,0)
        announcements=notes
        showAnnouncements(notes)
    }
    if(unreadOnly) {
        val tabs=row()
        for((kind,label) in listOf("mentions" to t("Mentions","اشاره‌ها"),"replies" to t("Replies","پاسخ‌ها"),"dm" to t("DM","خصوصی")))
            add(tabs,button(label) { catchUp(kind,label) }.apply { setPadding(0,0,0,0);textSize=13f },true)
        add(box,tabs)
    }
    val search = input(t("Search conversations","جستجوی گفت‌وگوها")).apply {
        background=round(RAIL)
        minHeight=dp(42)
        textSize=14f
        setCompoundDrawablesRelativeWithIntrinsicBounds(symbol(Mark.SEARCH,SUB,18),null,null,null)
        compoundDrawablePadding=dp(8)
    }
    add(box,search,false,9)
    val active=column()
    add(box,active,false,0)
    val label=text(if(unreadOnly)t("Unread conversations","گفت‌وگوهای خوانده‌نشده") else t("Direct messages","پیام‌های خصوصی"),13,SUB).apply {
        setTypeface(null,Typeface.BOLD)
    }
    add(box,label,false,0)
    val pinKey="inboxStars."+me.str("id")
    val starred=prefs.getStringSet(pinKey,emptySet()).orEmpty().toMutableSet()
    var chats=entries()
    var index = InboxIndex(chats)
    var results = emptyList<InboxEntry>()
    var direct=data.rows("dms").associateBy { it.str("id") }
    val pictures=mutableMapOf<String,String>()
    fun refreshPictures() {
        direct=data.rows("dms").associateBy { it.str("id") }
        pictures.clear()
        val servers=data.rows("servers").associate { it.str("id") to it.str("icon") }
        for(dm in data.rows("dms"))pictures[dm.str("id")]=dm.child("user").str("avatar")
        for(room in data.rows("channels"))pictures[room.str("conversationId")]=servers[room.str("serverId")].orEmpty()
    }
    refreshPictures()
    val list = ListView(this).apply { divider=null;isVerticalScrollBarEnabled=false }
    val empty = text(t("No chats yet. Start a message or join a server.","گفت‌وگویی پیدا نشد. پیام بدهید یا وارد سرور شوید."),16,SUB)
    val adapter = object:BaseAdapter() {
        override fun getCount() = results.size
        override fun getItem(position:Int) = results[position]
        override fun getItemId(position:Int) = position.toLong()
        override fun getView(position:Int,reuse:android.view.View?,parent:android.view.ViewGroup):android.view.View {
            val item = getItem(position)
            val view = reuse as? InboxCell ?: InboxCell(this@home)
            view.bind(item,pictures[item.id].orEmpty(),item.id in starred,direct[item.id])
            return view
        }
    }
    list.adapter=adapter
    list.emptyView=empty
    list.setOnItemClickListener { _,_,index,_ -> chat(results[index]) }
    fun filter() {
        val dms=direct.keys
        active.visibility=if(!unreadOnly && search.text.isBlank())View.VISIBLE else View.GONE
        if(!unreadOnly)label.text=if(search.text.isNotBlank())t("Results","نتایج") else if(dms.isEmpty() || files.shared!=null)t("Conversations","گفت‌وگوها") else t("Direct messages","پیام‌های خصوصی")
        results=index.search(search.text.toString(),unreadOnly).filter {
            unreadOnly || files.shared!=null || search.text.isNotBlank() || dms.isEmpty() || it.id in dms || it.id in starred
        }.sortedByDescending { it.id in starred }
        empty.text=when {
            search.text.isNotBlank() -> t("No conversations match this search.","گفت‌وگویی با این عبارت پیدا نشد.")
            unreadOnly -> t("You're all caught up.","همهٔ پیام‌ها رو خوندی.")
            else -> t("Start a conversation or join a server.","گفت‌وگویی شروع کن یا وارد یک سرور شو.")
        }
        adapter.notifyDataSetChanged()
    }
    list.setOnItemLongClickListener { _,_,position,_ ->
        val item=results[position]
        val pinned=item.id in starred
        choices(item.title,listOf(
            (if(pinned)t("Remove from favorites","حذف از علاقه‌مندی‌ها") else t("Add to favorites","افزودن به علاقه‌مندی‌ها")) to {
                if(pinned)starred.remove(item.id) else starred.add(item.id)
                prefs.edit().putStringSet(pinKey,starred.toSet()).apply()
                filter()
            },
            t("Open","باز کردن") to { chat(item) }
        ))
        true
    }
    fun activity() { if(!unreadOnly)activeRooms(active) }
    activity()
    voiceDirectoryChanged=::activity
    presenceChanged={ adapter.notifyDataSetChanged();activity() }
    refreshInbox={ chats=entries();index=InboxIndex(chats);refreshPictures();activity();filter() }
    search.doAfterTextChanged { filter() }
    filter()
    val content=FrameLayout(this)
    content.addView(list)
    content.addView(empty)
    if(!unreadOnly)content.addView(icon(Mark.EDIT,t("New","جدید")) { people() }.apply {
        background=round(PRIMARY)
        elevation=dp(4).toFloat()
    },FrameLayout.LayoutParams(dp(54),dp(54),Gravity.BOTTOM or Gravity.END).apply {
        marginEnd=dp(16);bottomMargin=dp(16)
    })
    list.setPadding(0,0,0,dp(78))
    add(box,content,true,0)
}

internal fun MainActivity.outbox() = task {
    val key="outbox."+me.str("id")
    val items=cached(key)?.rows("messages").orEmpty()
    page(t("Outbox","صف ارسال")) { home() }
    val box=body()
    if(items.isEmpty())add(box,text(t("No pending messages","پیامی در صف نیست")))
    else add(box,button(t("Retry","تلاش مجدد")) { if(offline)resumeSession() else { flush();home() } })
    for(item in items) {
        val label=entries().find { it.id==item.str("conversationId") }?.title.orEmpty()
        if(item.flag("review"))add(box,text(t("Recovered · confirm to send","بازیابی شده · ارسال با تأیید شما"),14,LILAC))
        add(box,button(label+" · "+item.str("content").ifBlank { "📎" }) {
            val actions=mutableListOf<Pair<String,()->Unit>>()
            if(item.flag("review"))actions+=t("Send recovered message","ارسال پیام بازیابی‌شده") to {
                confirm(label+" · "+item.str("content")) {
                    task {
                        val payload=item.deepCopy().apply { remove("review") }
                        request("/messages?sender="+me.str("id"),payload)
                        kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { cache.remove(key,item.str("requestId")) }
                        home()
                    }
                }
            }
            actions+=t("Remove from queue","حذف از صف") to {
                confirm(t("Remove from queue?","از صف حذف شود؟")) { task {
                    kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { cache.remove(key,item.str("requestId")) }
                    home()
                } }
            }
            choices(label,actions)
        })
    }
}

internal fun MainActivity.people() {
    page(t("People","افراد")) { home() }
    val field=input(t("Name or username","نام یا نام کاربری"))
    add(screen,field)
    val box=body()
    fun show() {
        box.removeAllViews()
        val blocked = data.rows("blockedUsers").map { it.str("id") }.toSet()
        val users=(data.rows("users")+data.rows("blockedUsers")).distinctBy { it.str("id") }
        users.filter { it.str("id")!=me.str("id") && !it.flag("deleted") && it.str("kind")!="music" }.forEach { user ->
            val id=user.str("id")
            val title=user.str("displayName")+"   @"+user.str("username")
            if(title.contains(field.text.toString(),true)) add(box,button(title) {
                choices(title,listOf(
                    t("Profile","پروفایل") to { profileCard(user) },
                    t("Message","پیام") to { task {
                        pendingConversation=request("/dms",obj("userId" to id)).str("id")
                        loadHome()
                    } },
                    (if(id in blocked)t("Unblock","رفع مسدودی") else t("Block","مسدود کردن")) to {
                        mutate("/users/$id/block",obj("blocked" to (id !in blocked)))
                    }
                ))
            })
        }
    }
    field.doAfterTextChanged { show() }
    show()
}

internal fun MainActivity.servers() {
    page(t("Add server","افزودن سرور")) { home() }
    val box=body()
    add(box,button(t("Create a server","ساخت سرور"),PRIMARY) {
        prompt(t("Server name","نام سرور")) { mutate("/servers",obj("name" to it)) }
    })
    add(box,button(t("Join with invite","عضویت با دعوت‌نامه")) {
        prompt(t("Invite link or code","پیوند یا کد دعوت")) { acceptInvite(it.substringAfterLast("invite=").substringBefore("&")) }
    })
    add(box,button(t("Discover channels","جستجوی کانال‌ها")) {
        prompt(t("Channel name","نام کانال")) { query -> task {
            val results=request("/discovery/channels?q="+java.net.URLEncoder.encode(query,"UTF-8")).rows("items")
            if(results.isEmpty())notice(t("No channels found","کانالی پیدا نشد"))
            else choices(t("Join","عضویت"),results.map { item ->
                (item.str("serverName")+" · "+item.str("name")) to {
                    mutate("/discovery/channels/join",obj("publicId" to item.str("publicId")))
                }
            })
        } }
    })

}

internal fun MainActivity.serverPage(server:Obj) {
    val id=server.str("id")
    selectedServer=id
    unreadOnly=false
    val box=workspace(server)
    val heading=row()
    add(heading,text(server.str("name"),20).apply {
        setCompoundDrawablesRelativeWithIntrinsicBounds(null,null,symbol(Mark.DOWN,INK,18),null)
        compoundDrawablePadding=dp(4)
        maxLines=1
        ellipsize=TextUtils.TruncateAt.END
    },true,0)
    if(server.str("ownerId")==me.str("id") || server.child("permissions").flag("createInvites") || server.flag("allowMemberInvites"))
        heading.addView(icon(Mark.INVITE,t("Create invitation","ساخت دعوت‌نامه")) { inviteTo(server) })
    heading.addView(icon(Mark.MORE,t("Server options","گزینه‌های سرور")) { serverOptions(server) })
    heading.setOnClickListener { serverOptions(server) }
    add(box,heading,false,3)
    val actions=row()
    add(actions,text(t("Search channels","جستجوی کانال‌ها"),14,SUB).apply {
        background=round(RAIL)
        minHeight=dp(42)
        gravity=Gravity.CENTER_VERTICAL
        setOnClickListener {
            prompt(t("Find channel","پیدا کردن کانال")) { query ->
                val matches=channelsFor(id).filter { it.str("name").contains(query,true) }
                if(matches.isEmpty())notice(t("No channels found","کانالی پیدا نشد"))
                else choices(t("Channels","کانال‌ها"),matches.map { c ->
                    c.str("name") to { openRoom(c) }
                })
            }
        }
        setCompoundDrawablesRelativeWithIntrinsicBounds(symbol(Mark.SEARCH,SUB,17),null,null,null)
        compoundDrawablePadding=dp(6)
    },true,0)
    actions.addView(icon(Mark.PEOPLE,t("Members","اعضا")) { members(server) })
    add(box,actions,false,8)
    val channels=column()
    add(box,ScrollView(this).apply { addView(channels) },true,0)
    fun render() {
        channels.removeAllViews()
        val items=channelsFor(id)
        val categories=data.rows("categories").associate { it.str("id") to it.str("name") }
        val byId=entries().associateBy { it.id }
        val rooms=data.rows("voicePresence").associateBy { it.str("channelId") }
        if(items.isEmpty())add(channels,text(t("No visible channels","کانالی برای نمایش نیست"),15,SUB))
        for((category,group) in items.groupBy { it.str("categoryId") }) {
            val label=categories[category]?:t("Channels","کانال‌ها")
            val key="collapsed."+me.str("id")+"."+id+"."+category
            val collapsed=prefs.getBoolean(key,false)
            val section=text(label,13,SUB).apply {
                setTypeface(null,Typeface.BOLD)
                setCompoundDrawablesRelativeWithIntrinsicBounds(symbol(if(collapsed)Mark.NEXT else Mark.DOWN,SUB,16),null,null,null)
                compoundDrawablePadding=dp(4)
                minHeight=dp(40)
                gravity=Gravity.CENTER_VERTICAL
                setOnClickListener { prefs.edit().putBoolean(key,!collapsed).apply();render() }
            }
            add(channels,section,false,0)
            for(c in group) {
                val voice=c.str("kind")=="voice"
                val entry=byId[c.str("conversationId")]
                val active=entry?.unread==true
                if(collapsed && !active)continue
                val recent=entry!=null && entry.id==lastOpened
                val color=if(active || recent)INK else SUB
                val room=rooms[c.str("id")]
                val members=if(offline)emptyList() else room?.rows("members").orEmpty()
                val line=row().apply {
                    background=android.graphics.drawable.RippleDrawable(android.content.res.ColorStateList.valueOf(HIGHLIGHT),if(recent)round(HIGHLIGHT,10) else null,round(INK,10))
                    minimumHeight=dp(42)
                    contentDescription=(if(voice)t("Voice","صدا")+" " else "# ")+c.str("name")
                    setOnClickListener { openRoom(c) }
                    setOnLongClickListener {
                        copy("$BASE/?server=$id&channel="+c.str("id"));true
                    }
                }
                line.addView(View(this).apply { background=round(if(active)INK else 0) },LinearLayout.LayoutParams(dp(4),dp(10)))
                add(line,text(c.str("name"),16,color).apply {
                    setTypeface(null,if(active)Typeface.BOLD else Typeface.NORMAL)
                    setPadding(dp(9),dp(4),dp(6),dp(4))
                    setCompoundDrawablesRelativeWithIntrinsicBounds(symbol(if(voice)Mark.SOUND else Mark.HASH,color),null,null,null)
                    compoundDrawablePadding=dp(10)
                    maxLines=1;ellipsize=TextUtils.TruncateAt.END
                },true,0)
                if(voice && entry!=null)line.addView(icon(Mark.CHAT,t("Voice chat","گفت‌وگوی صوتی")) { chat(entry) })
                if(members.isNotEmpty())line.addView(text(if((room?.str("shares")?.toIntOrNull()?:0)>0)t("Live","زنده") else members.size.toString(),13,MINT))
                add(channels,line,false,2)
                for(member in members) {
                    val user=member.child("user")
                    val name=user.str("displayName")
                    val participant=row().apply { setPaddingRelative(dp(44),dp(4),dp(6),dp(4)) }
                    participant.addView(Face(this,24).apply { bind(name,user.str("avatar")) },LinearLayout.LayoutParams(dp(24),dp(24)))
                    val suffix=when {
                        member.flag("deafened") || member.flag("serverDeafened") -> " 🔇"
                        member.flag("muted") || member.flag("serverMuted") -> t(" (muted)"," (بی‌صدا)")
                        else -> ""
                    }
                    add(participant,text(name+rankLabel(user)+suffix,14,SUB).apply { setPadding(dp(8),0,dp(8),0) },true,0)
                    val ping=text("",12,SUB)
                    calls.bindPing(ping,user.str("id"))
                    add(participant,ping,false,0)
                    add(channels,participant,false,0)
                }
            }
        }
    }
    var directory=data.get("voicePresence")
    voiceDirectoryChanged={
        val next=data.get("voicePresence")
        if(next!=directory){directory=next;render()}
    }
    refreshInbox={ if(data.rows("servers").none { it.str("id")==id })home() else render() }
    render()
}

private fun MainActivity.channelsFor(id:String)=data.rows("channels").filter { it.str("serverId")==id && it.child("permissions").flag("view") }

private fun MainActivity.openRoom(c:Obj) {
    if(c.str("kind")=="voice")voicePreview(c)
    else entries().firstOrNull { it.id==c.str("conversationId") }?.let { chat(it) }
}

private fun MainActivity.members(server:Obj) {
    val id=server.str("id")
    task {
        val users=request("/servers/$id/members").rows("items")
        choices(t("Members","اعضا"),users.map { member ->
            member.child("user").str("displayName")+rankLabel(member.child("user"))+calls.ping(member.child("user").str("id")) to { memberOptions(server,member) }
        })
    }
}

private fun MainActivity.serverOptions(server:Obj) {
    val id=server.str("id")
    val options=mutableListOf<Pair<String,()->Unit>>()
    fun option(label:String,action:()->Unit) { options.add(label to action) }
    option(t("Server notifications","اعلان‌های سرور")) { alertRules(id,true) }
    option(t("Members","اعضا")) { members(server) }
    option(t("Refresh","تازه‌سازی")) { refresh() }
    val owner=server.str("ownerId")==me.str("id")
    val perms=server.child("permissions")
    if(owner || perms.flag("manageChannels") || perms.flag("manageMembers")) {
        option(t("Manage server","مدیریت سرور")) { manageServer(server) }
    }
    if(owner || perms.flag("manageChannels")) {
        for(kind in listOf("text","voice","category")) {
            val label=when(kind) {
                "text" -> t("New text channel","کانال متنی جدید")
                "voice" -> t("New voice channel","کانال صوتی جدید")
                else -> t("New category","دسته جدید")
            }
            option(label) { prompt(label) { name ->
                if(kind=="category") mutate("/servers/$id/categories",obj("name" to name))
                else selectCategory(id) { category ->
                    val params=obj("name" to name,"kind" to kind)
                    if(category.isNotEmpty())params.addProperty("categoryId",category)
                    mutate("/servers/$id/channels",params)
                }
            } }
        }
    }
    if(owner || perms.flag("createInvites") || server.flag("allowMemberInvites")) {
        option(t("Create invitation","ساخت دعوت‌نامه")) { inviteTo(server) }
    }
    if(!owner) option(t("Leave server","خروج از سرور")) {
        confirm(t("Leave this server?","از این سرور خارج شوید؟")) { mutate("/servers/$id/leave",Obj()) }
    }
    optionSheet(server.str("name"),options,server=server)
}

private fun MainActivity.inviteTo(server:Obj) {
    val id=server.str("id")
    val channels=data.rows("channels").filter { it.str("serverId")==id }
    val title=t("Invitation destination","مقصد دعوت")
    choices(title,(listOf(Obj())+channels).map { c ->
        c.str("name").ifBlank { t("Default","پیش‌فرض") } to {
            choices(t("Duration","اعتبار"),listOf(24,168).map { hours ->
                "$hours h" to {
                    prompt(t("Maximum joins","حداکثر استفاده"),"10") { count ->
                        val uses=count.toIntOrNull()
                        if(uses==null || uses !in 1..100)notice("1–100")
                        else task {
                            val args=obj("hours" to hours,"uses" to uses)
                            if(c.has("id"))args.addProperty("channelId",c.str("id"))
                            val invite=request("/servers/$id/invites",args)
                            val code=invite.str("code").ifEmpty { invite.child("invite").str("code") }
                            if(code.isNotEmpty())copy("$BASE/?invite=$code")
                        }
                    }
                }
            })
        }
    })
}
