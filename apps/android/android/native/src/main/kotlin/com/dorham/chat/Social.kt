package com.dorham.chat

import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.widget.*

internal fun MainActivity.statusOf(user:Obj):String {
    val uid=user.str("id")
    if(!connected || offline || uid.isBlank() || (uid!=me.str("id") && uid !in present))return "offline"
    return user.str("status").ifEmpty { "online" }
}

internal fun MainActivity.statusLabel(status:String)=when(status) {
    "online" -> t("Online","آنلاین")
    "busy" -> t("Do not disturb","مزاحم نشوید")
    "idle" -> t("Idle","غیرفعال")
    else -> t("Offline","آفلاین")
}

internal fun MainActivity.statusDot(status:String,size:Int,base:Int):View {
    val center=when(status) {
        "online" -> 0xff23a55a.toInt()
        "idle" -> 0xfff0b232.toInt()
        "busy" -> ALERT
        else -> 0xff80848e.toInt()
    }
    return FrameLayout(this).apply {
        background=round(center).apply { setStroke(dp(2),base) }
        contentDescription=statusLabel(status)
        val hole=View(this@statusDot).apply { background=round(base) }
        when(status) {
            "offline" -> addView(hole,FrameLayout.LayoutParams(dp(size/3),dp(size/3),Gravity.CENTER))
            "busy" -> addView(hole,FrameLayout.LayoutParams(dp(size/2),dp(2),Gravity.CENTER))
            "idle" -> addView(hole,FrameLayout.LayoutParams(dp(size/2),dp(size/2),Gravity.TOP or Gravity.START))
        }
    }
}

internal fun MainActivity.presenceFace(user:Obj,size:Int,base:Int)=FrameLayout(this).apply {
    val indicator=(size*0.36f).toInt().coerceAtLeast(12)
    addView(Face(this@presenceFace,size).apply { bind(user.str("displayName"),user.str("avatar")) },
        FrameLayout.LayoutParams(dp(size),dp(size),Gravity.CENTER))
    addView(statusDot(statusOf(user),indicator,base),FrameLayout.LayoutParams(dp(indicator),dp(indicator),Gravity.BOTTOM or Gravity.END))
}

internal fun MainActivity.activeRooms(parent:LinearLayout) {
    parent.removeAllViews()
    if(offline || !connected)return
    val voices=data.rows("channels").filter { it.str("kind")=="voice" && it.child("permissions").flag("view") }.associateBy { it.str("id") }
    val strip=row()
    for(room in data.rows("voicePresence")) {
        val channel=voices[room.str("channelId")]?:continue
        val members=room.rows("members")
        if(members.isEmpty())continue
        val live=(room.str("shares").toIntOrNull()?:0)>0
        val card=row().apply {
            background=round(PANEL,16)
            setPadding(dp(10),dp(10),dp(12),dp(10))
            setOnClickListener { voicePreview(channel) }
            contentDescription=t("Join ","پیوستن به ")+channel.str("name")
        }
        val stack=FrameLayout(this)
        for((i,member) in members.take(3).withIndex()) {
            val user=member.child("user")
            stack.addView(presenceFace(user,31,PANEL),FrameLayout.LayoutParams(dp(33),dp(33)).apply { marginStart=dp(i*19) })
        }
        card.addView(stack)
        val details=column()
        details.addView(text(channel.str("name"),14).apply {
            setTypeface(null,Typeface.BOLD)
            setSingleLine();ellipsize=TextUtils.TruncateAt.END;maxWidth=dp(146)
            setPadding(dp(8),0,dp(8),0)
        })
        details.addView(text(if(live)t("Live","پخش زنده") else t("In voice","در تماس"),12,if(live)0xffff8190.toInt() else MINT).apply {
            setCompoundDrawablesRelativeWithIntrinsicBounds(symbol(Mark.SOUND,currentTextColor,14),null,null,null)
            compoundDrawablePadding=dp(4)
            setPadding(dp(8),0,dp(8),0)
        })
        card.addView(details)
        add(strip,card,false,4)
    }
    if(strip.childCount==0)return
    add(parent,text(t("Active now","الان فعال‌اند"),13,SUB).apply {
        setTypeface(null,Typeface.BOLD);setPadding(dp(15),dp(3),dp(15),dp(3))
    },false,0)
    add(parent,HorizontalScrollView(this).apply {
        isHorizontalScrollBarEnabled=false
        setPadding(dp(8),0,dp(8),dp(6))
        addView(strip)
    },false,0)
}

