package com.dorham.chat

import android.view.*
import android.widget.*
import android.app.AlertDialog
import kotlinx.coroutines.*

internal fun MainActivity.signIn(mode:String="login") {
    val login = mode=="login"
    val guest = mode=="guest"
    val register = mode=="register"
    val recover = mode=="recover"
    val title = when(mode) {
        "register" -> t("Create account","ساخت حساب")
        "recover" -> t("Reset password","بازیابی گذرواژه")
        "guest" -> t("Join as guest","ورود مهمان")
        else -> t("Sign in","ورود")
    }
    page("Dorham", if (login) null else ({ signIn() }))
    val box = body()
    if(invite.isNotEmpty())inviteBrand(box,invite)
    add(box,text(title,28))
    if(recover)add(box,text(t("Enter one of your saved recovery codes and choose a new password.","یکی از کدهای بازیابی ذخیره‌شده را وارد کن و گذرواژهٔ جدید بساز."),14,SUB))
    if(guest)add(box,text(t("Paste the invitation link or code to join.","برای ورود لینک یا کد دعوت رو وارد کن."),14,SUB))
    if(login)add(box,text(t("Continue with your Dorham account.","با حساب دورهمت ادامه بده."),15,SUB))
    val name = input(t("Display name","نام نمایشی"))
    val username = input(t("Username","نام کاربری")).apply { setAutofillHints(View.AUTOFILL_HINT_USERNAME) }
    val password = input(if (recover) t("New password","گذرواژه جدید") else t("Password","گذرواژه"),secret=true)
    val code = input(if (guest) t("Invitation code","کد دعوت") else t("Recovery code","کد بازیابی"), if(guest) invite else "")
    if (register || guest) add(box,name)
    if (!guest) add(box,username)
    if (recover || guest) add(box,code)
    if (!guest) {
        if(!login)password.setAutofillHints("newPassword")
        add(box,password)
        add(box,CheckBox(this).apply {
            text=t("Show password","نمایش گذرواژه")
            minHeight=dp(48)
            buttonTintList=android.content.res.ColorStateList.valueOf(LILAC)
            setTextColor(SUB)
            setOnCheckedChangeListener { _,show ->
                val caret=password.selectionStart
                password.transformationMethod=if(show)null else android.text.method.PasswordTransformationMethod.getInstance()
                password.setSelection(caret.coerceIn(0,password.length()))
            }
        })
    }
    val status = text("",14,SUB)
    val submit=button(title,PRIMARY) {
        val required=listOfNotNull(name.takeIf { guest||register },username.takeUnless { guest },
            code.takeIf { recover||guest },password.takeUnless { guest })
        val missing=required.firstOrNull { it.text.isBlank() }
        if(missing!=null) {
            missing.error=t("Required","این قسمت لازمه")
            missing.requestFocus()
            return@button
        }
        val fields = Obj()
        if (!guest) {
            fields.addProperty("username",username.text.toString().trim())
            fields.addProperty("password",password.text.toString())
        }
        if (guest || register) {
            fields.addProperty("language",if (fa) "fa-IR" else "en-US")
            fields.addProperty("displayName",name.text.toString().trim())
        }
        if (recover || guest) {
            val raw=code.text.toString().trim()
            val uri=android.net.Uri.parse(raw)
            fields.addProperty("code",if(guest && uri.isHierarchical)uri.getQueryParameter("invite")?:raw else raw)
        }
        task {
            status.text = t("Connecting…","در حال اتصال…")
            status.visibility=View.VISIBLE
            try {
                val result = withContext(Dispatchers.IO) { api.authenticate(mode,fields) }
                password.text.clear()
                when {
                    recover -> { signIn();notice(t("Sign in with your new password","با گذرواژه جدید وارد شوید")) }
                    register -> codes(result.getAsJsonArray("recoveryCodes")?.map { it.asString }.orEmpty())
                    else -> {
                        if (guest) invite = ""
                        try { loadHome() } catch (e:Exception) { screen.post { resumeSession() }; throw e }
                    }
                }
            } catch(e:Refused) {
                if(e.code=="REFRESH_INVALID")throw e
                status.text=e.message.orEmpty()
                status.setTextColor(0xffffb3ae.toInt())
                return@task
            } catch(e:java.io.IOException) {
                status.text=t("Could not connect. Retry or switch your connection.","اتصال برقرار نشد. دوباره تلاش کن یا مسیر اتصال رو عوض کن.")
                return@task
            }
            status.visibility=View.GONE
        }
    }
    add(box,submit)
    val last=if(guest)code else password
    last.imeOptions=android.view.inputmethod.EditorInfo.IME_ACTION_DONE
    last.setOnEditorActionListener { _,action,_ ->
        action==android.view.inputmethod.EditorInfo.IME_ACTION_DONE && submit.performClick()
    }
    status.visibility=View.GONE
    status.accessibilityLiveRegion=View.ACCESSIBILITY_LIVE_REGION_POLITE
    add(box,status)
    if (login) {
        add(box,button(t("Forgot password?","فراموشی گذرواژه"),0) { signIn("recover") }.apply { setTextColor(LILAC) })
        val join=row()
        add(join,button(t("Create account","ساخت حساب")) { signIn("register") },true)
        add(join,button(t("Join as guest","ورود مهمان")) { signIn("guest") },true)
        add(box,join,false,0)
        val extras=row()
        add(extras,button(if (fa) "English" else "فارسی",0) { fa=!fa; prefs.edit().putBoolean("fa",fa).apply();signIn() }.apply { setTextColor(SUB) },true)
        add(extras,button(t("Switch connection","تغییر مسیر اتصال"),0) { switchRoute() }.apply { setTextColor(SUB) },true)
        add(box,extras,false,0)
    }
}

