package com.dorham.chat

import android.app.Activity
import android.content.ContentValues
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Environment
import android.os.Process
import android.provider.DocumentsContract
import android.provider.MediaStore
import android.provider.OpenableColumns
import android.util.Base64
import android.util.Log
import android.webkit.MimeTypeMap
import androidx.activity.result.ActivityResult
import com.getcapacitor.JSObject
import com.getcapacitor.Plugin
import com.getcapacitor.PluginCall
import com.getcapacitor.PluginMethod
import com.getcapacitor.annotation.ActivityCallback
import com.getcapacitor.annotation.CapacitorPlugin
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.FileOutputStream
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URI
import java.util.Locale
import java.util.UUID
import java.util.concurrent.Executors
import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.atomic.AtomicReference

@CapacitorPlugin(name = "DorhamFiles")
class DorhamFilesPlugin : Plugin() {
    private data class Incoming(val id: String, val uris: List<Uri>, val text: String, val invalid: Boolean)

    companion object {
        private const val TAG = "DorhamFilesPlugin"
        private val incoming = AtomicReference<Incoming?>()

        @Suppress("DEPRECATION")
        fun receiveShare(intent: Intent): Boolean {
            if (intent.action != Intent.ACTION_SEND && intent.action != Intent.ACTION_SEND_MULTIPLE) return false
            val id = UUID.randomUUID().toString()
            incoming.set(
                runCatching {
                    val uris = linkedSetOf<Uri>()
                    fun add(uri: Uri?) {
                        require(uri != null && uri.scheme == "content" && !uri.authority.isNullOrBlank())
                        uris.add(uri)
                        require(uris.size <= 4)
                    }
                    if (intent.hasExtra(Intent.EXTRA_STREAM)) {
                        if (intent.action == Intent.ACTION_SEND_MULTIPLE) {
                            requireNotNull(intent.getParcelableArrayListExtra<Uri>(Intent.EXTRA_STREAM))
                                .forEach { add(it) }
                        } else {
                            add(intent.getParcelableExtra<Uri>(Intent.EXTRA_STREAM))
                        }
                    }
                    val clip = intent.clipData
                    if (uris.isEmpty() && clip != null) {
                        for (i in 0 until clip.itemCount) {
                            clip.getItemAt(i).uri?.let { add(it) }
                        }
                    }
                    val text = (
                        intent.getCharSequenceExtra(Intent.EXTRA_TEXT)
                            ?: clip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.text
                        )?.toString().orEmpty()
                    require(text.length <= 4000 && (uris.isNotEmpty() || text.isNotBlank()))
                    Incoming(id, uris.toList(), text, false)
                }.getOrElse { Incoming(id, emptyList(), "", true) }
            )
            return true
        }
    }

    private val reader = Executors.newSingleThreadExecutor()
    private val shareLock = Any()
    private var stream: InputStream? = null
    private var reading = ""
    private var position = 0

    private val worker = Executors.newSingleThreadExecutor()
    private var busy = false

    @Volatile
    private var cancelled = false

    @Volatile
    private var activeConnection: HttpURLConnection? = null

    private val recentSaves = LinkedHashMap<String, Uri>()
    private val preferences get() = context.getSharedPreferences("dorham-downloads", 0)

    private fun closeShare() = synchronized(shareLock) {
        runCatching { stream?.close() }
        stream = null
        reading = ""
        position = 0
    }

    private fun requireGrant(uri: Uri) {
        val authority = requireNotNull(uri.authority)
        require(!authority.contains('@') && authority != "${context.packageName}.fileprovider")
        require(
            context.checkUriPermission(
                uri,
                Process.myPid(),
                Process.myUid(),
                Intent.FLAG_GRANT_READ_URI_PERMISSION,
            ) == PackageManager.PERMISSION_GRANTED
        )
    }

    private fun folderUri(): Uri? = preferences.getString("folder", null)?.let(Uri::parse)

    private fun result(folder: String?): JSObject = JSObject().put("folder", folder ?: JSONObject.NULL)

    private fun releasePermission(uri: Uri) {
        runCatching {
            context.contentResolver.releasePersistableUriPermission(
                uri,
                Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION,
            )
        }.onFailure { Log.w(TAG, "Failed to release persistable URI permission: ${it.message}") }
    }

