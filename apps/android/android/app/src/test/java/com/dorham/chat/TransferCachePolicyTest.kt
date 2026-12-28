package com.dorham.chat

import java.io.File
import java.nio.file.Files
import org.junit.Assert.*
import org.junit.Test

class TransferCachePolicyTest {
    @Test
    fun evictsCompletedReadyFilesBeforePausedPartFiles() {
        val dir = Files.createTempDirectory("dorham-cache-test").toFile()
        try {
            // Create an old paused download (.part + .etag).
            val pausedPart = File(dir, "paused.part").apply {
                writeBytes(ByteArray(1000))
                setLastModified(1_000L)
            }
            val pausedEtag = File(dir, "paused.etag").apply { writeText("\"etag-paused\"") }

            // Create 14 newer completed downloads (.ready), each 1000 bytes (total = 15,000 bytes).
            val readyFiles = (1..14).map { index ->
                File(dir, "done-$index.ready").apply {
                    writeBytes(ByteArray(1000))
                    setLastModified(2_000L + index * 1000L)
                }
            }

            // Trim to 10,000 bytes: must evict 5 oldest .ready files and KEEP the paused .part + .etag!
            TransferCachePolicy.trim(dir, maximum = 10_000L)

            assertTrue("Paused .part download must survive .ready cache eviction", pausedPart.isFile)
            assertTrue("Paused .etag validator must survive .ready cache eviction", pausedEtag.isFile)
            for (i in 0 until 5) {
                assertFalse("Oldest ready file ${i + 1} should be evicted", readyFiles[i].exists())
            }
            for (i in 5 until 14) {
                assertTrue("Newer ready file ${i + 1} should remain", readyFiles[i].isFile)
            }
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun evictsUnprotectedPartFilesOnlyAfterAllReadyFilesAreGone() {
        val dir = Files.createTempDirectory("dorham-cache-part-test").toFile()
        try {
            val oldPart = File(dir, "old.part").apply {
                writeBytes(ByteArray(1000))
                setLastModified(1_000L)
            }
            val oldEtag = File(dir, "old.etag").apply { writeText("\"old\"") }
            val activePart = File(dir, "active.part").apply {
                writeBytes(ByteArray(1000))
                setLastModified(2_000L)
            }
            val ready = File(dir, "ready.ready").apply {
                writeBytes(ByteArray(1000))
                setLastModified(3_000L)
            }

            // Maximum 1,000 bytes with activePart protected: ready and oldPart(+etag) evicted, activePart kept.
            TransferCachePolicy.trim(dir, maximum = 1_000L, keep = activePart)

            assertFalse(ready.exists())
            assertFalse(oldPart.exists())
            assertFalse(oldEtag.exists())
            assertTrue(activePart.isFile)
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun sha256HexIsDeterministicAnd64LowercaseHex() {
        val hash = TransferCachePolicy.sha256Hex("dorham-scope")
        assertEquals(64, hash.length)
        assertTrue(hash.matches(Regex("[0-9a-f]{64}")))
        assertEquals(hash, TransferCachePolicy.sha256Hex("dorham-scope"))
    }
}
