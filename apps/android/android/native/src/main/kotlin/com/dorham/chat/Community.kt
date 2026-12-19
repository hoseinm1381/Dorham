package com.dorham.chat

import android.app.AlertDialog
import android.widget.CheckBox
import android.widget.ScrollView

internal val permissions=listOf("view","write","speak","share","manageChannels","manageMembers","moderate","createInvites")
private val roles=listOf("member","moderator","administrator")
internal fun MainActivity.memberOptions(server:Obj,member:Obj) {
    val user=member.child("user")
    val uid=user.str("id")
    val sid=server.str("id")
    val path="/servers/$sid/members/$uid"
    val owner=server.str("ownerId")==me.str("id")
    val access=server.child("permissions")
    val choices=mutableListOf<Pair<String,()->Unit>>()
    choices+=t("Profile","پروفایل") to { profileCard(user) }
    choices+=t("Message","پیام") to { task {
        pendingConversation=request("/dms",obj("userId" to uid)).str("id")
        loadHome()
    } }
    if(owner || access.flag("manageMembers")) {
        choices+=t("Role","نقش") to { choices(t("Role","نقش"),roles.map { role ->
            role to { confirm(role+" · "+user.str("displayName")) { mutate(path,obj("role" to role),"PATCH") } }
        }) }
        for(key in listOf("roles","tags"))choices+=key to { task {
            val current=(if(key=="roles")member.rows("customRoles") else user.rows("tags")).map { it.str("id") }
            val endpoint="/servers/$sid/$key"
            choices(key,request(endpoint).rows(key).map { item ->
                val id=item.str("id")
                val assigned=id in current
                ((if(assigned)"✓ " else "")+item.str("name")) to {
                    mutate(endpoint,obj((if(key=="roles")"roleId" else "tagId") to id,"userId" to uid,"assigned" to !assigned))
                }
            })
        } }
    }
    if(owner)choices+=(if(member.flag("hiddenFromMemberList"))t("Show member","نمایش عضو") else t("Hide member","مخفی کردن عضو")) to {
        mutate("$path/visibility",obj("hidden" to !member.flag("hiddenFromMemberList")),"PATCH")
    }
    if(owner || access.flag("moderate") || access.flag("manageMembers")) {
        val room=data.rows("voicePresence").firstOrNull { room ->
            room.rows("members").any { it.child("user").str("id")==uid } &&
                data.rows("channels").any { it.str("serverId")==sid && it.str("id")==room.str("channelId") }
        }
        if(room!=null && uid!=me.str("id"))choices+=t("Voice moderation","مدیریت تماس") to {
            voiceAdmin(sid,room.str("channelId"),uid,user.str("displayName"))
        }
    }
    if(owner || access.flag("moderate") || access.flag("manageMembers")) {
        for(action in listOf("timeout","untimeout","kick","ban"))choices+=action to {
            confirm(action+" · "+user.str("displayName")+"?") {
                val body=obj("action" to action)
                if(action=="timeout")prompt(t("Seconds","ثانیه"),"300") { seconds ->
                    seconds.toIntOrNull()?.let { body.addProperty("seconds",it);moderationReason { reason ->
                        body.addProperty("reason",reason);mutate("$path/moderate",body)
                    } }
                } else moderationReason { reason ->
                    body.addProperty("reason",reason)
                    mutate("$path/moderate",body)
                }
            }
        }
    }
    choices(user.str("displayName"),choices)
}