private fun MainActivity.codes(codes:List<String>) {
    page(t("Protect your account","امنیت حساب"))
    val box = body()
    add(box,text(t("Save these recovery codes somewhere private.","کدهای بازیابی را در جای امن ذخیره کنید.")))
    add(box,text(codes.joinToString("\n"),18,LILAC).apply { setTextIsSelectable(true) })
    add(box,button(t("Save recovery codes","ذخیره کدهای بازیابی")) { files.exportCodes(codes) })
    add(box,button(t("I saved my codes","کدها را ذخیره کردم"),PRIMARY) {
        task { request("/auth/recovery-acknowledge",Obj());loadHome() }
    })
}

internal fun MainActivity.passwordChange() {
    page(t("Change password","تغییر گذرواژه"))
    val box = body()
    val password=input(t("New password","گذرواژه جدید"),secret=true)
    add(box,password)
    add(box,button(t("Save","ذخیره"),PRIMARY) { mutate("/auth/password",obj("password" to password.text.toString())) })
}

internal fun MainActivity.settings() {
    page(t("Account","حساب کاربری")) { home() }
    val box = body()
    val header=row().apply {
        background=android.graphics.drawable.GradientDrawable(android.graphics.drawable.GradientDrawable.Orientation.TL_BR,
            intArrayOf(0xff404581.toInt(),0xff282941.toInt())).apply { cornerRadius=dp(18).toFloat() }
        setPadding(dp(15),dp(19),dp(15),dp(19))
        setOnClickListener { profileCard(me) }
    }
    header.addView(Face(this,62).apply { bind(me.str("displayName"),me.str("avatar")) },LinearLayout.LayoutParams(dp(62),dp(62)))
    add(header,column().apply {
        addView(text(me.str("displayName"),20).apply { setPadding(dp(12),0,dp(12),0) })
        addView(text("@"+me.str("username"),14,LILAC).apply { setPadding(dp(12),0,dp(12),0) })
    },true,0)
    add(box,header)
    val search=input(t("Search settings","جستجو در تنظیمات"))
    add(box,search)
    filterSettings(box,search)
    fun section(label:String) {
        add(box,text(label,14,SUB).apply { setTypeface(null,android.graphics.Typeface.BOLD);setPadding(dp(8),dp(18),dp(8),0) })
    }
    section(t("Profile","پروفایل"))
    add(box,button(t("Profile picture and catalog","تصویر و ظاهر پروفایل")) { appearance() })
    val name = input(t("Display name","نام نمایشی"),me.str("displayName"))
    val bio = input(t("Bio","درباره من"),me.str("bio"))
    add(box,name);add(box,bio)
    val status = listOf("online","idle","busy")
    val spinner = Spinner(this).apply {
        adapter = ArrayAdapter(this@settings,android.R.layout.simple_spinner_dropdown_item,status)
        setSelection(status.indexOf(me.str("status")).coerceAtLeast(0))
        minimumHeight=dp(48)
    }
    add(box,spinner)
    fun profile(language:String) = mutate("/profile",obj("displayName" to name.text.toString(),"bio" to bio.text.toString(),
        "status" to spinner.selectedItem.toString(),"language" to language),"PATCH")
    add(box,button(t("Save","ذخیره"),PRIMARY) { profile(if (fa) "fa-IR" else "en-US") })
    add(box,button(if (fa) "English" else "فارسی") { profile(if (fa) "en-US" else "fa-IR") })
    if (me.flag("guest") || me.flag("isGuest")) {
        add(box,button(t("Upgrade guest account","تکمیل حساب مهمان")) {
            prompt(t("Username","نام کاربری")) { username -> prompt(t("Password","گذرواژه"),secret=true) { password ->
                task {
                    request("/auth/upgrade",obj("username" to username,"password" to password,"displayName" to me.str("displayName"),"language" to if(fa)"fa-IR" else "en-US"))
                    codes(request("/auth/recovery-codes",obj("password" to password)).getAsJsonArray("codes").map { it.asString })
                }
            } }
        })
    }
    section(t("Account and security","حساب و امنیت"))
    if (!me.flag("guest"))add(box,button(t("Change password","تغییر گذرواژه")) {
        prompt(t("New password","گذرواژه جدید"),secret=true) { value ->
            prompt(t("Repeat password","تکرار گذرواژه"),secret=true) { again ->
                if(value==again)mutate("/auth/password",obj("password" to value))
                else notice(t("Passwords do not match","گذرواژه‌ها یکسان نیستند"))
            }
        }
    })
    if(!me.flag("guest"))add(box,button(t("Generate new recovery codes","ساخت کدهای بازیابی جدید")) {
        prompt(t("Password","گذرواژه"),secret=true) { password -> task {
            codes(request("/auth/recovery-codes",obj("password" to password)).getAsJsonArray("codes").map { it.asString })
        } }
    })
    if(!me.flag("guest"))add(box,button(t("Recovery question","سؤال بازیابی")) {
        prompt(t("Question","سؤال")) { q -> prompt(t("Answer","پاسخ")) { a -> prompt(t("Password","گذرواژه"),secret=true) { p ->
            mutate("/auth/recovery-question",obj("password" to p,"question" to q,"answer" to a))
        } } }
    })
    add(box,button(t("Signed-in devices","دستگاه‌های متصل")) { task {
        val devices = request("/auth/sessions").rows("sessions")
        choices(t("Sign out a device","خروج از دستگاه"),devices.map { device ->
            (device.str("device").ifBlank { device.str("id") } + if(device.flag("current")) " ✓" else "") to {
                confirm(t("Sign out?","خارج شوید؟")) {
                    task {
                        request("/auth/sessions/revoke",obj("sessionId" to device.str("id")))
                        if(device.flag("current")) { withContext(Dispatchers.IO) { api.clear() };reset() }
                    }
                }
            }
        } + listOf(t("Sign out everywhere","خروج از همهٔ دستگاه‌ها") to {
            confirm(t("Sign out everywhere?","از همهٔ دستگاه‌ها خارج شوید؟")) {
                task {
                    request("/auth/sessions/revoke",obj("all" to true))
                    withContext(Dispatchers.IO) { api.clear() }
                    reset()
                }
            }
        }))
    } })
    section(t("App settings","تنظیمات برنامه"))
    add(box,button(t("Interface & text","ظاهر برنامه و متن")) { interfaceSettings() })
    add(box,button(t("Storage & downloads","حافظه و دانلودها")) { files.storage() })
    add(box,button(t("Sounds & alerts","صدا و اعلان‌ها")) { alerts() })
    add(box,button(t("Speech voices","صداهای گفتار (TTS)")) { speechVoiceSettings() })
    add(box,button(t("What's new","تغییرات نسخه‌ها")+" · 2.3.2") {
        page(t("What's new","تغییرات نسخه‌ها")) { settings() }
        val history=body()
        add(history,button(t("Choose speech voice","انتخاب صدای گفتار")) { speechVoiceSettings() })
        for((version,note) in listOf(
            "2.3.2" to t("New selectable TTS voices with Pocket-TTS ONNX: Female (default), Male, bilingual Khadijah (FA/EN), and Seyed Mohamad (Fake). Piper has been retired.","صداهای جدید گفتار (TTS) با موتور سبک Pocket-TTS ONNX: زن (پیش‌فرض)، مرد، خدیجه دوزبانه (FA/EN) و سیدمحمد (Fake). موتور قدیمی Piper حذف شد."),
            "2.7.4" to t("Resumable transfers, voice and streaming controls, chat drafts, games and music","ادامهٔ انتقال فایل، کنترل تماس و پخش، پیش‌نویس چت، بازی‌ها و موسیقی"),
            "2.7.3" to t("Chat media, server controls, themes and notification preferences","رسانه‌های چت، مدیریت سرور، تم‌ها و تنظیمات اعلان"),
            "2.7.2" to t("Update progress and resume","پیشرفت و ادامهٔ دانلود آپدیت"),
            "2.7.1" to t("New server and chat navigation","طراحی تازهٔ سرورها و چت"),
            "2.7.0" to t("Native Android client","نسخهٔ بومی اندروید"))) {
                add(history,text(version,18,LILAC));add(history,text(note))
        }
        previousChanges(history)
    })
    add(box,button(t("Import Android 2.6.4 data","بازیابی اطلاعات اندروید ۲.۶.۴")) { maybeImportLegacy(true) })
    val notifications=NotificationStore(this)
    val enabled = notifications.prefs.getBoolean("enabled",false)
    add(box,button(if (enabled) t("Disable notifications","خاموش کردن اعلان‌ها") else t("Enable notifications","فعال کردن اعلان‌ها")) {
        val change = { task {
            if(enabled) {
                request("/notifications/devices",Obj(),"DELETE")
                DorhamNotificationService.reset(this)
            } else {
                val id = notifications.prefs.getString("deviceId",null) ?: uuid().also { notifications.prefs.edit().putString("deviceId",it).apply() }
                val generation = notifications.prefs.getLong("sessionGeneration",0)
                val result = request("/notifications/devices",obj("installationId" to id,"resetQueue" to false))
                withContext(Dispatchers.IO) {
                    notifications.save(result.str("credential"),BASE,me.str("id"),me.str("language"),generation)
                }
                syncAlertPolicy()
                DorhamNotificationService.resume(this)
            }
            settings()
        } }
        if(!enabled && android.os.Build.VERSION.SDK_INT>=33) permission(android.Manifest.permission.POST_NOTIFICATIONS,change) else change()
    })
    add(box,button(t("Switch connection","تغییر مسیر اتصال")) { switchRoute() })
    add(box,CheckBox(this).apply {
        text=t("Check automatically and download on unmetered networks","بررسی خودکار و دانلود روی اینترنت بدون محدودیت حجم")
        setTextColor(INK)
        isChecked=prefs.getBoolean("autoUpdate",true)
        setOnCheckedChangeListener { _,v-> updater.setEnabled(v) }
    })
    add(box,button(t("Check for updates","بررسی به‌روزرسانی")) { updater.checkForUpdate() })
    if(!me.flag("instanceAdmin") && !me.flag("guest"))add(box,button(t("Administrator setup","فعال‌سازی مدیریت")) {
        prompt(t("One-time setup code","کد یک‌بارمصرف مدیر"),secret=true) { code->mutate("/admin/claim",obj("secret" to code)) }
    })
    if(me.flag("instanceAdmin"))add(box,button(t("Administration","مدیریت")) { admin() })
    add(box,button(t("Sign out","خروج"),0xff512a34.toInt()) { confirm(t("Sign out?","خارج شوید؟")) {
        task {
            calls.close()
            live?.stop()
            try { withContext(Dispatchers.IO) { api.logout() } } finally { reset() }
        }
    } })
}
