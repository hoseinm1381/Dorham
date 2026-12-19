package com.dorham.chat

import android.app.Activity
import android.app.AlertDialog
import android.widget.*
import android.provider.MediaStore
import android.provider.DocumentsContract
import android.content.ContentValues
import android.graphics.Bitmap
import android.graphics.ImageDecoder
import kotlinx.coroutines.sync.withPermit
import android.content.Intent
import android.net.Uri
import android.provider.OpenableColumns
import kotlinx.coroutines.*
import java.io.*

internal class Transfers(private val host:MainActivity) {
    private var picker: ((Uri)->Unit)? = null
    private var file: Obj?=null
    private var owner=""
    var shared: Uri?=null
    private var recovery:Pair<Int,List<String>>?=null
    fun exportCodes(codes:List<String>) {
        if(codes.isEmpty())return
        recovery=host.generation to codes
        host.startActivityForResult(Intent(Intent.ACTION_CREATE_DOCUMENT).apply {
            type="text/plain"
            addCategory(Intent.CATEGORY_OPENABLE)
            putExtra(Intent.EXTRA_TITLE,"dorham-recovery-codes.txt")
        },43)
    }
    fun choose(mime:String="*/*",accept:(Uri)->Unit) {
        picker=accept
        host.startActivityForResult(Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
            type=mime
            addCategory(Intent.CATEGORY_OPENABLE)
        },40)
    }

    private var batchPicker:Pair<Int,(Uri)->Unit>?=null
    fun chooseMany(remaining:Int,accept:(Uri)->Unit) {
        if(remaining<=0) { host.notice(host.t("Four files per message","حداکثر چهار فایل برای هر پیام"));return }
        fun pick(gallery:Boolean) {
            batchPicker=remaining.coerceAtMost(4) to accept
            host.startActivityForResult(Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
                type="*/*"
                addCategory(Intent.CATEGORY_OPENABLE)
                putExtra(Intent.EXTRA_ALLOW_MULTIPLE,true)
                if(gallery)putExtra(Intent.EXTRA_MIME_TYPES,arrayOf("image/*","video/*"))
            },45)
        }
        host.choices(host.t("Add attachments","افزودن پیوست"),listOf(
            host.t("Photos & videos","عکس‌ها و ویدئوها") to { pick(true) },
            host.t("Files","فایل‌ها") to { pick(false) },
            host.t("Daily upload usage","مصرف آپلود روزانه") to { showQuota() }))
    }
    private fun downloadTree():String? {
        val prefs=host.prefs
        val current=prefs.getString("downloadTree",null)
        if(current!=null || prefs.contains("downloadMode"))return current
        val old=host.getSharedPreferences("dorham-downloads",0).getString("folder",null) ?: return null
        val valid=host.contentResolver.persistedUriPermissions.any { it.uri.toString()==old && it.isWritePermission }
        if(valid)prefs.edit().putString("downloadTree",old).apply()
        return old.takeIf { valid }
    }
    fun save(attachment:Obj) {
        val tree=downloadTree()
        if(tree==null && host.prefs.getString("downloadMode",null)=="downloads") {
            saveInCollection(attachment,false)
            return
        }
        if(tree!=null) {
            enqueue(attachment.str("name")) { job ->
                val root=Uri.parse(tree)
                val parent=DocumentsContract.buildDocumentUriUsingTree(root,DocumentsContract.getTreeDocumentId(root))
                val target=requireNotNull(DocumentsContract.createDocument(host.contentResolver,parent,"application/octet-stream",attachment.str("name").substringAfterLast('/')))
                try { stream(attachment,target,job) }
                catch(e:Exception) { runCatching { DocumentsContract.deleteDocument(host.contentResolver,target) };throw e }
            }
            return
        }
        owner=host.me.str("id")
        file=attachment
        host.startActivityForResult(Intent(Intent.ACTION_CREATE_DOCUMENT).apply {
            type="application/octet-stream"
            addCategory(Intent.CATEGORY_OPENABLE)
            putExtra(Intent.EXTRA_TITLE,attachment.str("name").substringAfterLast('/'))
        },41)
    }
    fun result(code:Int,status:Int,intent:Intent?) {
        val uri=intent?.data?.takeIf { it.scheme=="content" && status==Activity.RESULT_OK }

        if(code==45) {
            val selection=batchPicker ?: return
            batchPicker=null
            if(status!=Activity.RESULT_OK)return
            val picked=linkedSetOf<Uri>()
            uri?.let { picked.add(it) }
            intent?.clipData?.let { clip->
                for(i in 0 until clip.itemCount) {
                    val value=clip.getItemAt(i).uri ?: continue
                    if(value.scheme=="content" && value.authority!=host.packageName+".fileprovider")picked.add(value)
                    if(picked.size>selection.first)break
                }
            }
            if(picked.size>selection.first)host.notice(host.t("Four files per message","حداکثر چهار فایل برای هر پیام"))
            picked.take(selection.first).forEach(selection.second)
        }
        if(code==44 && uri!=null) {
            runCatching {
                host.contentResolver.takePersistableUriPermission(uri,Intent.FLAG_GRANT_WRITE_URI_PERMISSION or ((intent?.flags ?: 0) and Intent.FLAG_GRANT_READ_URI_PERMISSION))
                host.prefs.edit().putString("downloadTree",uri.toString()).putString("downloadMode","tree").apply()
            }.onFailure { host.notice(host.t("Folder unavailable","پوشه در دسترس نیست")) }
        }
        if(code==43) {
            val saved=recovery
            recovery=null
            if(uri==null || saved==null || saved.first!=host.generation)return
            host.task {
                withContext(Dispatchers.IO) {
                    requireNotNull(host.contentResolver.openOutputStream(uri,"wt")).bufferedWriter().use {
                        it.write(saved.second.joinToString("\n"))
                    }
                }
                host.notice(host.t("Keep this file private","این فایل را خصوصی نگه دارید"))
            }
        }
        if(code==40) {
            val accept=picker;picker=null
            if(uri!=null)accept?.invoke(uri)
        }
        if(code==41) {
            val selected=file;file=null
            if(uri==null || selected==null || owner!=host.me.str("id"))return
            enqueue(selected.str("name")) { stream(selected,uri,it) }
        }
    }

    private inner class Transfer(val name:String,val user:String,val upload:PendingUpload?=null) {
        @Volatile var paused=false
        @Volatile var cancelled=false
        var waiting=false
        var percent=0
        var status=""
        var saved:Obj?=null
        suspend fun checkpoint(network:Boolean=true) {
            withContext(Dispatchers.Main.immediate) {
                while(!cancelled && user==host.me.str("id")) {
                    val pressure=network && host.calls.pauseFiles()
                    if(waiting!=pressure) { waiting=pressure;refresh?.invoke() }
                    if(!pressure && !paused)return@withContext
                    delay(200)
                }
                throw CancellationException()
            }
        }
        suspend fun progress(offset:Long,size:Long) {
            val p=(offset*100/size).toInt()
            withContext(Dispatchers.Main.immediate) {
                if(percent!=p) { percent=p;refresh?.invoke() }
            }
        }
    }
    private val transfers=mutableListOf<Transfer>()
    private val slots=kotlinx.coroutines.sync.Semaphore(1)
    private var dialog:AlertDialog?=null
    private var refresh:(()->Unit)?=null
    private val pending=linkedMapOf<String,PendingUpload>()
    private var uploadReceiver:Pair<String,(String,String)->Unit>?=null
    private var uploadGeneration=-1
    private var restoring:Job?=null
    private var restored=false
    private var reviewingChat=""
    private var lastQuotaWarning=""
    fun uploading(conversation:String)=reviewingChat==conversation || reviews.any { it.conversation==conversation } ||
        transfers.any { it.upload?.conversation==conversation && it.status.isEmpty() && !it.cancelled }
    fun hasActive()=reviewing || transfers.any { it.status.isEmpty() && !it.cancelled }
    internal fun disk(account:String)=MediaDisk(File(host.cacheDir,"dorham-transfers"),host.api.origin,account) {
        host.prefs.getInt("diskMediaMiB",100).coerceIn(25,500)*1024L*1024L
    }
    private fun ledger(account:String)=UploadLedger(File(host.noBackupFilesDir,"upload-snapshots"),account)

    fun bindUploads(conversation:String,done:(String,String)->Unit) {
        uploadReceiver=conversation to done
        uploadGeneration=host.generation
        restore()
        deliver()
    }
    fun ackUpload(conversation:String,id:String) {
        val item=pending.values.find { it.ready && it.conversation==conversation && it.id==id } ?: return
        val owner=host.me.str("id")
        pending.remove(item.key)
        host.scope.launch(Dispatchers.IO) {
            // Wait for the draft's asynchronous SharedPreferences write before forgetting the receipt.
            if(host.prefs.edit().commit())ledger(owner).discard(item)
        }
    }
    private fun deliver() {
        val (conversation,done)=uploadReceiver ?: return
        if(host.generation!=uploadGeneration)return
        for(item in pending.values.toList())if(item.ready && item.conversation==conversation)done(item.id,item.name)
    }
    private fun restore() {
        if(restored || restoring?.isActive==true)return
        val owner=host.me.str("id")
        if(owner.isBlank())return
        restoring=host.scope.launch {
            try {
                val rows=withContext(Dispatchers.IO) { ledger(owner).entries() }
                if(host.me.str("id")!=owner)return@launch
                restored=true
                rows.forEach { pending.putIfAbsent(it.key,it) }
                deliver()
                refresh?.invoke()
            } catch(e:Exception) { if(e !is CancellationException)host.problem(e) }
        }
    }
    suspend fun importUpload(conversation:String,draft:Obj,source:File) {
        val owner=host.me.str("id")
        val item=withContext(Dispatchers.IO) {
            val store=ledger(owner)
            val rid=draft.str("requestId").ifBlank { uuid() }
            store.entries().firstOrNull { it.requestId==rid } ?: source.inputStream().use {
                store.stage(conversation,draft.str("name").ifBlank { draft.child("file").str("name") },it,rid,draft.child("reserved").str("id"))
            }
        }
        withContext(Dispatchers.Main.immediate) {
            if(host.me.str("id")==owner) { pending[item.key]=item;refresh?.invoke() }
        }
    }
    suspend fun importMedia(id:String,source:File) {
        val owner=host.me.str("id")
        require(owner.isNotBlank())
        if(id.substringBefore(':') !in listOf("thumb","full","file"))return
        withContext(Dispatchers.IO) {
            disk(owner).store(attachmentId(id.substringAfter(':')),id.startsWith("thumb:"),source.length()) { out ->
                source.inputStream().use { it.copyTo(out) }
            }
        }
    }
    private fun enqueue(name:String,upload:PendingUpload?=null,work:suspend (Transfer)->Unit) {
        val item=Transfer(name,host.me.str("id"),upload)
        if(transfers.size>=32)transfers.firstOrNull { it.status.isNotEmpty() }?.let { transfers.remove(it) }
        transfers.add(item)
        if(!reviewing)queue()
        host.scope.launch {
            try {
                slots.withPermit {
                    item.checkpoint(upload!=null)
                    work(item)
                    item.percent=100
                    item.status=host.t("Done","تمام شد")
                }
            } catch(e:Exception) {
                item.status=if(e is CancellationException)host.t("Cancelled","لغو شد") else host.t("Failed","ناموفق")
                if(e is Refused && upload!=null && (e.status==404 || e.status==410)) {
                    host.notice(host.t("Upload expired. Resume to reserve again.","زمان آپلود تمام شد. برای رزرو دوباره ادامه را بزنید."))
                } else if(e !is CancellationException)host.problem(e)
            } finally {
                if(item.cancelled && upload!=null && item.user==host.me.str("id") && isActive)cancelUpload(upload)
                refresh?.invoke()
            }
        }
    }
    private fun cancelUpload(item:PendingUpload) {
        val owner=host.me.str("id")
        pending.remove(item.key)
        refresh?.invoke()
        host.scope.launch {
            try { withContext(Dispatchers.IO) { ledger(owner).cancel(host.api,item) } }
            catch(e:Exception) {
                if(owner==host.me.str("id") && e !is CancellationException) {
                    pending[item.key]=item
                    host.problem(e)
                }
            } finally { refresh?.invoke() }
        }
    }
    private fun startUpload(item:PendingUpload) {
        if(transfers.any { it.upload?.key==item.key && it.status.isBlank() })return
        enqueue(item.name,item) { job->
            ledger(job.user).send(host.api,item) { n->job.progress(n,item.size);job.checkpoint() }
            if(!job.cancelled && job.user==host.me.str("id")) {
                deliver()
                warnQuota(job.user)
            }
        }
    }
    fun clearAccount() {
        val uid=host.me.str("id")
        if(uid.isEmpty())return
        transfers.forEach { it.cancelled=true }
        reviewJob?.cancel()
        ledger(uid).clear()
        disk(uid).clear()
        host.prefs.edit().apply {
            host.prefs.all.keys.filter { it.startsWith("saved.$uid.") }.forEach { remove(it) }
        }.apply()
    }
    fun reset() {
        transfers.clear();dialog?.dismiss();picker=null;batchPicker=null;file=null;shared=null
        pending.clear();uploadReceiver=null;restoring?.cancel();restored=false
        reviews.clear();reviewing=false;reviewingChat="";reviewJob?.cancel();lastQuotaWarning=""
    }
    fun queue():Unit=with(host) {
        restore()
        if(dialog?.isShowing==true) { refresh?.invoke();return@with }
        val list=column()
        val window=AlertDialog.Builder(this).setTitle(t("Transfers","انتقال فایل‌ها")).setView(ScrollView(this).apply { addView(list) })
            .setNegativeButton(t("Hide","پنهان کردن"),null).create()
        dialog=window;activeDialog=window
        refresh={
            list.removeAllViews()
            if(transfers.isEmpty() && pending.isEmpty())add(list,text(t("No transfers","بدون انتقال")))
            for(item in pending.values.toList()) {
                if(transfers.any { it.upload?.key==item.key && it.status.isBlank() })continue
                val destination=entries().find { it.id==item.conversation }
                add(list,text((destination?.title ?: "")+" · "+item.name,14))
                val controls=row()
                if(!item.ready)add(controls,button(t("Resume upload","ادامهٔ آپلود")) { startUpload(item) },true)
                if(destination!=null)add(controls,button(t("Open chat","باز کردن گفتگو")) {
                    window.dismiss()
                    if(current==item.conversation)deliver() else chat(destination)
                },true)
                add(controls,button(t("Cancel","لغو")) { confirm(t("Discard upload?","آپلود حذف شود؟")) { cancelUpload(item) } },true)
                add(list,controls)
            }
            for(item in transfers.toList()) {
                if(item.status.isNotBlank() && item.upload!=null && pending.containsKey(item.upload.key))continue
                val label=if(item.waiting && item.status.isBlank())t("Waiting for voice bandwidth","در انتظار آزاد شدن پهنای باند تماس") else item.status
                add(list,text(item.name+" · "+item.percent+"% "+label,14))
                add(list,ProgressBar(this,null,android.R.attr.progressBarStyleHorizontal).apply { max=100;progress=item.percent })
                val controls=row()
                if(item.status.isEmpty() && !item.cancelled) {
                    add(controls,button(if(item.paused)t("Resume","ادامه") else t("Pause","توقف")) { item.paused=!item.paused;refresh?.invoke() },true)
                    add(controls,button(t("Cancel","لغو")) { item.cancelled=true;refresh?.invoke() },true)
                } else {
                    item.saved?.let { attachment->add(controls,button(t("Open saved file","باز کردن فایل ذخیره‌شده")) { openSaved(attachment) },true) }
                    add(controls,button(t("Dismiss","بستن")) { transfers.remove(item);refresh?.invoke() },true)
                }
                add(list,controls)
            }
        }
        window.setOnDismissListener { if(dialog===window){ refresh=null;dialog=null } }
        refresh?.invoke()
        window.show()
    }

    private suspend fun stream(item:Obj,uri:Uri,job:Transfer) {
        val id=attachmentId(item.str("id"))
        val size=item.str("size").toLong()
        require(size in 1..FILE_LIMIT)
        val cache=disk(job.user)
        withContext(Dispatchers.IO) {
            val available=cache.lookup(id,size=size)
            val file=available ?: cache.part(id)
            try {
                if(available==null) {
                    cache.ensureDir()
                    val tagFile=cache.etag(id)
                    var tag=if(tagFile.isFile)tagFile.readText().trim() else ""
                    if(!tag.matches(Regex("\"[0-9a-f]{64}\"")) || file.length()>size) {
                        file.delete();tagFile.delete();tag=""
                    }
                    val progress=java.security.MessageDigest.getInstance("SHA-256")
                    if(file.exists())file.inputStream().use { input->
                        val buf=ByteArray(65536)
                        while(true) { val n=input.read(buf);if(n<0)break;progress.update(buf,0,n) }
                    }
                    FileOutputStream(file,true).use { output->
                        var offset=file.length()
                        while(offset<size) {
                            job.checkpoint()
                            val end=minOf(size-1,offset+512*1024-1)
                            val request=authenticated("/attachments/$id/download").header("Range","bytes=$offset-$end")
                            if(tag.isNotEmpty())request.header("If-Range",tag)
                            host.api.client.newCall(request.build()).execute().use { response->
                                val actual=response.header("ETag").orEmpty()
                                if(tag.isNotEmpty() && actual.isNotEmpty() && actual!=tag) {
                                    file.delete();tagFile.delete()
                                    throw IOException("Attachment changed")
                                }
                                require(response.code==206 && response.header("Content-Range")=="bytes $offset-$end/$size" ||
                                    response.code==200 && offset==0L && end==size-1)
                                if(offset==0L && actual.matches(Regex("\"[0-9a-f]{64}\""))) {
                                    tag=actual
                                    tagFile.writeText(tag)
                                }
                                val bytes=requireNotNull(response.body).source().readByteArray(end-offset+1)
                                output.write(bytes)
                                progress.update(bytes)
                                offset+=bytes.size
                            }
                            job.progress(offset,size)
                        }
                    }
                    if(tag.isNotEmpty() && tag.trim('"')!=progress.digest().joinToString("") { "%02x".format(it) }) {
                        file.delete();tagFile.delete()
                        throw IOException("Invalid attachment")
                    }
                }
                job.checkpoint(false)
                check(file.length()==size)
                requireNotNull(host.contentResolver.openOutputStream(uri,"wt")).use { out->
                    file.inputStream().use { input->check(input.copyTo(out)==size) }
                }
                if(available==null && job.user==host.me.str("id") && !job.cancelled)runCatching { cache.publish(id,file) }
            } finally {
                if(available==null && (job.cancelled || file.length()>host.prefs.getInt("diskMediaMiB",100)*1024L*1024L)) {
                    file.delete();cache.etag(id).delete()
                }
                cache.trim()
            }
        }
        if(job.user!=host.me.str("id"))return
        runCatching { host.contentResolver.takePersistableUriPermission(uri,Intent.FLAG_GRANT_READ_URI_PERMISSION) }
        host.prefs.edit().putString("saved."+job.user+"."+id,uri.toString()).apply()
        job.saved=item
        host.notice(host.t("File saved","فایل ذخیره شد"))
    }
    private fun savedKey(item:Obj)="saved."+host.me.str("id")+"."+item.str("id")
    fun saved(item:Obj)=host.prefs.contains(savedKey(item))
    fun openSaved(item:Obj) {
        val path=host.prefs.getString(savedKey(item),null) ?: return
        val uri=Uri.parse(path)
        if(uri.scheme!="content" || uri.authority==host.packageName+".fileprovider")return
        runCatching {
            val type=android.webkit.MimeTypeMap.getSingleton().getMimeTypeFromExtension(item.extension())
                ?: host.contentResolver.getType(uri) ?: "*/*"
            host.startActivity(Intent(Intent.ACTION_VIEW).setDataAndType(uri,type)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION))
        }.onFailure { host.notice(host.t("Open in Files or Gallery","از برنامهٔ فایل‌ها یا گالری باز کنید")) }
    }
    private fun sizeLabel(count:Long)=android.text.format.Formatter.formatFileSize(host,count)
    fun describe(item:Obj):String {
        val expiry=item.str("expiresAt").toLongOrNull()
        val expired=!item.flag("available") || expiry!=null && expiry<=System.currentTimeMillis()
        return listOfNotNull(item.str("name"),item.str("size").toLongOrNull()?.let { sizeLabel(it) },
            when {
                expired->host.t("Expired or unavailable","منقضی یا ناموجود")
                expiry!=null->host.t("Expires ","انقضا ")+java.text.DateFormat.getDateTimeInstance(
                    java.text.DateFormat.SHORT,java.text.DateFormat.SHORT).format(java.util.Date(expiry))
                else->null
            }).joinToString(" · ")
    }
    fun gallery(item:Obj)=saveInCollection(item,true)
    private fun saveInCollection(item:Obj,gallery:Boolean) {
        enqueue(item.str("name")) { job ->
            val video=item.video()
            val collection=when {
                !gallery->MediaStore.Downloads.EXTERNAL_CONTENT_URI
                video->MediaStore.Video.Media.EXTERNAL_CONTENT_URI
                else->MediaStore.Images.Media.EXTERNAL_CONTENT_URI
            }
            val resolver=host.contentResolver
            val uri=requireNotNull(resolver.insert(collection,ContentValues().apply {
                put(MediaStore.MediaColumns.DISPLAY_NAME,item.str("name").substringAfterLast('/'))
                val fallback=if(!gallery)"application/octet-stream" else if(video)"video/mp4" else "image/jpeg"
                put(MediaStore.MediaColumns.MIME_TYPE,android.webkit.MimeTypeMap.getSingleton().getMimeTypeFromExtension(item.extension()) ?: fallback)
                val directory=when {
                    !gallery->android.os.Environment.DIRECTORY_DOWNLOADS
                    video->android.os.Environment.DIRECTORY_MOVIES
                    else->android.os.Environment.DIRECTORY_PICTURES
                }
                put(MediaStore.MediaColumns.RELATIVE_PATH,"$directory/Dorham")
                put(MediaStore.MediaColumns.IS_PENDING,1)
            }))
            try {
                stream(item,uri,job)
                resolver.update(uri,ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING,0) },null,null)
            } catch(e:Exception) { resolver.delete(uri,null,null);throw e }
        }
    }
    fun watch(item:Obj)=host.streamMovie(item,disk(host.me.str("id")))
    fun storage():Unit=with(host) {
        page(t("Storage & downloads","حافظه و دانلودها")) { settings() }
        val box=body()
        val usage=text("",14)
        add(box,usage)
        val history=entries().map { "history."+me.str("id")+"."+it.id }
        scope.launch {
            val media=disk(me.str("id"))
            val (bytes,stored)=withContext(Dispatchers.IO) { cache.size(history) to media.bytes() }
            usage.text=t("Messages","پیام‌ها")+" · "+android.text.format.Formatter.formatFileSize(this@with,bytes)+"\n"+
                t("Offline media","رسانهٔ آفلاین")+" · "+sizeLabel(stored)
        }
        add(box,button(t("Clear message cache","پاک کردن کش پیام‌ها")) {
            task { withContext(Dispatchers.IO) { history.forEach { cache.write(it,null) } };storage() }
        })
        add(box,button(t("Clear media cache","پاک کردن کش رسانه")) { thumbs.evictAll();publicPictures.evictAll()
            val media=disk(me.str("id"))
            task { withContext(Dispatchers.IO) { media.clear() };storage() } })
        add(box,button(t("Offline media limit","حد حافظهٔ رسانهٔ آفلاین")+" · "+prefs.getInt("diskMediaMiB",100)+" MiB") {
            choices("MiB",listOf(25,50,100,250,500).map { limit-> "$limit MiB" to {
                prefs.edit().putInt("diskMediaMiB",limit).apply()
                val media=disk(me.str("id"))
                task { withContext(Dispatchers.IO) { media.trim() };storage() }
            } })
        })
        add(box,button(t("Image cache limit","حد کش تصویر")) {
            choices("MiB",listOf(8,16,25,50,100).map { limit-> "$limit MiB" to {
                prefs.edit().putInt("thumbLimit",limit).apply();thumbs.resize(limit*1024*1024)
            } })
        })
        add(box,checkRow(t("Data saver","صرفه‌جویی اینترنت"),prefs.getBoolean("dataSaver",false)) { prefs.edit().putBoolean("dataSaver",it).apply() })
        add(box,button(t("Choose download folder","پوشهٔ دانلود")) {
            startActivityForResult(Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION or Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION),44)
        })
        add(box,button(t("Save to Downloads/Dorham","ذخیره در Downloads/Dorham")) {
            prefs.edit().remove("downloadTree").putString("downloadMode","downloads").apply()
            notice(t("Saved","ذخیره شد"))
        })
        add(box,button(t("Use system picker","انتخاب مسیر برای هر فایل")) {
            prefs.edit().remove("downloadTree").putString("downloadMode","picker").apply()
            notice(t("Saved","ذخیره شد"))
        })
        add(box,button(t("Transfers","انتقال‌ها")) { queue() })
        add(box,button(t("Daily upload usage","مصرف آپلود روزانه")) { showQuota() })
    }

    private val supportedExtensions=setOf("pdf","txt","md","csv","json","zip","7z","png","jpg","jpeg","webp","gif","mp3","ogg","wav","mp4","webm")
    private data class Review(val uri:Uri,val owner:String,val conversation:String)
    private val reviews=ArrayDeque<Review>()
    private var reviewing=false
    private var reviewJob:Job?=null
    private data class ImagePreview(val bytes:ByteArray,val bitmap:Bitmap)
    private fun compressed(uri:Uri):ImagePreview {
        val bitmap=ImageDecoder.decodeBitmap(ImageDecoder.createSource(host.contentResolver,uri)) { decoder,info,_->
            require(info.size.width.toLong()*info.size.height<=100000000)
            val side=maxOf(info.size.width,info.size.height)
            if(side>1920)decoder.setTargetSize(maxOf(1,info.size.width*1920/side),maxOf(1,info.size.height*1920/side))
            decoder.allocator=ImageDecoder.ALLOCATOR_SOFTWARE
        }
        val bytes=ByteArrayOutputStream().use { out->
            try { check(bitmap.compress(Bitmap.CompressFormat.JPEG,82,out));out.toByteArray() }
            finally { bitmap.recycle() }
        }
        val preview=ImageDecoder.decodeBitmap(ImageDecoder.createSource(java.nio.ByteBuffer.wrap(bytes))) { d,i,_ ->
            val side=maxOf(i.size.width,i.size.height)
            if(side>800)d.setTargetSize(maxOf(1,i.size.width*800/side),maxOf(1,i.size.height*800/side))
        }
        return ImagePreview(bytes,preview)
    }
    fun send(uri:Uri,conversation:String,done:(String,String)->Unit) {
        if(uri.scheme!="content" || uri.authority==host.packageName+".fileprovider")return
        if(uploadGeneration!=host.generation || uploadReceiver?.first!=conversation)bindUploads(conversation,done)
        reviews.add(Review(uri,host.me.str("id"),conversation))
        if(reviewJob?.isActive==true)return
        reviewJob=host.scope.launch {
            reviewing=true
            try {
                while(reviews.isNotEmpty()) {
                    val request=reviews.removeFirst()
                    if(request.owner!=host.me.str("id"))continue
                    reviewingChat=request.conversation
                    try { review(request) }
                    catch(e:CancellationException) { throw e }
                    catch(e:Exception) { host.problem(e) }
                }
            } finally {
                reviewingChat=""
                reviewing=false
                if(isActive && transfers.isNotEmpty())queue()
            }
        }
    }
    private suspend fun review(request:Review)=with(host) {
        val uri=request.uri
        val (original,size,compressed)=withContext(Dispatchers.IO) {
            val meta=contentResolver.query(uri,arrayOf(OpenableColumns.DISPLAY_NAME,OpenableColumns.SIZE),null,null,null)?.use {
                check(it.moveToFirst())
                it.getString(0).substringAfterLast('/').substringAfterLast('\\').trim() to if(it.isNull(1)) null else it.getLong(1)
            } ?: error("No document")
            val image=contentResolver.getType(uri) in listOf("image/jpeg","image/png","image/webp")
            Triple(meta.first,meta.second,if(image)runCatching { compressed(uri) }.getOrNull() else null)
        }
        if(request.owner!=me.str("id"))return@with
        var useCompressed=false
        if(compressed!=null) {
            val panel=column()
            val originalLabel=size?.let(::sizeLabel) ?: t("Unknown size","حجم نامشخص")
            add(panel,text(original,15))
            add(panel,ImageView(this).apply {
                setImageBitmap(compressed.bitmap);scaleType=ImageView.ScaleType.FIT_CENTER
                adjustViewBounds=true;maxHeight=dp(240)
                contentDescription=t("Compressed picture preview","پیش‌نمایش عکس فشرده")
            })
            add(panel,text(t("Original","اصلی")+" · "+originalLabel+"\n"+t("Compressed","فشرده")+" · "+sizeLabel(compressed.bytes.size.toLong())))
            val result=CompletableDeferred<Boolean?>()
            val preview=AlertDialog.Builder(this).setTitle(t("Image quality","کیفیت تصویر")).setView(ScrollView(this).apply { addView(panel) })
                .setPositiveButton(t("Compressed","فشرده")) { _,_->result.complete(true) }
                .setNegativeButton(t("Original","اصلی")) { _,_->result.complete(false) }
                .setNeutralButton(android.R.string.cancel,null)
                .setOnDismissListener { result.complete(null) }.show()
            activeDialog=preview
            try { useCompressed=result.await() ?: return@with } finally { preview.dismiss() }
        }
        if(!useCompressed && size!=null && size !in 1..FILE_LIMIT) {
            notice(t("Choose a non-empty file up to 100 MiB","فایل خالی نباشد و حداکثر ۱۰۰ مگابایت باشد"))
            return@with
        }
        if(request.owner!=me.str("id"))return@with
        val name=if(useCompressed)original.substringBeforeLast('.')+".jpg" else original
        if(name.substringAfterLast('.',"").lowercase() !in supportedExtensions) {
            notice(t("Unsupported file type","نوع فایل پشتیبانی نمی‌شود"))
            return@with
        }
        val item=withContext(Dispatchers.IO) {
            val input=if(useCompressed)requireNotNull(compressed).bytes.inputStream() else requireNotNull(contentResolver.openInputStream(uri))
            input.use { ledger(request.owner).stage(request.conversation,name,it) }
        }
        if(request.owner!=me.str("id"))return@with
        pending[item.key]=item
        startUpload(item)
    }
    internal fun authenticated(path:String)=host.api.mediaRequest(path)
    private fun quotaWarning(info:Obj)=when(info.quotaAlert()) {
        "full"->host.t("Upload limit reached","به سقف بارگذاری رسیده‌اید")
        "near"->host.t("Approaching upload limit","نزدیک سقف بارگذاری هستید")
        "small"->host.t("Small files only","فقط فایل‌های کوچک")+" · "+sizeLabel(info.str("smallFileBytes").toLong())
        else->""
    }
    private fun warnQuota(user:String) {
        host.scope.launch {
            val info=runCatching { host.request("/uploads/usage") }.getOrNull() ?: return@launch
            if(host.me.str("id")!=user)return@launch
            val note=quotaWarning(info)
            if(note.isNotBlank() && note!=lastQuotaWarning)host.notice(note)
            lastQuotaWarning=note
        }
    }
    private fun showQuota()=host.task {
        val info=host.request("/uploads/usage")
        fun bytes(key:String)=sizeLabel(info.str(key).toLong())
        val lines=listOf(
            host.t("Personal usage","مصرف شخصی")+" · "+bytes("usedBytes")+" / "+bytes("limitBytes"),
            host.t("Shared usage","مصرف مشترک")+" · "+bytes("sharedUsedBytes")+" / "+bytes("hardBytes"),
            host.t("Small files only after","آستانهٔ محدودیت فایل‌های بزرگ")+" · "+bytes("softBytes"),
            quotaWarning(info))
        host.activeDialog=AlertDialog.Builder(host).setTitle(host.t("Last 24 hours","۲۴ ساعت اخیر")).setMessage(lines.joinToString("\n"))
            .setPositiveButton(android.R.string.ok,null).show()
    }
}
