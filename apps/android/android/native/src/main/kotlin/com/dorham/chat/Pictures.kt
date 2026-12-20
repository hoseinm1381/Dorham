package com.dorham.chat

import android.app.AlertDialog
import android.graphics.*
import android.widget.*
import java.io.ByteArrayOutputStream
import java.io.File
import java.nio.ByteBuffer
import kotlinx.coroutines.*

internal val publicPictures=android.util.LruCache<String,Bitmap>(40)
internal val thumbs=object:android.util.LruCache<String,Bitmap>(16*1024*1024) {
    override fun sizeOf(key:String,value:Bitmap)=value.byteCount
}
internal fun Obj.extension()=str("name").substringAfterLast('.').lowercase()
internal fun Obj.video()=extension() in listOf("mp4","webm","mov","m4v","mkv")
internal fun Obj.image()=extension() in listOf("jpg","jpeg","png","webp","gif")
private val pictureWorkers=Dispatchers.IO.limitedParallelism(3)
private val picturePath=Regex("/(avatars/[0-9a-f-]{36}[.]webp|catalog/[0-9a-f-]{36}/[0-9a-f]{64})")

internal fun MainActivity.bindPicture(view:ImageView,path:String) {
    if(view.tag==path)return
    view.tag=path
    view.setImageDrawable(null)
    view.visibility=android.view.View.GONE
    if(!picturePath.matches(path))return
    if(offline && publicPictures.get(path)==null) { view.tag=null;return }
    val version=generation
    scope.launch {
        val image=publicPictures.get(path) ?: withContext(pictureWorkers) {
            try {
                val request=okhttp3.Request.Builder().url(api.origin+path).build()
                api.client.newCall(request).execute().use { response ->
                    if(!response.isSuccessful)return@use null
                    val source=requireNotNull(response.body).source()
                    if(source.request(2097153L))return@use null
                    decode(ImageDecoder.createSource(ByteBuffer.wrap(source.readByteArray())),320)
                }
            } catch(e:Exception) { null }
        }
        if(version!=generation || view.tag!=path)return@launch
        if(image==null) { view.tag=null;return@launch }
        publicPictures.put(path,image)
        view.setImageBitmap(image)
        view.visibility=android.view.View.VISIBLE
    }
}
internal fun MainActivity.portrait(parent:LinearLayout,path:String,label:String,size:Int=84) {
    if(!picturePath.matches(path))return
    val view=ImageView(this).apply {
        contentDescription=label
        scaleType=ImageView.ScaleType.FIT_CENTER
    }
    parent.addView(view,LinearLayout.LayoutParams(-1,dp(size)))
    bindPicture(view,path)
}

internal fun MainActivity.profileCard(user:Obj) {
    val box=column()
    val name=user.str("displayName")
    portrait(box,user.str("profileBanner"),name,100)
    box.addView(Face(this,76).apply { bind(name,user.str("avatar"),border=user.str("profileFrame")) },LinearLayout.LayoutParams(dp(76),dp(76)).apply { marginStart=dp(14);topMargin=dp(14) })
    val color=runCatching { Color.parseColor(user.str("profileAccent")) }.getOrDefault(LILAC)
    add(box,text(name+rankLabel(user),21,color))
    add(box,text("",13,MINT).apply { calls.bindPing(this,user.str("id")) })
    add(box,text("@"+user.str("username")+"  ·  "+user.str("status"),15,SUB))
    if(user.str("bio").isNotBlank())add(box,text(user.str("bio")))
    portrait(box,user.str("profileBadge"),name,36)
    for(tag in user.rows("tags"))add(box,text(tag.str("name"),14,LILAC))
    box.setBackgroundColor(PANEL)
    val dialog=AlertDialog.Builder(this).setView(ScrollView(this).apply { addView(box) })
        .setNegativeButton(android.R.string.cancel,null)
    if(user.str("id")!=me.str("id") && user.str("kind")!="music")dialog.setPositiveButton(t("Message","پیام")) { _,_->
        task {
            pendingConversation=request("/dms",obj("userId" to user.str("id"))).str("id")
            loadHome()
        }
    }
    activeDialog=dialog.show()
}

private fun decode(source:ImageDecoder.Source, limit:Int):Bitmap =
    ImageDecoder.decodeBitmap(source) { decoder, info, _ ->
        val size=info.size
        require(size.width.toLong()*size.height<=100_000_000L)
        val factor=maxOf(size.width,size.height).toDouble()/limit
        if(factor>1)decoder.setTargetSize((size.width/factor).toInt().coerceAtLeast(1),(size.height/factor).toInt().coerceAtLeast(1))
        decoder.allocator=ImageDecoder.ALLOCATOR_SOFTWARE
    }

