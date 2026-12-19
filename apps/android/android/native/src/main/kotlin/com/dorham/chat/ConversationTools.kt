package com.dorham.chat

import android.app.AlertDialog
import android.net.Uri
import android.text.SpannableString
import android.text.style.BackgroundColorSpan
import android.text.style.ForegroundColorSpan
import android.view.View
import android.widget.*
import androidx.core.widget.doAfterTextChanged
import com.google.gson.JsonParser
import kotlinx.coroutines.*

internal fun rankLabel(user:Obj)=when(user.str("rankBadge")) {
    "plus" -> "  ✦ Plus"
    "pro" -> "  ◈ Pro"
    "ultra" -> "  ✧ Ultra"
    "max" -> "  ♛ Max"
    else -> ""
}

internal fun highlightMentions(source:CharSequence,item:Obj,account:String):CharSequence {
    val mentions=item.rows("mentions")
    if(mentions.isEmpty())return source
    val text=SpannableString(source)
    val ids=mentions.associate { it.str("username").lowercase() to it.str("userId") }
    for(m in Regex("""(?<![\w@])@([a-zA-Z0-9_]+)(?!\w)""").findAll(source)) {
        val id=ids[m.groupValues[1].lowercase()] ?: continue
        val start=m.range.first
        val end=m.range.last+1
        text.setSpan(BackgroundColorSpan(if(id==account)0xff785712.toInt() else 0xff404581.toInt()),start,end,33)
        text.setSpan(ForegroundColorSpan(android.graphics.Color.WHITE),start,end,33)
    }
    return text
}

internal fun MainActivity.chatDraft(account:String,id:String):Obj {
    val value=prefs.getString("draft.context.$account.$id",null) ?: return Obj()
    return runCatching { JsonParser.parseString(value).asJsonObject.apply {
        addProperty("quote",prefs.getString("quote.$account.$id",""))
    } }.getOrDefault(Obj())
}

internal fun MainActivity.saveDraftContext(account:String,id:String,reply:String?,attachments:Map<String,String>) {
    if(account!=me.str("id"))return
    val key="draft.context.$account.$id"
    val writer=prefs.edit()
    if(reply==null)writer.remove("quote.$account.$id")
    if(reply==null && attachments.isEmpty())writer.remove(key)
    else writer.putString(key,obj("replyId" to reply,"files" to attachments.map { obj("id" to it.key,"name" to it.value) }).toString())
    writer.apply()
}

internal fun MainActivity.pendingEdit(id:String):Obj? {
    val value=prefs.getString("draft.edit."+me.str("id")+"."+id,null) ?: return null
    return runCatching { JsonParser.parseString(value).asJsonObject }.getOrNull()
}
internal fun MainActivity.editMessage(id:String,mid:String,content:String) {
    val account=me.str("id")
    val key="draft.edit.$account.$id"
    val existing=pendingEdit(id)
    if(existing!=null && existing.str("editingId")!=mid) {
        confirm(t("Discard your unfinished edit?","ویرایش قبلی کنار گذاشته شود؟")) {
            prefs.edit().remove(key).apply()
            editMessage(id,mid,content)
        }
        return
    }
    val field=input(t("Edit","ویرایش"),existing?.str("editText")?:content).apply { setSingleLine(false);maxLines=8 }
    fun save() {
        prefs.edit().putString(key,obj("editingId" to mid,"editText" to field.text.toString()).toString()).apply()
    }
    save()
    field.doAfterTextChanged { save() }
    val dialog=AlertDialog.Builder(this).setTitle(t("Edit","ویرایش")).setView(field)
        .setNegativeButton(t("Discard","حذف ویرایش")) { _,_->prefs.edit().remove(key).apply() }
        .setNeutralButton(t("Keep draft","نگه داشتن پیش‌نویس"),null)
        .setPositiveButton(t("Save","ذخیره"),null).show()
    activeDialog=dialog
    dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener {
        val value=field.text.toString().trim()
        if(value.isNotEmpty() && account==me.str("id"))task {
            request("/messages/$mid",obj("content" to value),"PATCH")
            if(value==field.text.toString().trim())prefs.edit().remove(key).apply()
            dialog.dismiss()
        }
    }
    dialog.setOnDismissListener {
        if(!isFinishing && !isDestroyed && id==current && account==me.str("id"))entries().find { it.id==id }?.let { chat(it) }
    }
}
internal fun MainActivity.retention()=task {
    val rule=request("/messages/retention")
    val days=rule.str("days")
    val count=rule.str("messageLimit")
    activeDialog=AlertDialog.Builder(this).setMessage(t("Messages are kept for up to $days days. Older messages may be removed at $count stored messages.",
        "پیام‌ها تا $days روز نگهداری می‌شوند. با رسیدن تعداد پیام‌ها به $count ممکن است پیام‌های قدیمی‌تر حذف شوند."))
        .setPositiveButton(android.R.string.ok,null).show()
}
internal fun MainActivity.openChannelLink(uri:Uri):Boolean {
    if(uri.scheme!="https" || uri.authority!="dorhamapp.ir" || uri.path!="/")return false
    val sid=uri.getQueryParameter("server") ?: return false
    val cid=uri.getQueryParameter("channel") ?: return false
    val server=data.rows("servers").find { it.str("id")==sid }
    val room=data.rows("channels").find { it.str("id")==cid && it.str("serverId")==sid && it.child("permissions").flag("view") }
    if(server==null || room==null)notice(t("Channel unavailable","کانال در دسترس نیست"))
    else {
        selectedServer=sid
        if(room.str("kind")=="voice")voicePreview(room)
        else entries().find { it.id==room.str("conversationId") }?.let { chat(it) } ?: serverPage(server)
    }
    return true
}
internal fun MainActivity.quickSwitch() {
    val panel=column()
    val field=input(t("Search people, servers and channels","جستجوی افراد، سرورها و کانال‌ها"))
    add(panel,field)
    val list=ListView(this)
    panel.addView(list,LinearLayout.LayoutParams(-1,dp(360)))
    val title=t("Quick switcher","دسترسی سریع")
    val dialog=AlertDialog.Builder(this).setTitle(title).setView(panel).create()
    val targets=mutableListOf<Pair<String,()->Unit>>()
    for(e in entries())targets.add((e.title+"  ·  "+e.subtitle) to { chat(e) })
    for(s in data.rows("servers"))targets.add(("◈  "+s.str("name")) to { serverPage(s) })
    for(c in data.rows("channels").filter { it.str("kind")=="voice" && it.child("permissions").flag("view") })
        targets.add(("♫  "+c.str("name")) to { voicePreview(c) })
    for(u in data.rows("users").filterNot { it.flag("deleted") })
        targets.add((u.str("displayName")+"  @"+u.str("username")) to { profileCard(u) })
    targets.add(t("Account settings","تنظیمات حساب") to { settings() })
    targets.add(t("Storage & downloads","حافظه و دانلودها") to { files.storage() })
    targets.add(t("Sounds & alerts","صدا و اعلان‌ها") to { alerts() })
    fun filter() {
        val visible=targets.filter { it.first.contains(field.text.toString().trim(),true) }
        list.adapter=ArrayAdapter(this,android.R.layout.simple_list_item_1,visible.map { it.first })
        list.setOnItemClickListener { _,_,index,_->dialog.dismiss();visible[index].second() }
    }
    field.doAfterTextChanged { filter() };filter()
    activeDialog=dialog
    dialog.show()
}
