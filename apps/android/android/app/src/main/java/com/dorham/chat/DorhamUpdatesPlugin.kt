package com.dorham.chat

import android.content.Intent
import android.content.pm.PackageManager
import android.net.ConnectivityManager
import android.net.Uri
import android.os.Build
import android.provider.Settings
import android.util.Log
import androidx.core.content.FileProvider
import com.getcapacitor.JSObject
import com.getcapacitor.Plugin
import com.getcapacitor.PluginCall
import com.getcapacitor.PluginMethod
import com.getcapacitor.annotation.CapacitorPlugin
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import java.util.concurrent.Executors
import java.util.concurrent.RejectedExecutionException

@CapacitorPlugin(name = "DorhamUpdates")
class DorhamUpdatesPlugin : Plugin() {
    companion object {
        private const val TAG = "DorhamUpdatesPlugin"
        private const val ORIGIN = "https://dorhamapp.ir"
    }

    private val worker = Executors.newSingleThreadExecutor()
    private val transfer = UpdateTransfer()
    @Volatile private var installingHash: String? = null
    @Volatile private var targetHash: String? = null

    @Volatile
    private var activeConnection: HttpURLConnection? = null

    @Volatile
    private var state = "idle"

    @Volatile
    private var percentage = 0

    @Suppress("DEPRECATION")
    private fun installed() =
        context.packageManager.getPackageInfo(context.packageName, PackageManager.GET_SIGNING_CERTIFICATES)

    private fun progressInfo() = JSObject().put("state", state).put("progress", percentage).put("sha256", targetHash)

    private fun status(next: String, progress: Int = percentage) {
        state = next
        percentage = progress.coerceIn(0, 100)
        notifyListeners("progress", progressInfo())
    }

    private fun connection(address: String): HttpURLConnection {
        require(address.startsWith("$ORIGIN/downloads/")) { "Invalid update URL" }
        return (DorhamRoutePlugin.open(URL(address)) as HttpURLConnection).apply {
            instanceFollowRedirects = false
            connectTimeout = 15000
            readTimeout = 15000
            setRequestProperty("Cache-Control", "no-cache")
            setRequestProperty("Accept-Encoding", "identity")
        }
    }

    private fun latest(): UpdateManifestPolicy.ReleaseArtifact {
        val conn = connection("$ORIGIN/downloads/android.json")
        try {
            require(conn.responseCode == 200) { "Manifest HTTP ${conn.responseCode}" }
            val bytes = ByteArrayOutputStream()
            conn.inputStream.use { input ->
                val buffer = ByteArray(4096)
                while (true) {
                    val count = input.read(buffer)
                    if (count < 0) break
                    require(bytes.size() + count <= 16384) { "Manifest too large" }
                    bytes.write(buffer, 0, count)
                }
            }
            return UpdateManifestPolicy.parseAndSelect(
                rawJson = bytes.toString("UTF-8"),
                origin = ORIGIN,
                packageName = context.packageName,
                primaryAbi = Build.SUPPORTED_ABIS.firstOrNull(),
            )
        } finally {
            conn.disconnect()
        }
    }

    private fun folder(): File = File(context.cacheDir, "updates").apply { mkdirs() }

    private fun candidate(file: UpdateManifestPolicy.ReleaseArtifact): File =
        File(folder(), "${file.sha256}.apk")

    @Suppress("DEPRECATION")
    private fun verified(apk: File, file: UpdateManifestPolicy.ReleaseArtifact): Boolean {
        transfer.checkpoint()
        if (!apk.isFile || apk.length() != file.size) return false
        transfer.commit { status("verifying", 100) }
        val digest = MessageDigest.getInstance("SHA-256")
        apk.inputStream().use { input ->
            val buffer = ByteArray(65536)
            while (true) {
                transfer.checkpoint()
                val count = input.read(buffer)
                if (count < 0) break
                digest.update(buffer, 0, count)
            }
        }
        val hash = digest.digest().joinToString("") { "%02x".format(it.toInt() and 0xff) }
        if (hash != file.sha256) return false

        val info = context.packageManager.getPackageArchiveInfo(
            apk.absolutePath,
            PackageManager.GET_SIGNING_CERTIFICATES,
        ) ?: return false
        transfer.checkpoint()
        val current = installed()
        if (
            info.packageName != context.packageName ||
            info.longVersionCode != file.versionCode ||
            info.versionName != file.version ||
            info.longVersionCode <= current.longVersionCode
        ) {
            return false
        }
        val previous = current.signingInfo?.apkContentsSigners?.map { it.toCharsString() }?.toSet() ?: return false
        val incoming = info.signingInfo?.apkContentsSigners?.map { it.toCharsString() }?.toSet()
        return previous.isNotEmpty() && previous == incoming
    }

