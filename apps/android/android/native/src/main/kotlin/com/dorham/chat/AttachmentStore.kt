package com.dorham.chat

import com.google.gson.JsonParser
import java.io.*
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.security.MessageDigest
import java.util.UUID
import kotlinx.coroutines.*
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.RequestBody.Companion.toRequestBody

internal const val FILE_LIMIT=100L*1024*1024
internal fun attachmentId(text:String):String=UUID.fromString(text).toString().also { require(it==text.lowercase()) }
private fun digest(text:String)=MessageDigest.getInstance("SHA-256").digest(text.toByteArray()).joinToString("") { "%02x".format(it) }
private fun File.publish(destination:File) {
    Files.move(toPath(),destination.toPath(),StandardCopyOption.ATOMIC_MOVE,StandardCopyOption.REPLACE_EXISTING)
}

/** Reuse the Android 2.6.4 native file cache. A partial can only be promoted after verification. */
internal class MediaDisk(root:File, private val origin:String, account:String, private val limit:()->Long) {
    private val dir=File(root,digest(gson.toJson(listOf(origin,account))))
    private fun path(id:String,thumb:Boolean):File {
        val url="$origin/api/v1/attachments/"+attachmentId(id)+"/download"
        return File(dir,digest(if(thumb)"thumb:$url" else url)+".ready")
    }
    fun lookup(id:String,thumb:Boolean=false,size:Long?=null):File? {
        val f=path(id,thumb)
        if(!f.isFile || f.length()==0L || size!=null && f.length()!=size)return null
        f.setLastModified(System.currentTimeMillis())
        return f
    }
    fun part(id:String):File=File(dir,path(id,false).nameWithoutExtension+".part")
    fun etag(id:String):File=File(dir,path(id,false).nameWithoutExtension+".etag")
    fun bytes()=dir.listFiles().orEmpty().filter { it.isFile }.sumOf { it.length() }
    fun trim(budget:Long=limit(),keep:File?=null) {
        val files=dir.listFiles().orEmpty().filter { it.extension=="ready" || it.extension=="part" }
        var total=files.sumOf { it.length() }
        for(file in files.sortedBy { it.lastModified() }) {
            if(total<=budget)break
            if(file==keep)continue
            val size=file.length()
            if(file.delete()) {
                total-=size
                if(file.extension=="part")File(dir,file.nameWithoutExtension+".etag").delete()
            }
        }
    }
    fun clear() { dir.listFiles()?.filter { it.isFile }?.forEach { it.delete() } }
    fun ensureDir() { check(dir.isDirectory || dir.mkdirs() || dir.isDirectory) }
    fun publish(id:String,source:File,thumb:Boolean=false) {
        if(source.length() !in 1..limit()) { source.delete();return }
        val destination=path(id,thumb)
        source.publish(destination)
        if(!thumb)etag(id).delete()
        trim(keep=destination)
    }
    fun store(id:String,thumb:Boolean,size:Long,write:(OutputStream)->Unit) {
        if(size !in 1..limit())return
        ensureDir()
        val tmp=File.createTempFile("cache-",".tmp",dir)
        try {
            tmp.outputStream().use(write)
            check(tmp.length()==size)
            publish(id,tmp,thumb)
        } finally { tmp.delete() }
    }
}

/** Snapshot the bytes before reserving quota. Process death never requires a renewed URI grant.
 * Uploads and manifests stay in the app-only no-backup directory, separate from evictable media. */