internal fun MainActivity.myProfile() {
    page("") { home() }
    val content=column()
    val cover=FrameLayout(this)
    val color=runCatching { Color.parseColor(me.str("profileAccent")) }.getOrDefault(0xff5865f2.toInt())
    cover.background=GradientDrawable(GradientDrawable.Orientation.TL_BR,intArrayOf(color,0xff463d80.toInt()))
    cover.addView(ImageView(this).apply {
        scaleType=ImageView.ScaleType.CENTER_CROP
        bindPicture(this,me.str("profileBanner"))
    })
    cover.addView(icon(Mark.CONFIG,t("Settings","تنظیمات")) { settings() }.apply {
        background=round(0x99000000.toInt())
    },FrameLayout.LayoutParams(dp(46),dp(46),Gravity.TOP or Gravity.END).apply { marginEnd=dp(14);topMargin=dp(14) })
    content.addView(cover,LinearLayout.LayoutParams(-1,dp(138)))
    val face=presenceFace(me,82,CANVAS).apply {
        background=round(CANVAS,60)
        setPadding(dp(5),dp(5),dp(5),dp(5))
        setOnClickListener { appearance() }
    }
    content.addView(face,LinearLayout.LayoutParams(dp(92),dp(92)).apply { topMargin=-dp(46);marginStart=dp(14) })
    val detail=column().apply { setPadding(dp(16),dp(6),dp(16),dp(20)) }
    add(detail,text(me.str("displayName"),24).apply { setPadding(0,0,0,0) },false,0)
    add(detail,text("@"+me.str("username")+"  ·  "+statusLabel(statusOf(me)),14,SUB).apply { setPadding(0,dp(2),0,dp(16)) },false,0)
    val controls=row()
    add(controls,button(t("Edit profile","ویرایش پروفایل"),PRIMARY) { settings() }.apply {
        setCompoundDrawablesRelativeWithIntrinsicBounds(symbol(Mark.EDIT,INK,17),null,null,null)
    },true)
    controls.addView(icon(Mark.MORE,t("Profile options","گزینه‌های پروفایل")) {
        choices(t("Profile","پروفایل"),listOf(t("Appearance","ظاهر") to { appearance() },
            t("Settings","تنظیمات") to { settings() }, t("Outbox","صف ارسال") to { outbox() }))
    })
    add(detail,controls,false,0)
    if(me.str("bio").isNotBlank()) {
        val bio=column().apply { background=round(RAIL,16);setPadding(0,dp(6),0,dp(8)) }
        add(bio,text(t("About me","دربارهٔ من"),14,SUB).apply { setTypeface(null,Typeface.BOLD) },false,0)
        add(bio,text(me.str("bio")),false,0)
        add(detail,bio)
    }
    add(detail,button(t("People","افراد")) { people() })
    add(detail,button(t("Settings","تنظیمات")) { settings() })
    content.addView(detail)
    add(screen,ScrollView(this).apply { addView(content) },true,0)
    dock(2)
}

internal fun MainActivity.voicePreview(channel:Obj) {
    val id=channel.str("id")
    val dialog=android.app.Dialog(this)
    dialog.requestWindowFeature(android.view.Window.FEATURE_NO_TITLE)
    val panel=column().apply {
        layoutDirection=screen.layoutDirection
        background=round(SURFACE,24)
        setPadding(dp(16),dp(12),dp(16),dp(22))
    }
    val head=row()
    add(head,text(channel.str("name"),20).apply {
        setCompoundDrawablesRelativeWithIntrinsicBounds(symbol(Mark.SOUND,INK,24),null,null,null)
        compoundDrawablePadding=dp(10)
    },true,0)
    head.addView(icon(Mark.CLOSE,t("Close","بستن")) { dialog.dismiss() })
    panel.addView(head)
    val room=data.rows("voicePresence").firstOrNull { it.str("channelId")==id }
    val members=if(offline || !connected)emptyList() else room?.rows("members").orEmpty()
    val roster=column().apply { background=round(CANVAS,16) }
    if(members.isEmpty())add(roster,text(if(offline || !connected)t("Offline","آفلاین") else t("No one is here yet","هنوز کسی توی اتاق نیست"),15,SUB))
    for(member in members) {
        val user=member.child("user")
        val line=row().apply { setPadding(dp(12),dp(9),dp(12),dp(9)) }
        val name=user.str("displayName")
        line.addView(Face(this,34).apply { bind(name,user.str("avatar")) },LinearLayout.LayoutParams(dp(34),dp(34)))
        add(line,text(name),true,0)
        val muted=member.flag("muted") || member.flag("serverMuted") || member.flag("deafened") || member.flag("serverDeafened")
        line.addView(ImageView(this).apply {
            contentDescription=if(muted)t("Muted","بی‌صدا") else t("Microphone on","میکروفن روشن")
            setImageDrawable(symbol(if(muted)Mark.MUTED else Mark.MIC,SUB,19))
        })
        roster.addView(line)
    }
    add(panel,roster)
    if(!offline && connected) {
        add(panel,text(t("You'll join muted.","با میکروفن خاموش وارد می‌شی."),14,SUB))
        add(panel,button(t("Join voice","پیوستن به تماس"),0xff18794e.toInt()) {
            dialog.dismiss()
            val latest=data.rows("channels").firstOrNull { it.str("id")==id && it.str("kind")=="voice" && it.child("permissions").flag("view") }
            if(latest!=null && connected && !offline)calls.join(latest)
            else notice(t("Voice channel unavailable","کانال صوتی در دسترس نیست"))
        })
    }
    dialog.setContentView(ScrollView(this).apply { addView(panel) })
    dialog.window?.apply {
        setBackgroundDrawable(android.graphics.drawable.ColorDrawable(Color.TRANSPARENT))
        setGravity(Gravity.BOTTOM)
        setLayout(-1,-2)
    }
    dialog.setCanceledOnTouchOutside(true)
    activeDialog=dialog
    dialog.show()
}