internal fun MainActivity.previewImage(file:Obj) = task {
    val screenId=generation
    val account=me.str("id")
    val disk=files.disk(account)
    val picture=withContext(Dispatchers.IO) {
        val size=file.str("size").toLong()
        require(size in 1..FILE_LIMIT)
        val id=attachmentId(file.str("id"))
        val cached=disk.lookup(id,size=size)
        if(cached!=null)decode(ImageDecoder.createSource(cached),1600)
        else {
            check(!offline)
            val temp=File.createTempFile("photo-",".tmp",cacheDir)
            try {
                api.client.newCall(files.authenticated("/attachments/$id/download").build()).execute().use { response ->
                    check(response.isSuccessful)
                    val body=requireNotNull(response.body)
                    require(body.contentLength()==size)
                    temp.outputStream().use { output->check(body.byteStream().copyTo(output)==size) }
                }
                val result=decode(ImageDecoder.createSource(temp),1600)
                if(account==me.str("id"))runCatching { disk.store(id,false,size) { out->temp.inputStream().use { it.copyTo(out) } } }
                result
            } finally { temp.delete() }
        }
    }
    if(screenId==generation)imageDialog(picture,file)
}
internal fun MainActivity.imageDialog(picture:Bitmap,file:Obj?=null) {
    val dialog=android.app.Dialog(this,android.R.style.Theme_Black_NoTitleBar_Fullscreen)
    val panel=column()
    val image=ImageView(this).apply { setImageBitmap(picture);scaleType=ImageView.ScaleType.FIT_CENTER }
    mediaGestures(image) { image.scaleX=1f;image.scaleY=1f;image.translationX=0f;image.translationY=0f }
    add(panel,FrameLayout(this).apply { addView(image,FrameLayout.LayoutParams(-1,-1)) },true)
    val controls=row()
    for(factor in listOf(.67f,1.5f))add(controls,button(if(factor<1)"−" else "+") {
        image.scaleX=(image.scaleX*factor).coerceIn(1f,6f);image.scaleY=image.scaleX
        image.translationX=0f;image.translationY=0f
    },true)
    if(file!=null)add(controls,button(t("Save","ذخیره")) { files.save(file) },true)
    add(controls,button(t("Close","بستن")) { dialog.dismiss() },true)
    add(panel,controls)
    activeDialog=dialog;dialog.setContentView(panel);dialog.show()
}
internal fun MainActivity.inlinePicture(parent:LinearLayout,file:Obj) {
    val account=me.str("id")
    val key=account+file.str("id")
    val token=generation
    val view=ImageView(this).apply {
        scaleType=ImageView.ScaleType.FIT_START
        visibility=android.view.View.GONE
        contentDescription=file.str("name")
        setOnClickListener { previewImage(file) }
    }
    parent.addView(view,LinearLayout.LayoutParams(-1,dp(160)))
    scope.launch {
        val image=thumbs.get(key) ?: withContext(pictureWorkers) {
            if(token!=generation || view.parent==null)return@withContext null
            runCatching {
                val id=attachmentId(file.str("id"))
                val disk=files.disk(account)
                val cached=disk.lookup(id,true) ?: disk.lookup(id,size=file.str("size").toLongOrNull())
                if(cached!=null)return@runCatching decode(ImageDecoder.createSource(cached),480)
                if(offline || withContext(Dispatchers.Main) { calls.pauseFiles() })return@runCatching null
                val preview=api.call("/attachments/$id/preview",obj("requestId" to uuid())).str("path")
                require(preview.startsWith("/api/v1/attachments/$id/media?media_ticket="))
                val call=api.mediaRequest(preview.removePrefix("/api/v1")+"&thumbnail=1").build()
                api.client.newCall(call).execute().use { res ->
                    require(res.isSuccessful)
                    val stream=requireNotNull(res.body).source()
                    require(!stream.request(2097153))
                    val bytes=stream.readByteArray()
                    val bitmap=decode(ImageDecoder.createSource(ByteBuffer.wrap(bytes)),480)
                    if(account==me.str("id"))runCatching { disk.store(id,true,bytes.size.toLong()) { it.write(bytes) } }
                    bitmap
                }
            }.getOrNull()
        } ?: return@launch
        if(generation!=token || me.str("id")!=account)return@launch
        thumbs.put(key,image);view.setImageBitmap(image);view.visibility=android.view.View.VISIBLE
    }
}