internal data class PendingUpload(
    val key:String,val conversation:String,val name:String,val size:Long,
    var requestId:String,var id:String="",var ready:Boolean=false
)
internal class UploadLedger(root:File, account:String) {
    private val dir=File(root,digest(account))
    init { require(account.isNotBlank()) }
    private fun manifest(key:String)=File(dir,attachmentId(key)+".json")
    fun body(item:PendingUpload)=File(dir,attachmentId(item.key)+".bin")
    @Synchronized fun entries():List<PendingUpload> {
        val files=dir.listFiles().orEmpty().filter { it.isFile }
        // Stage may have died before issuing its first reservation. Never discard an active copy.
        val cutoff=System.currentTimeMillis()-24L*60*60*1000
        files.filter { it.extension in listOf("tmp","bin") && it.lastModified()<cutoff &&
            !File(dir,it.nameWithoutExtension+".json").exists() }.forEach { it.delete() }
        return files.filter { it.extension=="json" }.sortedBy { it.lastModified() }.mapNotNull { file ->
            // One damaged manifest should not hide unrelated requests.
            runCatching {
                val item=gson.fromJson(file.readText(),PendingUpload::class.java)
                require(item.key==file.nameWithoutExtension && item.size in 1..FILE_LIMIT)
                require(item.name.isNotBlank() && item.conversation.isNotBlank())
                attachmentId(item.requestId)
                if(item.id.isNotEmpty() || item.ready)attachmentId(item.id)
                item
            }.getOrNull()
        }
    }
    @Synchronized fun save(item:PendingUpload) {
        val target=manifest(item.key)
        val tmp=File(dir,item.key+".tmp")
        try {
            tmp.outputStream().use { out->out.write(gson.toJson(item).toByteArray());out.fd.sync() }
            tmp.publish(target)
            if(item.ready)body(item).delete()
        } finally { tmp.delete() }
    }
    fun stage(conversation:String,name:String,input:InputStream,requestId:String=uuid(),id:String=""):PendingUpload {
        require(conversation.isNotBlank() && conversation.length<=80)
        require(name.isNotBlank() && name.length<=180 && name.none { it.code<32 || it=='/' || it=='\\' })
        attachmentId(requestId)
        if(id.isNotEmpty())attachmentId(id)
        check(dir.isDirectory || dir.mkdirs() || dir.isDirectory)
        val key=uuid()
        val file=File(dir,"$key.bin")
        try {
            file.outputStream().use { output ->
                val buffer=ByteArray(65536)
                var count=0L
                while(true) {
                    val n=input.read(buffer)
                    if(n<0)break
                    count+=n
                    require(count<=FILE_LIMIT)
                    output.write(buffer,0,n)
                }
                check(count>0)
                output.fd.sync()
            }
            return PendingUpload(key,conversation,name,file.length(),requestId,id).also { save(it) }
        } catch(e:Exception) { file.delete();throw e }
    }
    @Synchronized fun discard(item:PendingUpload) {
        manifest(item.key).delete()
        body(item).delete()
    }
    @Synchronized fun clear() { dir.listFiles()?.filter { it.isFile }?.forEach { it.delete() } }

    /** The server is authoritative after lost PATCH responses and supports a zero-byte finalize. */
    suspend fun send(api:Api,item:PendingUpload,checkpoint:suspend (Long)->Unit)=withContext(Dispatchers.IO) {
        if(item.ready)return@withContext
        val source=body(item)
        check(source.length()==item.size)
        if(item.id.isBlank()) {
            checkpoint(0)
            val result=api.call("/attachments",obj("requestId" to item.requestId,"name" to item.name,
                "size" to item.size,"conversationId" to item.conversation,"resumable" to true))
            item.id=attachmentId(result.str("id"))
            save(item)
        }
        currentCoroutineContext().ensureActive()
        val path="/attachments/"+attachmentId(item.id)
        var state=try { api.call("$path/transfer") } catch(e:Refused) {
            // A retry after expiration is explicit because a new reservation consumes quota.
            if(e.status==404 || e.status==410) { item.id="";item.requestId=uuid();save(item) }
            throw e
        }
        RandomAccessFile(source,"r").use { file->
            val buffer=ByteArray(256*1024)
            while(state.str("state")!="ready") {
                val start=state.str("offset").toLong()
                require(start in 0..item.size)
                checkpoint(start)
                file.seek(start)
                val n=minOf(item.size-start,buffer.size.toLong()).toInt()
                file.readFully(buffer,0,n)
                val patch=api.mediaRequest("$path/content?offset=$start")
                    .patch(buffer.toRequestBody("application/octet-stream".toMediaType(),0,n)).build()
                val next=try {
                    api.client.newCall(patch).execute().use { response->
                        if(!response.isSuccessful)throw IOException("Upload HTTP "+response.code)
                        JsonParser.parseString(requireNotNull(response.body).string()).asJsonObject
                    }
                } catch(e:IOException) {
                    currentCoroutineContext().ensureActive()
                    val actual=api.call("$path/transfer")
                    if(actual.str("state")!="ready" && actual.str("offset").toLong()<=start)throw e
                    actual
                }
                require(next.str("offset").toLong() in start..start+n && (next.str("state")=="ready" || next.str("offset").toLong()>start))
                state=next
            }
        }
        currentCoroutineContext().ensureActive()
        require(state.str("offset").toLong()==item.size)
        item.ready=true
        save(item)
    }
    fun cancel(api:Api,item:PendingUpload) {
        val id=item.id.ifBlank { api.call("/uploads/reservation/"+attachmentId(item.requestId)).str("id") }
        if(id.isNotEmpty())api.call("/attachments/"+attachmentId(id),Obj(),"DELETE")
        discard(item)
    }
}

internal fun Obj.quotaAlert():String {
    fun amount(k:String)=str(k).toLongOrNull() ?: 0L
    val used=amount("usedBytes")
    val limit=amount("limitBytes")
    val shared=amount("sharedUsedBytes")
    val hard=amount("hardBytes")
    return when {
        used>=limit || shared>=hard -> "full"
        shared>=amount("softBytes") -> "small"
        used>=limit*9/10 || shared>=hard*9/10 -> "near"
        else -> ""
    }
}