    @PluginMethod
    fun info(call: PluginCall) {
        val current = installed()
        call.resolve(
            JSObject()
                .put("version", current.versionName)
                .put("versionCode", current.longVersionCode)
        )
    }

    @PluginMethod
    fun getStatus(call: PluginCall) {
        call.resolve(progressInfo())
    }

    @PluginMethod
    fun check(call: PluginCall) {
        submit(call, "Update check unavailable. Try again later.") {
            try {
                val file = latest()
                val current = installed()
                val available = file.versionCode > current.longVersionCode
                UpdateTransfer.prune(folder(), if (available) file.sha256 else null, installingHash)
                call.resolve(
                    JSObject()
                        .put("current", current.versionName)
                        .put("latest", file.version)
                        .put("sha256", file.sha256)
                        .put("available", available)
                )
            } catch (error: Exception) {
                Log.w(TAG, "Update check failed: ${error.javaClass.simpleName}: ${error.message}")
                call.reject("Update check unavailable. Try again later.")
            }
        }
    }

    private fun download(file: UpdateManifestPolicy.ReleaseArtifact, automatic: Boolean, cacheOnly: Boolean): File? {
        val apk = candidate(file)
        if (verified(apk, file)) return apk
        check(DorhamMediaPlugin.active == null) { "Disconnect voice before downloading an update." }
        val partial = File(folder(), "${file.sha256}.partial")
        val total = file.size
        if (partial.length() > total) partial.delete()

        var offset = partial.length()
        if (offset == total && total > 0) {
            if (verified(partial, file)) {
                transfer.checkpoint()
                require(partial.renameTo(apk)) { "Could not finalize update APK" }
                return apk
            }
            transfer.checkpoint()
            partial.delete()
            offset = 0
        }

        transfer.checkpoint()
        val metered = context.getSystemService(ConnectivityManager::class.java).isActiveNetworkMetered
        if (!UpdateTransfer.canDownload(automatic, metered, cacheOnly)) {
            check(!cacheOnly) { "Verified APK no longer available" }
            transfer.commit { status("waiting-wifi", (offset * 100 / total).toInt()) }
            return null
        }
        val conn = connection(file.url)
        activeConnection = conn
        try {
            transfer.checkpoint()
            if (offset > 0) conn.setRequestProperty("Range", "bytes=$offset-")
            val code = conn.responseCode
            if (code == 200) {
                offset = 0
                require(conn.contentLengthLong == total) { "Unexpected APK content length" }
            } else {
                require(
                    code == 206 &&
                        offset > 0 &&
                        conn.getHeaderField("Content-Range") == "bytes $offset-${total - 1}/$total" &&
                        conn.contentLengthLong == total - offset
                ) { "Invalid partial response $code" }
            }

            var received = offset
            transfer.commit { status("downloading", (received * 100 / total).toInt()) }
            FileOutputStream(partial, offset > 0).use { output ->
                conn.inputStream.use { input ->
                    val buffer = ByteArray(65536)
                    while (true) {
                        transfer.checkpoint()
                        check(DorhamMediaPlugin.active == null) { "Download paused" }
                        val count = input.read(buffer)
                        if (count < 0) break
                        received += count
                        require(received <= total) { "APK exceeded expected size" }
                        output.write(buffer, 0, count)
                        val next = (received * 100 / total).toInt()
                        if (next != percentage) transfer.commit { status("downloading", next) }
                    }
                }
            }
            require(received == total) { "Incomplete APK download" }
            if (!verified(partial, file)) {
                transfer.checkpoint()
                partial.delete()
                throw IllegalStateException("Update verification failed")
            }
            transfer.checkpoint()
            apk.delete()
            require(partial.renameTo(apk)) { "Could not move verified APK" }
            return apk
        } finally {
            conn.disconnect()
            if (activeConnection === conn) activeConnection = null
        }
    }

