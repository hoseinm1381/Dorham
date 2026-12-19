package com.dorham.chat

import android.app.Dialog
import android.graphics.*
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.Drawable
import android.view.*
import android.widget.*
import androidx.core.graphics.PathParser

internal val quickEmoji=listOf("👍","❤️","😂","👀","🎉","✅")
internal var CANVAS=0xff1c1d23.toInt()
internal var RAIL=0xff121318.toInt()
internal var SURFACE=0xff25262e.toInt()
internal var HIGHLIGHT=0xff363844.toInt()
internal val ALERT=0xffec4656.toInt()

internal enum class Mark(val path:String) {
    CLOSE("M6 6L18 18 M6 18L18 6"),
    HOME("M3 11L12 3L21 11V21H15V14H9V21H3Z"),
    SMILE("M22 12A10 10 0 1 1 2 12A10 10 0 1 1 22 12Z M8 10V9 M16 10V9 M8 14Q12 19 16 14"),
    CONFIG("M3 6H13 M17 6H21 M3 12H7 M11 12H21 M3 18H13 M17 18H21 M13 4V8H17V4Z M7 10V14H11V10Z M13 16V20H17V16Z"),
    REPLY("M10 5L3 12L10 19V15Q17 14 21 20Q21 9 10 9Z"),
    INVITE("M2 20V18Q2 14 9 14Q16 14 16 18V20 M13 7A4 4 0 1 1 5 7A4 4 0 1 1 13 7 M16 10H22 M19 7V13"),
    MIC("M9 5A3 3 0 1 1 15 5V11A3 3 0 0 1 9 11Z M5 10V11A7 7 0 0 0 19 11V10 M12 18V22 M9 22H15"),
    MUTED("M3 3L21 21 M10 3Q15 1 15 6V10 M9 9V11Q9 15 13 14 M5 10V11Q5 20 16 17 M19 10V12 M12 18V22"),
    END("M2 15Q2 9 12 9Q22 9 22 15V17H16V14Q12 12 8 14V17H2Z"),
    CHAT("M5 4H19Q21 4 21 6V16Q21 18 19 18H10L4 22V18Q2 18 2 16V7Q2 4 5 4Z M7 9H16 M7 13H13"),
    PERSON("M5 21V19Q5 15 12 15Q19 15 19 19V21 M16 7A4 4 0 1 1 8 7A4 4 0 1 1 16 7Z"),
    PEOPLE("M2 20V18Q2 14 9 14Q16 14 16 18V20 M12.5 7A3.5 3.5 0 1 1 5.5 7A3.5 3.5 0 1 1 12.5 7 M16 4Q22 7 16 10 M18 14Q22 15 22 20"),
    PLUS("M5 12H19 M12 5V19"),
    MORE("M5 12h.6 M12 12h.6 M19 12h.6"),
    SEARCH("M17 10A7 7 0 1 1 3 10A7 7 0 1 1 17 10 M15 15L21 21"),
    HASH("M10 3L6 21 M18 3L14 21 M4 8H21 M3 16H20"),
    SOUND("M3 9H7L12 5V19L7 15H3Z M16 9Q19 12 16 15 M19 6Q25 12 19 18"),
    DOWN("M6 9L12 15L18 9"),
    NEXT("M9 5L16 12L9 19"),
    BACK("M20 12H4 M11 5L4 12L11 19"),
    BELL("M4 17H20L18 14V9A6 6 0 0 0 6 9V14Z M10 21H14 M12 2V3"),
    SEND("M3 3L22 12L3 21L6 12Z M6 12H14"),
    CALL("M4 3H8L10 8L7 10Q9 15 14 17L16 14L21 16V20Q21 22 17 21Q6 18 3 7Q2 3 4 3Z"),
    PIN("M9 3H20L18 5L14 10L15 15L9 14L4 9L9 8L12 4 M10 14L3 21"),
    INBOX("M3 14L6 5H18L21 14V20H3Z M3 14H9Q12 20 15 14H21"),
    EDIT("M4 16L16 4L20 8L8 20L3 21Z M13 7L17 11")
}

