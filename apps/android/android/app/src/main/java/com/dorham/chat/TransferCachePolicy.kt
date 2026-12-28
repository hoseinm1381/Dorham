package com.dorham.chat

import java.io.File
import java.security.MessageDigest

/**
 * Pure cache eviction policy for Android resumable downloads.
 *
 * Evicts completed `.ready` cache files (oldest first) BEFORE touching in-progress/paused `.part`
 * downloads so a paused download is never dropped just because subsequent downloads filled the cache.
 */
internal object TransferCachePolicy {
    fun sha256Hex(value: String): String =
        MessageDigest.getInstance("SHA-256")
            .digest(value.toByteArray(Charsets.UTF_8))
            .joinToString("") { "%02x".format(it.toInt() and 0xff) }

    fun trim(cache: File, maximum: Long, keep: File? = null) {
        val candidates = cache.listFiles { file ->
            file.isFile && (file.extension == "part" || file.extension == "ready")
        }.orEmpty()
        var total = candidates.sumOf { it.length() }
        if (total <= maximum) return

        // Evict oldest completed `.ready` files first; only evict oldest `.part` files if still over budget.
        val evictionOrder = candidates.sortedWith(
            compareBy<File> { if (it.extension == "ready") 0 else 1 }
                .thenBy { it.lastModified() }
                .thenBy { it.name }
        )

        for (file in evictionOrder) {
            if (total <= maximum) break
            if (file == keep) continue
            val size = file.length()
            if (file.delete()) {
                total -= size
                File(cache, "${file.nameWithoutExtension}.etag").delete()
            }
        }
    }
}
