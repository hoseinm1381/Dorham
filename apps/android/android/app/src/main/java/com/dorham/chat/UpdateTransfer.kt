package com.dorham.chat

import java.io.File
import java.util.concurrent.CancellationException

/** One operation at a time, including the hand-off from worker to installer UI. */
internal class UpdateTransfer {
    @Volatile private var running = false
    @Volatile var cancelled = false
        private set

    @Synchronized fun begin(): Boolean {
        if (running) return false
        cancelled = false
        running = true
        return true
    }

    @Synchronized fun finish() { running = false }

    @Synchronized fun cancel(pause: () -> Unit) {
        if (!running || cancelled) return
        cancelled = true
        pause()
    }

    fun checkpoint() {
        if (!running || cancelled) throw CancellationException("Update paused")
    }

    @Synchronized fun commit(action: () -> Unit) {
        checkpoint()
        action()
    }

    companion object {
        private val owned = Regex("[a-f0-9]{64}\\.(apk|partial)")

        fun prune(folder: File, keep: String?, installing: String?) {
            folder.listFiles()?.forEach { file ->
                if (file.name.matches(owned) && file.isFile && file.nameWithoutExtension != keep &&
                    file.nameWithoutExtension != installing) file.delete()
            }
        }

        fun requireReviewed(file: UpdateManifestPolicy.ReleaseArtifact, version: String?, hash: String?) {
            require(version == file.version && hash == file.sha256) { "Update changed. Check for updates again." }
        }

        fun canDownload(automatic: Boolean, metered: Boolean, cacheOnly: Boolean): Boolean =
            !cacheOnly && !(automatic && metered)
    }
}