internal fun MainActivity.symbol(mark:Mark,color:Int=SUB,size:Int=22):Drawable {
    val line=PathParser.createPathFromPathData(mark.path)!!
    val mirrored=fa && mark in listOf(Mark.NEXT,Mark.BACK,Mark.SEND,Mark.REPLY)
    val pixels=dp(size)
    val pen=Paint(Paint.ANTI_ALIAS_FLAG).apply {
        this.color=color
        strokeCap=Paint.Cap.ROUND
        strokeJoin=Paint.Join.ROUND
        strokeWidth=if(mark==Mark.MORE)3.5f else 2f
        style=Paint.Style.STROKE
    }
    return object:Drawable() {
        override fun draw(canvas:Canvas) {
            canvas.save()
            canvas.translate(bounds.left.toFloat(),bounds.top.toFloat())
            canvas.scale(bounds.width()/24f,bounds.height()/24f)
            if(mirrored){ canvas.translate(24f,0f);canvas.scale(-1f,1f) }
            canvas.drawPath(line,pen)
            canvas.restore()
        }
        override fun getIntrinsicWidth()=pixels
        override fun getIntrinsicHeight()=pixels
        override fun setAlpha(alpha:Int){pen.alpha=alpha;invalidateSelf()}
        override fun setColorFilter(filter:ColorFilter?){pen.colorFilter=filter;invalidateSelf()}
        override fun getOpacity()=PixelFormat.TRANSLUCENT
    }
}

internal fun MainActivity.icon(mark:Mark,label:String,action:()->Unit)=ImageButton(this).apply {
    contentDescription=label
    setImageDrawable(symbol(mark,INK))
    background=android.graphics.drawable.RippleDrawable(android.content.res.ColorStateList.valueOf(0x33ffffff),null,shape(INK))
    minimumWidth=dp(48)
    minimumHeight=dp(48)
    setPadding(0,0,0,0)
    setOnClickListener { action() }
}

internal fun MainActivity.round(fill:Int,radius:Int=40)=shape(fill).apply { cornerRadius=dp(radius).toFloat() }

internal class Face(private val host:MainActivity,size:Int):FrameLayout(host) {
    private val picture=ImageView(host).apply { scaleType=ImageView.ScaleType.CENTER_CROP }
    private val letter=host.text("",size/2).apply {
        textAlignment=TEXT_ALIGNMENT_CENTER
        gravity=Gravity.CENTER
        includeFontPadding=false
        setPadding(0,0,0,0)
        setSingleLine()
        setTypeface(null,Typeface.BOLD)
        setAutoSizeTextTypeUniformWithConfiguration(9,size/2,1,android.util.TypedValue.COMPLEX_UNIT_DIP)
    }
    private val frame=ImageView(host)
    init {
        clipToOutline=true
        addView(letter,LayoutParams(-1,-1))
        addView(picture,LayoutParams(-1,-1))
        addView(frame,LayoutParams(-1,-1))
    }
    fun bind(name:String,path:String,selected:Boolean=false,border:String="") {
        val colors=intArrayOf(0xff6558cf.toInt(),0xff25786e.toInt(),0xff9f4772.toInt(),0xff3d64ae.toInt(),0xffa04934.toInt())
        background=host.round(colors[Math.floorMod(name.hashCode(),colors.size)],if(selected)15 else 80)
        letter.text=name.trim().takeIf { it.isNotEmpty() }?.let {
            it.substring(0,it.offsetByCodePoints(0,1)).uppercase()
        }?:"?"
        host.bindPicture(picture,path)
        host.bindPicture(frame,border)
    }
}

