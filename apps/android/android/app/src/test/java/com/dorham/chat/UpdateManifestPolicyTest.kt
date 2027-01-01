package com.dorham.chat

import org.junit.Assert.*
import org.junit.Test

class UpdateManifestPolicyTest {
    @Test
    fun cancelDuringVerificationPreventsLateReadyAndInstall() {
        val operation = UpdateTransfer()
        assertTrue(operation.begin())
        assertFalse(operation.begin())
        var state = "verifying"
        operation.cancel { state = "paused" }
        for (next in listOf("ready", "installing")) {
            assertThrows(java.util.concurrent.CancellationException::class.java) {
                operation.commit { state = next }
            }
        }
        assertEquals("paused", state)
        operation.finish()
        assertTrue(operation.begin())
        operation.commit { state = "ready" }
        operation.finish()
        operation.cancel { state = "paused" }
        assertEquals("ready", state)
    }

    @Test
    fun meteredAndCacheOnlyRequestsNeverFetchAnApkWithoutConsent() {
        assertFalse(UpdateTransfer.canDownload(automatic = true, metered = true, cacheOnly = false))
        assertFalse(UpdateTransfer.canDownload(automatic = false, metered = true, cacheOnly = true))
        assertTrue(UpdateTransfer.canDownload(automatic = false, metered = true, cacheOnly = false))
        assertTrue(UpdateTransfer.canDownload(automatic = true, metered = false, cacheOnly = false))
    }

    @Test
    fun installRejectsReleaseOrDigestChangesSinceReview() {
        UpdateTransfer.requireReviewed(universal, universal.version, validHash)
        assertThrows(IllegalArgumentException::class.java) {
            UpdateTransfer.requireReviewed(universal, "2.10.3", validHash)
        }
        assertThrows(IllegalArgumentException::class.java) {
            UpdateTransfer.requireReviewed(arm64, universal.version, validHash)
        }
    }

    @Test
    fun pruneOnlyOldOwnedFilesAndKeepCurrentAndInstaller() {
        val folder = java.nio.file.Files.createTempDirectory("update-policy").toFile()
        try {
            val old = "c".repeat(64)
            val keep = listOf("$validHash.apk", "$validHash.partial", "$armHash.apk", "other.apk", "$old.txt")
            (keep + listOf("$old.apk", "$old.partial")).forEach { folder.resolve(it).createNewFile() }
            UpdateTransfer.prune(folder, validHash, armHash)
            assertEquals(keep.toSet(), folder.list()!!.toSet())
        } finally {
            folder.deleteRecursively()
        }
    }

    private val validHash = "a".repeat(64)
    private val armHash = "b".repeat(64)

    private val universal = UpdateManifestPolicy.ReleaseArtifact(
        version = "2.10.4",
        appId = "com.dorham.chat",
        versionCode = 2010004L,
        url = "https://dorhamapp.ir/downloads/2.10.4/Dorham-2.10.4-Android.apk",
        sha256 = validHash,
        size = 23_456_789L,
    )

    private val arm64 = UpdateManifestPolicy.ReleaseArtifact(
        version = "2.10.4",
        appId = "com.dorham.chat",
        versionCode = 2010004L,
        url = "https://dorhamapp.ir/downloads/2.10.4/Dorham-2.10.4-Android-arm64-v8a.apk",
        sha256 = armHash,
        size = 12_345_678L,
    )

    @Test
    fun selectsArm64OnArm64DevicesAndUniversalElsewhere() {
        val selectedArm = UpdateManifestPolicy.validateAndSelect(
            schema = 1,
            version = "2.10.4",
            universal = universal,
            arm64 = arm64,
            origin = "https://dorhamapp.ir",
            packageName = "com.dorham.chat",
            primaryAbi = "arm64-v8a",
        )
        assertEquals(armHash, selectedArm.sha256)

        val selectedUniversal = UpdateManifestPolicy.validateAndSelect(
            schema = 1,
            version = "2.10.4",
            universal = universal,
            arm64 = arm64,
            origin = "https://dorhamapp.ir",
            packageName = "com.dorham.chat",
            primaryAbi = "x86_64",
        )
        assertEquals(validHash, selectedUniversal.sha256)
    }

    @Test
    fun fallsBackToUniversalWhenArm64IsMismatched() {
        val badArm = arm64.copy(versionCode = 999L)
        val selected = UpdateManifestPolicy.validateAndSelect(
            schema = 1,
            version = "2.10.4",
            universal = universal,
            arm64 = badArm,
            origin = "https://dorhamapp.ir",
            packageName = "com.dorham.chat",
            primaryAbi = "arm64-v8a",
        )
        assertEquals(validHash, selected.sha256)
    }

    @Test
    fun rejectsTamperedAppIdOrOriginOrSchema() {
        assertThrows(IllegalArgumentException::class.java) {
            UpdateManifestPolicy.validateAndSelect(
                schema = 1,
                version = "2.10.4",
                universal = universal,
                arm64 = arm64,
                origin = "https://dorhamapp.ir",
                packageName = "com.evil.chat",
                primaryAbi = "arm64-v8a",
            )
        }
        assertThrows(IllegalArgumentException::class.java) {
            UpdateManifestPolicy.validateAndSelect(
                schema = 1,
                version = "2.10.4",
                universal = universal,
                arm64 = arm64,
                origin = "https://evil.example",
                packageName = "com.dorham.chat",
                primaryAbi = "arm64-v8a",
            )
        }
        assertThrows(IllegalArgumentException::class.java) {
            UpdateManifestPolicy.validateAndSelect(
                schema = 2,
                version = "2.10.4",
                universal = universal,
                arm64 = arm64,
                origin = "https://dorhamapp.ir",
                packageName = "com.dorham.chat",
                primaryAbi = "arm64-v8a",
            )
        }
    }
}