private fun MainActivity.uploadAvatar(server:String?=null,source:()->ImageDecoder.Source) = task {
    withContext(Dispatchers.IO) {
        val bitmap=decode(source(),1024)
        val side=minOf(bitmap.width,bitmap.height)
        val left=(bitmap.width-side)/2
        val top=(bitmap.height-side)/2
        val square=Bitmap.createBitmap(128,128,Bitmap.Config.ARGB_8888)
        Canvas(square).drawBitmap(bitmap,Rect(left,top,left+side,top+side),Rect(0,0,128,128),Paint(Paint.FILTER_BITMAP_FLAG))
        val buffer=ByteArrayOutputStream()
        check(square.compress(Bitmap.CompressFormat.WEBP,85,buffer))
        api.uploadPicture(buffer.toByteArray(),server)
    }
    if(server==null && me.str("avatar").startsWith("/catalog/"))request("/features/profile",obj("kind" to "avatar","value" to ""),"PUT")
    loadHome()
}

internal fun MainActivity.appearance(server:Obj?=null) {
    val sid=server?.str("id")
    page(if(server==null)t("Appearance","ظاهر پروفایل") else t("Server icon","تصویر سرور")) {
        if(server==null)settings() else manageServer(server)
    }
    val box=body()
    val version=generation
    add(box,button(t("Choose a photo","انتخاب از گالری"),PRIMARY) {
        files.choose("image/*") { uri ->
            if(version==generation)uploadAvatar(sid) {
                require(uri.authority!=packageName+".fileprovider")
                require(contentResolver.getType(uri) in listOf("image/jpeg","image/png","image/webp"))
                contentResolver.openAssetFileDescriptor(uri,"r")?.use { require(it.length in 1..25*1024*1024L) }
                ImageDecoder.createSource(contentResolver,uri)
            }
        }
    })
    assets.list("").orEmpty().filter { it.endsWith(".webp") }.chunked(4).forEach { group ->
        val line=row()
        for(name in group) {
            val photo=ImageButton(this).apply {
                contentDescription=name.substringBeforeLast('.')
                setBackgroundColor(PANEL)
                scaleType=ImageView.ScaleType.FIT_CENTER
                setPadding(dp(6),dp(6),dp(6),dp(6))
                setOnClickListener { confirm(t("Use this picture?","این تصویر انتخاب شود؟")) {
                    uploadAvatar(sid) { ImageDecoder.createSource(assets,name) }
                } }
            }
            add(line,photo,true)
            photo.layoutParams.height=dp(68)
            scope.launch {
                val image=withContext(Dispatchers.IO) { runCatching { decode(ImageDecoder.createSource(assets,name),180) }.getOrNull() }
                if(version==generation)photo.setImageBitmap(image)
            }
        }
        add(box,line)
    }
    if(sid!=null) {
        add(box,button(t("Remove icon","برداشتن تصویر")) {
            confirm(t("Remove icon?","تصویر حذف شود؟")) { mutate("/servers/$sid/icon",Obj(),"DELETE") }
        })
        return
    }
    task {
        val catalog=request("/features?platform=android&version=2.7.4&compatibility=1")
        if(version!=generation)return@task
        for((kind,title) in listOf("avatar" to t("Avatar","تصویر"),"badge" to t("Badge","نشان"),"banner" to t("Banner","بنر"),"frame" to t("Frame","قاب"))) {
            val options=catalog.rows("catalog").filter { it.str("kind")==kind && it.flag("active") && it.flag("usable") && it.str("serverId").isEmpty() }
            fun set(value:String)=mutate("/features/profile",obj("kind" to kind,"value" to value),"PUT")
            if(options.isNotEmpty())add(box,button(title) {
                choices(title,options.map { item -> item.str("label") to { set(item.str("id")) } }+listOf(t("Clear","پاک کردن") to { set("") }))
            })
        }
        if(catalog.child("grants").has("profilePlus"))add(box,button(t("Accent","رنگ پروفایل")) {
            prompt("#RRGGBB",me.str("profileAccent")) { color ->
                if(Regex("#[0-9a-fA-F]{6}").matches(color))mutate("/features/profile",obj("kind" to "accent","value" to color),"PUT")
                else notice(t("Invalid color","رنگ نامعتبر است"))
            }
        })
        if(catalog.rows("voices").isNotEmpty()) {
            add(box,text(t("AI voices send selected messages to the speech provider.","صدای هوش مصنوعی متن پیام انتخاب‌شده را برای سرویس گفتار می‌فرستد.")))
            add(box,button(t("Speech voice","صدای گفتار")) {
                choices(t("Voice","صدا"),(listOf(obj("id" to "standard","label" to t("Standard","معمولی")))+catalog.rows("voices")).map { voice ->
                    voice.str("label") to { mutate("/features/speech",obj("voice" to voice.str("id")),"PUT") }
                })
            })
        }
    }
}