internal fun MainActivity.optionSheet(title:String,items:List<Pair<String,()->Unit>>,server:Obj?=null,react:((String)->Unit)?=null) {
    val dialog=Dialog(this)
    dialog.requestWindowFeature(Window.FEATURE_NO_TITLE)
    val container=column().apply {
        layoutDirection=screen.layoutDirection
        background=round(SURFACE,24)
        setPadding(dp(12),dp(10),dp(12),dp(18))
    }
    container.addView(View(this).apply { background=round(SUB) },LinearLayout.LayoutParams(dp(38),dp(4)).apply {
        gravity=Gravity.CENTER_HORIZONTAL
        bottomMargin=dp(9)
    })
    if(server!=null) {
        val hero=row().apply { setPadding(dp(6),dp(10),dp(6),dp(16)) }
        hero.addView(Face(this,54).apply { bind(title,server.str("icon"),true) },LinearLayout.LayoutParams(dp(54),dp(54)))
        val info=column()
        info.addView(text(title,21).apply { maxLines=2;setPadding(dp(12),0,dp(12),0) })
        val channels=data.rows("channels").filter { it.str("serverId")==server.str("id") && it.child("permissions").flag("view") }
        val count=channels.count { it.str("kind")=="voice" }
        info.addView(text(t("${channels.size} channels · $count voice","${channels.size} کانال · $count صوتی"),13,SUB).apply { setPadding(dp(12),0,dp(12),0) })
        add(hero,info,true,0)
        add(container,hero,false,0)
    } else if(title.isNotBlank())add(container,text(title,if(react==null)19 else 14,if(react==null)INK else SUB).apply {
        maxLines=2;ellipsize=android.text.TextUtils.TruncateAt.END
    })
    if(react!=null) {
        val emojis=row()
        for(emoji in quickEmoji) add(emojis,button(emoji,CANVAS) { dialog.dismiss();react(emoji) }.apply {
            textSize=20f;setPadding(0,0,0,0);background=round(CANVAS)
        },true,2)
        add(container,emojis)
        add(container,button(t("More reactions","واکنش‌های بیشتر")) { dialog.dismiss();catalogPicker(true,react) })
    }
    val options=column().apply { background=round(CANVAS,16) }
    for((label,run) in items) {
        val item=button(label,Color.TRANSPARENT) { dialog.dismiss();run() }.apply {
            gravity=Gravity.START or Gravity.CENTER_VERTICAL
            textAlignment=View.TEXT_ALIGNMENT_VIEW_START
            minHeight=dp(52)
            val mark=when(label) {
                t("Members","اعضا") -> Mark.PEOPLE
                t("Manage server","مدیریت سرور") -> Mark.CONFIG
                t("Create invitation","ساخت دعوت‌نامه") -> Mark.INVITE
                t("New voice channel","کانال صوتی جدید") -> Mark.SOUND
                t("New text channel","کانال متنی جدید") -> Mark.HASH
                t("New category","دسته جدید") -> Mark.PLUS
                t("Reply","پاسخ") -> Mark.REPLY
                t("Profile","پروفایل") -> Mark.PERSON
                t("React","واکنش") -> Mark.SMILE
                t("Edit","ویرایش") -> Mark.EDIT
                t("Pin","سنجاق") -> Mark.PIN
                else -> null
            }
            if(label==t("Leave server","خروج از سرور") || label==t("Delete","حذف"))setTextColor(0xffff828d.toInt())
            compoundDrawablePadding=dp(12)
            setCompoundDrawablesRelativeWithIntrinsicBounds(mark?.let { symbol(it,INK,20) },null,
                if(react==null)symbol(Mark.NEXT,SUB,16) else null,null)
        }
        add(options,item,false,1)
    }
    add(container,options)
    add(container,button(t("Cancel","لغو"),HIGHLIGHT) { dialog.dismiss() })
    dialog.setContentView(ScrollView(this).apply { addView(container) })
    dialog.window?.apply {
        setBackgroundDrawable(ColorDrawable(Color.TRANSPARENT))
        setGravity(Gravity.BOTTOM)
        setDimAmount(.58f)
        setLayout(-1,-2)
    }
    dialog.setCanceledOnTouchOutside(true)
    activeDialog=dialog
    dialog.show()
}