    private fun reviewed(call: PluginCall): UpdateManifestPolicy.ReleaseArtifact {
        transfer.checkpoint()
        val file = latest()
        transfer.checkpoint()
        UpdateTransfer.requireReviewed(file, call.getString("version"), call.getString("sha256"))
        require(file.versionCode > installed().longVersionCode)
        targetHash = file.sha256
        return file
    }

    @PluginMethod
    fun prepare(call: PluginCall) {
        if (!transfer.begin()) {
            call.resolve(JSObject().put("state", state))
            return
        }
        submit(call, "The update could not be downloaded. Retry when the connection is ready.", onReject = {
            transfer.finish()
        }) {
            try {
                val file = reviewed(call)
                val apk = download(file, automatic = call.getBoolean("automatic") == true, cacheOnly = false)
                if (apk != null) transfer.commit { status("ready", 100) }
                call.resolve(JSObject().put("state", state))
            } catch (error: Exception) {
                Log.w(TAG, "Update prepare failed: ${error.javaClass.simpleName}: ${error.message}")
                if (transfer.cancelled) call.resolve(JSObject().put("state", "paused"))
                else {
                    val paused = error is IOException || DorhamMediaPlugin.active != null
                    status(if (paused) "paused" else "error")
                    call.reject("The update could not be downloaded. Retry when the connection is ready.")
                }
            } finally {
                transfer.finish()
            }
        }
    }

    @PluginMethod
    fun cancel(call: PluginCall) {
        transfer.cancel { status("paused") }
        activeConnection?.disconnect()
        call.resolve()
    }

    @PluginMethod
    fun install(call: PluginCall) {
        if (DorhamMediaPlugin.active != null) {
            call.reject("Disconnect voice before installing an update.")
            return
        }
        if (!context.packageManager.canRequestPackageInstalls()) {
            activity.startActivity(
                Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${context.packageName}"))
            )
            call.reject("Allow Dorham to install updates, then tap Update again.")
            return
        }
        if (!transfer.begin()) {
            call.reject("An update is already downloading")
            return
        }
        submit(call, "The update could not be verified or downloaded. Try again later.", onReject = {
            transfer.finish()
        }) {
            try {
                val file = reviewed(call)
                val apk = requireNotNull(download(file, automatic = false, cacheOnly = call.getBoolean("cacheOnly") == true))
                transfer.checkpoint()
                check(DorhamMediaPlugin.active == null)
                val uri = FileProvider.getUriForFile(context, "${context.packageName}.fileprovider", apk)
                activity.runOnUiThread {
                    try {
                        val installIntent = Intent(Intent.ACTION_VIEW)
                            .setDataAndType(uri, "application/vnd.android.package-archive")
                            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                        transfer.commit {
                            check(DorhamMediaPlugin.active == null)
                            activity.startActivity(installIntent)
                            installingHash = file.sha256
                            status("ready", 100)
                            transfer.finish()
                        }
                        call.resolve(JSObject().put("started", true))
                    } catch (error: Exception) {
                        Log.w(TAG, "Could not launch installer: ${error.message}")
                        installFailed(call, "Could not open the Android installer.")
                    }
                }
            } catch (error: Exception) {
                Log.w(TAG, "Update install failed: ${error.javaClass.simpleName}: ${error.message}")
                installFailed(call, "The update could not be verified or downloaded. Try again later.")
            }
        }
    }

    private fun installFailed(call: PluginCall, message: String) {
        if (transfer.cancelled) call.resolve(JSObject().put("started", false))
        else {
            status("error")
            call.reject(message)
        }
        transfer.finish()
    }

    private fun submit(
        call: PluginCall,
        errorMessage: String,
        onReject: (() -> Unit)? = null,
        block: () -> Unit,
    ) {
        try {
            worker.execute(block)
        } catch (_: RejectedExecutionException) {
            onReject?.invoke()
            call.reject(errorMessage)
        }
    }

    override fun handleOnDestroy() {
        transfer.cancel {}
        activeConnection?.disconnect()
        worker.shutdownNow()
        super.handleOnDestroy()
    }
}