internal fun MainActivity.manageServer(server:Obj) {
    val id=server.str("id")
    val path="/servers/$id"
    page(server.str("name")) { serverPage(server) }
    val box=body()
    val owner=server.str("ownerId")==me.str("id")
    if(owner || server.child("permissions").flag("manageChannels"))add(box,button(t("Server icon","تصویر سرور")) { appearance(server) })
    serverTools(server,box,owner)
    if(owner) {
        add(box,button(t("Rename","تغییر نام")) { prompt(t("Name","نام"),server.str("name")) { mutate(path,obj("name" to it),"PATCH") } })
        for(key in listOf("allowGuests","allowMemberInvites"))add(box,button((if(server.flag(key))"✓ " else "")+key) {
            mutate(path,obj(key to !server.flag(key)),"PATCH")
        })
    }
    for(key in listOf("roles","tags"))add(box,button(t("New ","جدید ")+key) {
        page(key) { manageServer(server) }
        val form=body()
        val name=input(t("Name","نام"))
        val color=input(t("Color","رنگ"),"#8274ff")
        add(form,name);add(form,color)
        val allowed=Obj()
        if(key=="roles")for(right in permissions) {
            add(form,CheckBox(this).apply {
                text=right;setTextColor(INK);minHeight=dp(48)
                setOnCheckedChangeListener { _,v -> allowed.addProperty(right,v) }
            })
        }
        add(form,button(t("Create","ساخت"),PRIMARY) {
            val body=obj("name" to name.text.toString(),"color" to color.text.toString())
            if(key=="roles")body.add("permissions",allowed)
            mutate("$path/$key",body)
        })
    })
    add(box,button(t("Invites","دعوت‌نامه‌ها")) { task {
        choices(t("Invites","دعوت‌نامه‌ها"),request("$path/invites").rows("invites").map { invite ->
            val code=invite.str("code")
            code to {
                choices(code,listOf(
                    t("Copy","کپی") to { copy("$BASE/?invite=$code") },
                    t("Revoke","لغو") to { confirm(t("Revoke invite?","دعوت‌نامه لغو شود؟")) { mutate("$path/invites/$code",Obj(),"DELETE") } }
                ))
            }
        })
    } })
    add(box,button(t("Bans","مسدودشده‌ها")) { task {
        choices(t("Unban","رفع مسدودی"),request("$path/bans").rows("bans").map { ban ->
            ban.str("displayName").ifEmpty { ban.str("userId") } to {
                confirm(t("Unban?","رفع مسدودی؟")) { mutate("$path/members/"+ban.str("userId")+"/moderate",obj("action" to "unban")) }
            }
        })
    } })
    for(c in data.rows("channels").filter { it.str("serverId")==id }) {
        val route="/channels/"+c.str("id")
        add(box,button("# "+c.str("name")) {
            val actions=mutableListOf<Pair<String,()->Unit>>()
            actions+=t("Copy channel link","کپی پیوند کانال") to { copy("$BASE/?server=$id&channel="+c.str("id")) }
            actions+=t("Category","دسته‌بندی") to { selectCategory(id) { mutate(route,obj("categoryId" to it),"PATCH") } }
            actions+=t("Public discovery","جستجوی عمومی") to {
                choices(c.str("name"),listOf(
                    t("Public channel ID","شناسهٔ عمومی کانال") to { prompt("ID",c.str("publicId")) { mutate(route,obj("publicId" to it.trim()),"PATCH") } },
                    t("Unlist","حذف از جستجو") to { mutate(route,obj("publicId" to ""),"PATCH") }
                ))
            }
            actions+=t("Rename","تغییر نام") to { prompt(t("Name","نام"),c.str("name")) { mutate(route,obj("name" to it),"PATCH") } }
            actions+=t("Permissions","دسترسی‌ها") to { choices(c.str("name"),roles.map { role ->
                role to { editOverrides(server,route,role) }
            }) }
            if(c.str("kind")=="voice")actions+=t("Voice settings","تنظیمات صدا") to {
                voicePolicy(server,c)
            }
            actions+=t("Delete","حذف") to { confirm(t("Delete channel?","کانال حذف شود؟")) { mutate(route,obj("delete" to true),"PATCH") } }
            choices(c.str("name"),actions)
        })
    }
}

private fun MainActivity.editOverrides(server:Obj,path:String,role:String)=task {
    val doc=request("$path/overrides?role=$role")
    val values=doc.child("permissions")
    page(role) { manageServer(server) }
    val box=body()
    for(key in permissions) {
        fun title()=key+"   "+when { !values.has(key)->"—";values.flag(key)->"✓";else->"×" }
        val btn=button(title()) {}
        btn.setOnClickListener {
            when {
                !values.has(key)->values.addProperty(key,true)
                values.flag(key)->values.addProperty(key,false)
                else->values.remove(key)
            }
            btn.text=title()
        }
        add(box,btn)
    }
    add(box,button(t("Save","ذخیره"),PRIMARY) {
        mutate(path,obj("role" to role,"permissions" to values,"expectedRevision" to doc.get("revision")),"PATCH")
    })
}

internal fun MainActivity.admin():Unit=task {
    val users=request("/admin/users").rows("users")
    val audit=request("/admin/audit").rows("events")
    page(t("Administration","مدیریت")) { settings() }
    val box=body()
    add(box,button(t("Audit","گزارش رویدادها")) {
        page(t("Audit","گزارش رویدادها")) { admin() }
        val list=body()
        for(event in audit)add(list,text(event.str("action")+"  "+event.str("createdAt"),14))
    })
    for(user in users.filterNot { it.flag("instanceAdmin") })add(box,button(user.str("displayName")+" @"+user.str("username")) {
        choices(user.str("username"),listOf("ban","unban","revoke","resetPassword").map { key ->
            key to { confirm(key+" · "+user.str("username")+"?") { task {
                val result=request("/admin/users/"+user.str("id"),obj("action" to key))
                if(result.has("temporaryPassword"))activeDialog=AlertDialog.Builder(this)
                    .setTitle(t("Temporary password","گذرواژه موقت")).setMessage(result.str("temporaryPassword"))
                    .setPositiveButton(android.R.string.ok,null).show()
                else notice(t("Done","انجام شد"))
            } } }
        })
    })
}