internal fun MainActivity.workspace(server:Obj?):LinearLayout {
    fun messages() { selectedServer="";unreadOnly=false;home() }
    page("",when { unreadOnly -> ({ unreadOnly=false;home() }); server!=null -> ::messages; else -> null })
    val offlineLabel=text("",13,LILAC)
    fun updateConnection() {
        offlineLabel.visibility=if(connected && !offline)View.GONE else View.VISIBLE
        offlineLabel.text=if(offline)t("Offline · saved conversations","آفلاین · گفت‌وگوهای ذخیره‌شده") else t("Reconnecting…","در حال اتصال مجدد…")
    }
    updateConnection()
    connectionChanged=::updateConnection
    add(screen,offlineLabel,false,0)
    if(files.shared!=null)add(screen,text(t("Select a chat for your photo","برای ارسال عکس گفت‌وگو را انتخاب کنید"),14,LILAC))
    if(unreadOnly) {
        val content=column()
        add(screen,content,true,0)
        dock(1)
        return content
    }
    if(prefs.getBoolean("classic",false)) {
        val strip=row()
        val scroll=HorizontalScrollView(this).apply { addView(strip);isHorizontalScrollBarEnabled=false }
        val prefix="folder."+me.str("id")+"."
        fun drawClassic() {
            strip.removeAllViews()
            val unread=entries().filter { it.unread }.map { it.id }.toSet()
            for((name,group) in data.rows("servers").groupBy { prefs.getString(prefix+it.str("id"),"").orEmpty() }) {
                if(name.isNotEmpty()) {
                    val key="collapsed.$prefix$name"
                    val closed=prefs.getBoolean(key,false)
                    add(strip,button((if(closed)"▸ " else "▾ ")+name) {
                        prefs.edit().putBoolean(key,!closed).apply();drawClassic()
                    }.apply { setOnLongClickListener {
                        confirm(t("Ungroup folder?","پوشه باز شود؟")) {
                            val edit=prefs.edit().remove(key)
                            group.forEach { edit.remove(prefix+it.str("id")) }
                            edit.apply();drawClassic()
                        };true
                    } },false,2)
                    if(closed)continue
                }
                for(s in group) {
                    val sid=s.str("id")
                    val mark=if(data.rows("channels").any { it.str("serverId")==sid && it.str("conversationId") in unread })" ●" else ""
                    add(strip,button(s.str("name")+mark,if(sid==selectedServer)PRIMARY else PANEL) { serverPage(s) }.apply {
                        setOnLongClickListener {
                            choices(s.str("name"),listOf(
                                t("Move to folder","انتقال به پوشه") to { prompt(t("Folder name","نام پوشه"),name) {
                                    prefs.edit().putString(prefix+sid,it.trim().take(32)).apply();drawClassic()
                                } },
                                t("Remove from folder","خروج از پوشه") to { prefs.edit().remove(prefix+sid).apply();drawClassic() }
                            ));true
                        }
                    },false,2)
                }
            }
        }
        drawClassic()
        refreshRail=::drawClassic
        add(screen,scroll,false,0)
        val tabs=row()
        add(tabs,button(t("Messages","پیام‌ها"),if(server==null)PRIMARY else PANEL,::messages),true)
        add(tabs,button(t("Servers","سرورها")) {
            choices(t("Servers","سرورها"),data.rows("servers").map { item-> item.str("name") to { serverPage(item) } }+
                listOf(t("Add server","افزودن سرور") to { servers() }))
        },true)
        add(screen,tabs)
        val panel=column()
        add(screen,panel,true,0)
        dock(0)
        return panel
    }
    val split=row().apply { setBackgroundColor(RAIL) }
    val rail=column().apply { setPadding(0,dp(9),0,dp(16)) }
    val scroll=ScrollView(this).apply {
        isVerticalScrollBarEnabled=false
        addView(rail)
        setOnScrollChangeListener { _,_,y,_,_ -> railOffset=y }
    }
    split.addView(scroll,LinearLayout.LayoutParams(dp(66),-1))
    val pane=column().apply {
        background=round(CANVAS,19).apply {
            val r=dp(19).toFloat()
            cornerRadii=if(fa)floatArrayOf(0f,0f,r,r,0f,0f,0f,0f) else floatArrayOf(r,r,0f,0f,0f,0f,0f,0f)
        }
    }
    split.addView(pane,LinearLayout.LayoutParams(0,-1,1f))
    add(screen,split,true,0)
    fun tile(label:String,view:View,selected:Boolean,unread:Boolean,action:()->Unit) {
        val cell=FrameLayout(this).apply {
            isSelected=selected
            contentDescription=label
            isFocusable=true
            setOnClickListener { action() }
            addView(view,FrameLayout.LayoutParams(dp(48),dp(48),Gravity.CENTER))
            if(selected || unread)addView(View(this@workspace).apply { background=round(INK) },
                FrameLayout.LayoutParams(dp(4),dp(if(selected)34 else 9),Gravity.START or Gravity.CENTER_VERTICAL))
        }
        rail.addView(cell,LinearLayout.LayoutParams(-1,dp(54)))
    }
    fun drawRail() {
        rail.removeAllViews()
        val unseen=entries().filter { it.unread }.map { it.id }.toSet()
        val marked=data.rows("channels").filter { it.str("conversationId") in unseen }.map { it.str("serverId") }.toSet()
        val direct=server==null && !unreadOnly
        tile(t("Messages","پیام‌ها"),ImageView(this).apply {
            background=round(if(direct)PRIMARY else PANEL,if(direct)16 else 48)
            setImageDrawable(symbol(Mark.CHAT,INK,25))
            scaleType=ImageView.ScaleType.CENTER
        },direct,data.rows("dms").any { it.str("id") in unseen },::messages)
        rail.addView(View(this).apply { background=round(HIGHLIGHT) },LinearLayout.LayoutParams(dp(34),dp(2)).apply {
            gravity=Gravity.CENTER_HORIZONTAL;setMargins(0,dp(5),0,dp(5))
        })
        val prefix="folder."+me.str("id")+"."
        val groups=data.rows("servers").groupBy { prefs.getString(prefix+it.str("id"),"").orEmpty() }
        for((folder,items) in groups) {
            if(folder.isNotBlank()) {
                val key="collapsed.$prefix$folder"
                val closed=prefs.getBoolean(key,false)
                tile(folder,text(folder,11).apply {
                    background=round(HIGHLIGHT,14);gravity=Gravity.CENTER;textAlignment=View.TEXT_ALIGNMENT_CENTER
                    setPadding(2,2,2,2);maxLines=2
                },false,items.any { it.str("id") in marked }) {
                    prefs.edit().putBoolean(key,!closed).apply();drawRail()
                }
                rail.getChildAt(rail.childCount-1).setOnLongClickListener {
                    confirm(t("Ungroup folder?","پوشه باز شود و سرورها جدا شوند؟")) {
                        val change=prefs.edit().remove(key)
                        items.forEach { change.remove(prefix+it.str("id")) }
                        change.apply();drawRail()
                    };true
                }
                if(closed)continue
            }
            for(item in items) {
            val name=item.str("name")
            val active=item.str("id")==selectedServer
            tile(name,Face(this,48).apply { bind(name,item.str("icon"),active) },active,item.str("id") in marked) { serverPage(item) }
            rail.getChildAt(rail.childCount-1).setOnLongClickListener {
                fun move(value:String) { prefs.edit().putString(prefix+item.str("id"),value).apply();drawRail() }
                choices(name,groups.keys.filter { it.isNotEmpty() }.map { it to { move(it) } }+listOf(
                    t("New folder","پوشهٔ جدید") to { prompt(t("Folder name","نام پوشه")) { move(it.trim().take(32)) } },
                    t("Remove from folder","خروج از پوشه") to { move("") }
                ))
                true
            }
            }
        }
        tile(t("Add server","افزودن سرور"),ImageView(this).apply {
            background=round(PANEL)
            setImageDrawable(symbol(Mark.PLUS,MINT,25))
            scaleType=ImageView.ScaleType.CENTER
        },false,false) { servers() }
    }
    drawRail()
    scroll.post { scroll.scrollTo(0,railOffset) }
    refreshRail=::drawRail
    dock(0)
    return pane
}