    @PluginMethod
    fun getDownloadFolder(call: PluginCall) = call.resolve(result(preferences.getString("label", null)))

    @PluginMethod
    fun chooseDownloadFolder(call: PluginCall) {
        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).addFlags(
            Intent.FLAG_GRANT_READ_URI_PERMISSION or
                Intent.FLAG_GRANT_WRITE_URI_PERMISSION or
                Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION
        )
        startActivityForResult(call, intent, "downloadFolderPicked")
    }

    @ActivityCallback
    private fun downloadFolderPicked(call: PluginCall, outcome: ActivityResult) {
        val data = outcome.data
        val chosen = data?.data
        if (outcome.resultCode != Activity.RESULT_OK || chosen == null) {
            call.resolve(result(null))
            return
        }
        try {
            val mask = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
            require(data.flags and Intent.FLAG_GRANT_WRITE_URI_PERMISSION != 0)
            context.contentResolver.takePersistableUriPermission(chosen, data.flags and mask)
            val previous = folderUri()
            val document = DocumentsContract.buildDocumentUriUsingTree(
                chosen,
                DocumentsContract.getTreeDocumentId(chosen),
            )
            val label = runCatching {
                context.contentResolver.query(
                    document,
                    arrayOf(DocumentsContract.Document.COLUMN_DISPLAY_NAME),
                    null,
                    null,
                    null,
                )?.use { if (it.moveToFirst()) it.getString(0) else null }
            }.getOrNull() ?: DocumentsContract.getTreeDocumentId(chosen)
            preferences.edit().putString("folder", chosen.toString()).putString("label", label).apply()
            if (previous != null && previous != chosen) releasePermission(previous)
            call.resolve(result(label))
        } catch (error: Exception) {
            Log.w(TAG, "Download folder selection failed: ${error.message}")
            call.reject("Could not access the selected download folder.")
        }
    }

    @PluginMethod
    fun resetDownloadFolder(call: PluginCall) {
        val previous = folderUri()
        preferences.edit().clear().apply()
        if (previous != null) releasePermission(previous)
        call.resolve()
    }

    @PluginMethod
    fun cancel(call: PluginCall) {
        cancelled = true
        activeConnection?.disconnect()
        call.resolve()
    }

    @PluginMethod
    fun openSaved(call: PluginCall) {
        val uri = synchronized(recentSaves) { recentSaves[call.getString("handle")] }
        if (uri == null) {
            call.reject("Open the saved file from Gallery or Files.")
            return
        }
        activity.runOnUiThread {
            try {
                val viewIntent = Intent(Intent.ACTION_VIEW)
                    .setDataAndType(uri, context.contentResolver.getType(uri) ?: "*/*")
                    .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                activity.startActivity(viewIntent)
                call.resolve()
            } catch (error: Exception) {
                Log.w(TAG, "Could not open saved file: ${error.message}")
                call.reject("Open the saved file from Gallery or Files.")
            }
        }
    }

    @PluginMethod
    fun pendingShare(call: PluginCall) {
        val share = incoming.get() ?: return call.resolve(JSObject())
        runOnExecutor(reader, call, "Unable to import this share.") {
            try {
                require(!share.invalid)
                val names = JSONArray()
                for ((i, uri) in share.uris.withIndex()) {
                    requireGrant(uri)
                    val resolver = context.contentResolver
                    val column = OpenableColumns.DISPLAY_NAME
                    val original = runCatching {
                        resolver.query(uri, arrayOf(column), null, null, null)?.use {
                            if (it.moveToFirst()) it.getString(it.getColumnIndexOrThrow(column)) else null
                        }
                    }.getOrNull()
                    val ext = MimeTypeMap.getSingleton().getExtensionFromMimeType(resolver.getType(uri))
                    val fallback = "Shared-${i + 1}${ext?.let { ".$it" } ?: ""}"
                    val name = original.orEmpty()
                        .replace(Regex("""[\p{Cntrl}<>:"/\\|?*\u202a-\u202e]"""), "_")
                        .trim()
                        .trimEnd('.', ' ')
                        .ifBlank { fallback }
                    require(name.length <= 180)
                    names.put(name)
                }
                call.resolve(JSObject().put("id", share.id).put("text", share.text).put("names", names))
            } catch (error: Exception) {
                Log.w(TAG, "Pending share inspection failed: ${error.message}")
                incoming.compareAndSet(share, null)
                call.reject("Unable to import this share.")
            }
        }
    }

    @PluginMethod
    fun dismissShare(call: PluginCall) {
        val share = incoming.get()
        val id = call.getString("id")
        if (share != null && share.id == id) incoming.compareAndSet(share, null)
        runCatching {
            reader.execute {
                synchronized(shareLock) {
                    if (reading.startsWith("$id:")) closeShare()
                }
            }
        }
        call.resolve()
    }

    // The bridge accepts only slots from the most recent system share.
    @PluginMethod
    fun readShare(call: PluginCall) {
        runOnExecutor(reader, call, "Check file permissions and size (1 byte to 100 MiB).") {
            try {
                val share = requireNotNull(incoming.get())
                require(!share.invalid && share.id == call.getString("id"))
                val index = requireNotNull(call.getInt("index"))
                val offset = requireNotNull(call.getInt("offset"))
                val key = "${share.id}:$index"
                synchronized(shareLock) {
                    if (offset == 0) {
                        closeShare()
                        val uri = share.uris[index]
                        requireGrant(uri)
                        stream = requireNotNull(context.contentResolver.openInputStream(uri)).buffered()
                        reading = key
                    }
                    require(key == reading && offset == position)
                    val block = ByteArray(384 * 1024)
                    val count = requireNotNull(stream).read(block)
                    if (count < 0) {
                        require(position > 0)
                        closeShare()
                        call.resolve(JSObject().put("done", true))
                    } else {
                        require(count > 0 && position + count <= 100 * 1024 * 1024)
                        position += count
                        call.resolve(JSObject().put("data", Base64.encodeToString(block, 0, count, Base64.NO_WRAP)))
                    }
                }
            } catch (error: Exception) {
                Log.w(TAG, "Shared file read failed: ${error.message}")
                closeShare()
                call.reject("Check file permissions and size (1 byte to 100 MiB).")
            }
        }
    }

    private fun progress(value: Int, active: Boolean = true) {
        notifyListeners("download", JSObject().put("progress", value).put("active", active))
    }

    private fun cache(scope: String): File =
        File(File(context.cacheDir, "dorham-transfers"), TransferCachePolicy.sha256Hex(scope))

    private fun mediaMimeType(name: String): String? =
        when (name.substringAfterLast('.', "").lowercase(Locale.ROOT)) {
            "jpg", "jpeg" -> "image/jpeg"
            "png" -> "image/png"
            "gif" -> "image/gif"
            "webp" -> "image/webp"
            "mp4" -> "video/mp4"
            "webm" -> "video/webm"
            else -> null
        }

    @PluginMethod
    fun localSize(call: PluginCall) {
        val directory = cache(call.getString("scope").orEmpty())
        runOnExecutor(worker, call, "Storage size unavailable.") {
            val bytes = directory.listFiles { file -> file.extension == "part" || file.extension == "ready" }
                .orEmpty()
                .sumOf { it.length() }
            call.resolve(JSObject().put("bytes", bytes))
        }
    }

    @PluginMethod
    fun clearLocal(call: PluginCall) {
        val directory = cache(call.getString("scope").orEmpty())
        runOnExecutor(worker, call, "Could not clear local cache.") {
            directory.listFiles().orEmpty().forEach { it.delete() }
            call.resolve()
        }
    }

    @PluginMethod
    fun trimLocal(call: PluginCall) {
        val directory = cache(call.getString("scope").orEmpty())
        val maximum = call.getDouble("limit")?.toLong()?.coerceIn(0, 524288000) ?: 104857600
        runOnExecutor(worker, call, "Could not trim local cache.") {
            TransferCachePolicy.trim(directory, maximum)
            call.resolve()
        }
    }

    @PluginMethod
    fun download(call: PluginCall) {
        val gallery = call.getBoolean("gallery", false) == true
        synchronized(this) {
            if (busy) {
                call.reject("A download is already active")
                return
            }
            busy = true
        }
        cancelled = false
        progress(0)

        try {
            worker.execute {
                var connection: HttpURLConnection? = null
                var destination: Uri? = null
                try {
                    val url = URI(requireNotNull(call.getString("url"))).toURL()
                    require(
                        url.protocol == "https" ||
                            (url.protocol == "http" && url.host in listOf("localhost", "127.0.0.1", "10.0.2.2"))
                    ) { "HTTPS is required" }
                    require(
                        url.userInfo == null &&
                            url.path.matches(Regex("/api/v1/attachments/[0-9a-fA-F-]{36}/download")) &&
                            url.query == null
                    ) { "Invalid download address" }

                    val name = requireNotNull(call.getString("name"))
                    require(name.length in 1..180 && name.none { it.code < 32 || it == '/' || it == '\\' }) {
                        "Invalid download name"
                    }
                    val mediaType = mediaMimeType(name)
                    require(!gallery || mediaType != null) { "Only photos and videos can be saved to the gallery" }
                    val mimeType = mediaType ?: "application/octet-stream"
                    val scope = requireNotNull(call.getString("scope"))
                    require(scope.isNotBlank() && scope.length <= 512)

                    val directory = cache(scope).apply { mkdirs() }
                    val key = TransferCachePolicy.sha256Hex(url.toExternalForm())
                    val part = File(directory, "$key.part")
                    val ready = File(directory, "$key.ready")
                    val validator = File(directory, "$key.etag")
                    val maximum = call.getDouble("limit")?.toLong()?.coerceIn(0, 524288000) ?: 104857600

                    val cachedData = call.getString("cachedData")
                    if (!ready.isFile && cachedData != null) {
                        val maxCachedBytes = 8 * 1024 * 1024
                        require(cachedData.length <= (maxCachedBytes + 2) / 3 * 4)
                        val bytes = Base64.decode(cachedData, Base64.NO_WRAP)
                        require(bytes.size in 1..maxCachedBytes)
                        check(!cancelled)
                        validator.delete()
                        part.writeBytes(bytes)
                        require(part.renameTo(ready)) { "Could not save cached file" }
                    }

                    if (!ready.isFile) {
                        connection = (DorhamRoutePlugin.open(url) as HttpURLConnection).also { conn ->
                            activeConnection = conn
                            conn.instanceFollowRedirects = false
                            conn.connectTimeout = 15000
                            conn.readTimeout = 30000
                            conn.setRequestProperty(
                                "Authorization",
                                "Bearer ${requireNotNull(call.getString("accessToken"))}",
                            )
                        }
                        val tag = if (validator.isFile) validator.readText() else ""
                        val offset = if (tag.isBlank()) 0L else part.length()
                        if (offset > 0) {
                            connection.setRequestProperty("Range", "bytes=$offset-")
                            connection.setRequestProperty("If-Range", tag)
                        }
                        val code = connection.responseCode
                        if (code in listOf(403, 404, 410, 416)) {
                            part.delete()
                            validator.delete()
                        }
                        val validResume = code == 206 &&
                            offset > 0 &&
                            connection.getHeaderField("Content-Range")?.startsWith("bytes $offset-") == true &&
                            connection.getHeaderField("ETag") == tag
                        require(code == 200 || validResume) { "File is unavailable or access was denied" }

                        val resume = code == 206
                        var received = if (resume) offset else 0L
                        val contentLength = connection.contentLengthLong
                        val length = received + contentLength
                        require(length in 1..104857600 && contentLength > 0) { "Invalid file size" }
                        if (!resume) {
                            part.delete()
                            validator.writeText(connection.getHeaderField("ETag").orEmpty())
                        }
                        part.setLastModified(System.currentTimeMillis())
                        TransferCachePolicy.trim(
                            directory,
                            (maximum - contentLength).coerceAtLeast(0L) + part.length(),
                            part,
                        )
                        FileOutputStream(part, resume).use { output ->
                            connection.inputStream.use { input ->
                                val buffer = ByteArray(65536)
                                var lastPercent = -1
                                while (true) {
                                    check(!cancelled)
                                    val count = input.read(buffer)
                                    if (count < 0) break
                                    received += count
                                    require(received <= length) { "File exceeded declared size" }
                                    output.write(buffer, 0, count)
                                    val percent = (received * 100 / length).toInt()
                                    if (percent != lastPercent) {
                                        lastPercent = percent
                                        progress(percent)
                                    }
                                }
                                require(received == length) { "File download was interrupted" }
                            }
                        }
                        require(part.renameTo(ready)) { "Could not save downloaded file" }
                        validator.delete()
                    }

                    check(!cancelled)
                    ready.setLastModified(System.currentTimeMillis())
                    val resolver = context.contentResolver
                    val selected = if (gallery) null else folderUri()
                    val target = if (selected != null) {
                        val parent = DocumentsContract.buildDocumentUriUsingTree(
                            selected,
                            DocumentsContract.getTreeDocumentId(selected),
                        )
                        DocumentsContract.createDocument(resolver, parent, mimeType, name)
                    } else {
                        val (collection, folder) = when {
                            gallery && mimeType.startsWith("image/") ->
                                MediaStore.Images.Media.EXTERNAL_CONTENT_URI to Environment.DIRECTORY_PICTURES
                            gallery ->
                                MediaStore.Video.Media.EXTERNAL_CONTENT_URI to Environment.DIRECTORY_MOVIES
                            else ->
                                MediaStore.Downloads.EXTERNAL_CONTENT_URI to Environment.DIRECTORY_DOWNLOADS
                        }
                        val values = ContentValues().apply {
                            put(MediaStore.MediaColumns.DISPLAY_NAME, name)
                            put(MediaStore.MediaColumns.MIME_TYPE, if (gallery) mimeType else "application/octet-stream")
                            put(MediaStore.MediaColumns.RELATIVE_PATH, "$folder/Dorham")
                            put(MediaStore.MediaColumns.IS_PENDING, 1)
                        }
                        resolver.insert(collection, values)
                    } ?: throw IllegalStateException("Could not create download")

                    destination = target
                    val outputStream = resolver.openOutputStream(target)
                        ?: throw IllegalStateException("Could not write download")
                    outputStream.use { output ->
                        ready.inputStream().use { input ->
                            val buffer = ByteArray(65536)
                            while (true) {
                                check(!cancelled)
                                val count = input.read(buffer)
                                if (count < 0) break
                                output.write(buffer, 0, count)
                            }
                        }
                    }

                    check(!cancelled)
                    if (selected == null) {
                        val published = resolver.update(
                            target,
                            ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) },
                            null,
                            null,
                        )
                        check(published == 1) { "Could not publish download" }
                    }
                    TransferCachePolicy.trim(directory, maximum)
                    val handle = UUID.randomUUID().toString()
                    synchronized(recentSaves) {
                        recentSaves[handle] = target
                        while (recentSaves.size > 20) {
                            recentSaves.remove(recentSaves.keys.first())
                        }
                    }
                    call.resolve(JSObject().put("saved", true).put("handle", handle))
                } catch (error: Exception) {
                    if (!cancelled) {
                        Log.w(TAG, "Download failed: ${error.javaClass.simpleName}: ${error.message}")
                    }
                    destination?.let { uri ->
                        runCatching {
                            if (DocumentsContract.isDocumentUri(context, uri)) {
                                DocumentsContract.deleteDocument(context.contentResolver, uri)
                            } else {
                                context.contentResolver.delete(uri, null, null)
                            }
                        }
                    }
                    call.reject(
                        when {
                            gallery && !cancelled -> "Could not save to gallery. Try again."
                            error is SecurityException ->
                                "Allow access to the saved download folder or change it in Storage & Downloads."
                            else -> "Download paused. Select Download to resume."
                        }
                    )
                } finally {
                    progress(100, false)
                    activeConnection = null
                    connection?.disconnect()
                    synchronized(this) { busy = false }
                }
            }
        } catch (_: RejectedExecutionException) {
            synchronized(this) { busy = false }
            progress(100, false)
            call.reject("Download paused. Select Download to resume.")
        }
    }

    private fun runOnExecutor(
        executor: java.util.concurrent.ExecutorService,
        call: PluginCall,
        rejectedMessage: String,
        block: () -> Unit,
    ) {
        try {
            executor.execute(block)
        } catch (_: RejectedExecutionException) {
            call.reject(rejectedMessage)
        }
    }

    override fun handleOnDestroy() {
        cancelled = true
        activeConnection?.disconnect()
        reader.shutdownNow()
        closeShare()
        worker.shutdownNow()
        synchronized(recentSaves) { recentSaves.clear() }
        super.handleOnDestroy()
    }
}
