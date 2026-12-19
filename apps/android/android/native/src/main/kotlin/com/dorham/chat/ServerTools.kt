package com.dorham.chat

import android.app.AlertDialog
import android.widget.*

internal fun MainActivity.selectCategory(sid:String,select:(String)->Unit) {
    val categories=data.rows("categories").filter { it.str("serverId")==sid }
    if(categories.isEmpty())select("") else choices(t("Category","دسته‌بندی"),(listOf(Obj())+categories).map { c ->
        c.str("name").ifEmpty { t("None","بدون دسته") } to { select(c.str("id")) }
    })
}
internal fun MainActivity.moderationReason(done:(String)->Unit) {
    val input=input(t("Reason (optional)","دلیل (اختیاری)"))
    activeDialog=AlertDialog.Builder(this).setView(input).setPositiveButton(android.R.string.ok) { _,_-> done(input.text.toString()) }
        .setNegativeButton(android.R.string.cancel,null).show()
}
internal fun MainActivity.voiceAdmin(sid:String,channel:String,uid:String,name:String) {
    val commands=listOf("mute" to "بستن میکروفن","unmute" to "آزاد کردن میکروفن","deafen" to "قطع دریافت صدا",
        "undeafen" to "آزاد کردن دریافت صدا","denyShare" to "منع اشتراک صفحه","allowShare" to "اجازه اشتراک صفحه",
        "stopShare" to "قطع استریم","kick" to "قطع تماس")
    val options=commands.map { (key,fa) ->
        t(key,fa) to { confirm(name+" · "+t(key,fa)) { mutate("/voice/$channel/moderate",obj("userId" to uid,"action" to key)) } }
    }.toMutableList()
    options+=t("Move to voice channel","انتقال به کانال صوتی") to {
        choices(name,data.rows("channels").filter { it.str("serverId")==sid && it.str("kind")=="voice" && it.str("id")!=channel }.map { room ->
            room.str("name") to { mutate("/voice/$channel/move",obj("userId" to uid,"channelId" to room.str("id"))) }
        })
    }
    choices(name,options)
}
internal fun MainActivity.checkRow(title:String,on:Boolean,change:(Boolean)->Unit={})=CheckBox(this).apply {
    text=title;isChecked=on;setTextColor(INK);minHeight=dp(48)
    setOnCheckedChangeListener { _,v->change(v) }
}
internal fun MainActivity.voicePolicy(server:Obj,c:Obj)=task {
    val tags=request("/servers/"+server.str("id")+"/tags").rows("tags")
    page(c.str("name")) { manageServer(server) }
    val box=body()
    val limit=input(t("User limit","ظرفیت"),c.str("userLimit").ifBlank { "16" })
    val lock=checkRow(t("Lock new joins","قفل ورود اعضا"),c.flag("locked"))
    val all=checkRow(t("Require all selected tags","داشتن همهٔ تگ‌های انتخابی الزامی است"),c.str("tagMode")=="ALL")
    add(box,limit);add(box,lock);add(box,all)
    val selected=c.get("requiredTags")?.takeIf { it.isJsonArray }?.asJsonArray?.map { it.asString }.orEmpty().toMutableSet()
    for(tag in tags)add(box,checkRow(tag.str("name"),tag.str("id") in selected) {
        if(it)selected.add(tag.str("id")) else selected.remove(tag.str("id"))
    })
    add(box,button(t("Save","ذخیره"),PRIMARY) {
        val max=limit.text.toString().toIntOrNull()
        if(max==null || max !in 1..16)limit.error="1–16"
        else mutate("/voice/"+c.str("id")+"/policy",obj("userLimit" to max,"locked" to lock.isChecked,
            "tagMode" to if(all.isChecked)"ALL" else "ANY","requiredTags" to selected),"PATCH")
    })
}
internal fun MainActivity.serverTools(server:Obj,box:LinearLayout,owner:Boolean) {
    val sid=server.str("id")
    val path="/servers/$sid"
    val access=server.child("permissions")
    if(owner)add(box,button(t("Delete server","حذف سرور")) {
        prompt(t("Enter server name","نام سرور را وارد کن")+" · "+server.str("name")) {
            if(it==server.str("name"))confirm(t("Delete permanently?","سرور برای همیشه حذف شود؟")) { mutate(path,obj("delete" to true),"PATCH") }
        }
    })
    if(owner || access.flag("manageMembers"))add(box,button(t("Moderation log","سوابق مدیریت")) { task {
        val events=request("$path/moderation-log").rows("events")
        page(t("Moderation log","سوابق مدیریت")) { manageServer(server) }
        val list=body()
        if(events.isEmpty())add(list,text(t("No actions","بدون رویداد")))
        for(event in events)add(list,text(listOf("action","actor","target","reason","createdAt").map { event.str(it) }.filter { it.isNotBlank() }.joinToString(" · "),14))
    } })
    if(owner || access.flag("manageChannels"))for(c in data.rows("categories").filter { it.str("serverId")==sid }) {
        add(box,button(t("Delete category","حذف دسته")+" · "+c.str("name")) {
            confirm(c.str("name")+"?") { mutate("/categories/"+c.str("id"),obj("delete" to true),"PATCH") }
        })
    }
    for(kind in listOf("roles","tags"))add(box,button(if(kind=="roles")t("Edit roles","ویرایش نقش‌ها") else t("Edit tags","ویرایش تگ‌ها")) { task {
        val route="$path/$kind"
        val rows=request(route).rows(kind)
        choices(kind,rows.map { item -> item.str("name") to {
            page(item.str("name")) { manageServer(server) }
            val form=body()
            val name=input(t("Name","نام"),item.str("name"))
            val color=input(t("Color","رنگ"),item.str("color"))
            add(form,name);add(form,color)
            val idKey=if(kind=="roles")"roleId" else "tagId"
            val values=item.child("permissions").deepCopy()
            if(kind=="roles")for(key in permissions) {
                fun label()=key+" · "+when { !values.has(key)->"—";values.flag(key)->"✓";else->"×" }
                val btn=button(label()) {}
                btn.setOnClickListener {
                    when { !values.has(key)->values.addProperty(key,true);values.flag(key)->values.addProperty(key,false);else->values.remove(key) }
                    btn.text=label()
                }
                add(form,btn)
            }
            add(form,button(t("Save","ذخیره"),PRIMARY) {
                val args=obj(idKey to item.str("id"),"name" to name.text.toString(),"color" to color.text.toString())
                if(kind=="roles")args.add("permissions",values)
                mutate(route,args)
            })
            add(form,button(t("Delete","حذف")) { confirm(item.str("name")+"?") { mutate(route,obj(idKey to item.str("id"),"delete" to true)) } })
        } })
    } })
}