internal fun MainActivity.dock(selected:Int) {
    val bottom=row().apply { setBackgroundColor(RAIL);setPadding(0,dp(6),0,dp(5)) }
    val labels=listOf(t("Home","خانه"),t("Notifications","اعلان‌ها"),t("You","شما"))
    val updates=mutableListOf<()->Unit>()
    for((i,label) in labels.withIndex()) {
        val active=selected==i
        val color=if(active)INK else SUB
        val tab=column().apply {
            isSelected=active
            isFocusable=true
            contentDescription=label
            gravity=Gravity.CENTER
            setOnClickListener {
                when(i) {
                    0 -> { unreadOnly=false;home() }
                    1 -> { unreadOnly=true;home() }
                    2 -> if(active)settings() else myProfile()
                }
            }
        }
        val slot=FrameLayout(this)
        if(i!=2)slot.addView(ImageView(this).apply {
            setImageDrawable(symbol(if(i==0)Mark.HOME else Mark.BELL,color,23))
            scaleType=ImageView.ScaleType.CENTER
            if(active)background=round(HIGHLIGHT)
        },FrameLayout.LayoutParams(dp(48),dp(28),Gravity.CENTER))
        if(i==1)slot.addView(text("",10).apply {
            updates+={
                val count=entries().count { it.unread }
                text=if(count>99)"99+" else count.toString()
                visibility=if(count>0)View.VISIBLE else View.GONE
            }
            gravity=Gravity.CENTER;textAlignment=View.TEXT_ALIGNMENT_CENTER
            setPadding(dp(4),0,dp(4),0)
            background=round(ALERT)
            minWidth=dp(17)
        },FrameLayout.LayoutParams(-2,dp(17),Gravity.TOP or Gravity.END))
        if(i==2)updates+={
            slot.removeAllViews()
            slot.addView(presenceFace(me,26,RAIL),FrameLayout.LayoutParams(dp(28),dp(28),Gravity.CENTER))
        }
        tab.addView(slot,LinearLayout.LayoutParams(dp(54),dp(30)))
        tab.addView(text(label,12,color).apply {
            setPadding(0,dp(1),0,dp(2))
            textAlignment=View.TEXT_ALIGNMENT_CENTER
            setTypeface(null,Typeface.BOLD)
        })
        add(bottom,tab,true,0)
    }
    updateDock={ updates.forEach { it() } }
    updateDock?.invoke()
    add(screen,bottom,false,0)
}