internal fun MainActivity.speechVoiceSettings() {
    page(t("Speech voices","صداهای گفتار (TTS)")) { settings() }
    val box=body()
    add(box,text(t("Choose how Dorham reads your /tts messages. English words inside Persian messages are automatically spoken smoothly by Khadijah.","انتخاب کنید دورهم پیام‌های /tts شما را با چه صدایی بخواند. کلمات انگلیسی داخل پیام‌های فارسی به‌طور خودکار با صدای خدیجه خوانده می‌شوند.")))
    val active=catalog.str("selectedSpeechVoice").ifEmpty { if(catalog.bool("plusSelected")) "plus" else "female" }
    val fallback=listOf(
        obj("id" to "female","label" to "Female","labelFa" to "زن","description" to "Natural Persian voice (default)","descriptionFa" to "صدای طبیعی فارسی (پیش‌فرض)","default" to true),
        obj("id" to "male","label" to "Male","labelFa" to "مرد","description" to "Clear broadcast-style Persian voice","descriptionFa" to "صدای مردانه و واضح فارسی"),
        obj("id" to "khadijah","label" to "Khadijah","labelFa" to "خدیجه","description" to "Bilingual Persian & English voice","descriptionFa" to "صدای دوزبانه فارسی و انگلیسی","badge" to "FA/EN"),
        obj("id" to "seyed_mohamad","label" to "Seyed Mohamad","labelFa" to "سیدمحمد","description" to "Cloned friend voice · just for fun","descriptionFa" to "صدای کلون‌شده دوستان · برای شوخی","badge" to "Fake")
    )
    val voices=catalog.rows("speechVoices").ifEmpty { fallback + catalog.rows("voices") }
    for(voice in voices) {
        val id=voice.str("id")
        val badge=voice.str("badge").ifEmpty { if(voice.bool("default")) t("Default","پیش‌فرض") else "" }
        val baseTitle=if(fa && voice.str("labelFa").isNotEmpty()) voice.str("labelFa") else voice.str("label")
        val label=(if(active==id) "✓ " else "")+baseTitle+(if(badge.isNotEmpty()) " [$badge]" else "")
        val desc=if(fa && voice.str("descriptionFa").isNotEmpty()) voice.str("descriptionFa") else voice.str("description")
        add(box,button(label) {
            mutate("/features/speech",obj("voice" to id),"PUT")
        })
        if(desc.isNotEmpty()) add(box,text(desc,12))
    }
    if(active=="plus") {
        add(box,text(t("AI voices send selected messages to the speech provider.","صدای هوش مصنوعی متن پیام انتخاب‌شده را برای سرویس گفتار می‌فرستد."),12))
    }
}


/** Keep the media within its frame while panning and reset the transform on double tap. */
internal fun MainActivity.mediaGestures(view:android.view.View,onTap:()->Unit) {
    fun clamp() {
        val x=view.width*(view.scaleX-1)/2f
        val y=view.height*(view.scaleY-1)/2f
        view.translationX=view.translationX.coerceIn(-x,x)
        view.translationY=view.translationY.coerceIn(-y,y)
    }
    val zoom=android.view.ScaleGestureDetector(this,object:android.view.ScaleGestureDetector.SimpleOnScaleGestureListener() {
        override fun onScale(d:android.view.ScaleGestureDetector):Boolean {
            view.scaleX=(view.scaleX*d.scaleFactor).coerceIn(1f,6f)
            view.scaleY=view.scaleX
            clamp()
            return true
        }
    })
    view.setOnClickListener { onTap() }
    val gestures=android.view.GestureDetector(this,object:android.view.GestureDetector.SimpleOnGestureListener() {
        override fun onDown(event:android.view.MotionEvent)=true
        override fun onSingleTapConfirmed(event:android.view.MotionEvent)=view.performClick()
        override fun onDoubleTap(event:android.view.MotionEvent):Boolean {
            view.scaleX=if(view.scaleX>1f)1f else 2f
            view.scaleY=view.scaleX
            clamp()
            return true
        }
        override fun onScroll(first:android.view.MotionEvent?,event:android.view.MotionEvent,dx:Float,dy:Float):Boolean {
            if(zoom.isInProgress || event.pointerCount!=1 || view.scaleX<=1f)return false
            view.translationX-=dx*view.scaleX
            view.translationY-=dy*view.scaleY
            clamp()
            return true
        }
    })
    view.setOnTouchListener { _,event->zoom.onTouchEvent(event);gestures.onTouchEvent(event);true }
}