internal fun MainActivity.emojiPicker(insert:(String)->Unit) {
    val dialog=Dialog(this)
    dialog.requestWindowFeature(Window.FEATURE_NO_TITLE)
    val panel=column().apply {
        background=round(SURFACE,20)
        setPadding(dp(8),dp(10),dp(8),dp(20))
    }
    val head=row()
    add(head,text(t("Emoji","شکلک‌ها"),18),true,0)
    head.addView(icon(Mark.CLOSE,t("Close","بستن")) { dialog.dismiss() })
    panel.addView(head)
    add(panel,button(t("Search emoji and stickers","جستجوی شکلک و استیکر")) { dialog.dismiss();catalogPicker(false,insert) })
    val symbols=quickEmoji+listOf("😀","😅","🥹","🤣","😊","😎","😍","🥰","🤔","🙃","😴","😭",
        "😱","😡","🤯","🥳","🫡","🤝","👏","💪","🙏","👌","👋","🤍","💜","🔥","😈","💯","✨","🎮")
    for(group in symbols.chunked(6)) {
        val line=row()
        for(emoji in group)add(line,button(emoji,0) { dialog.dismiss();insert(emoji) }.apply {
            textSize=23f;setPadding(0,0,0,0)
        },true,0)
        panel.addView(line)
    }
    dialog.setContentView(ScrollView(this).apply { addView(panel) })
    dialog.window?.apply {
        setBackgroundDrawable(ColorDrawable(0))
        setGravity(Gravity.BOTTOM)
        setLayout(-1,-2)
    }
    dialog.setCanceledOnTouchOutside(true)
    activeDialog=dialog
    dialog.show()
}
