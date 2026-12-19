package com.dorham.chat

import org.junit.Assert.*
import org.junit.Test

class MediaParityTest {
    @Test fun activeVoiceTrumpsBulkTransfers() {
        for(congested in listOf(true,false))for(saver in listOf(true,false))for(fetching in listOf(true,false)) {
            assertFalse(pauseForVoice(false,congested,saver,fetching))
            assertEquals(congested || saver || fetching,pauseForVoice(true,congested,saver,fetching))
        }
    }

    @Test fun chunkedSpeechAddressesStayUnderVoiceEndpoint() {
        val message="7bebf839-b25e-4246-81fb-60fe801258f7"
        assertEquals("/voice/tts/$message/audio",speechPath(message))
        assertEquals("/voice/tts/$message-tts-1/audio",speechPath("$message-tts-1"))
        assertEquals("/voice/tts/$message-tts-12/audio",speechPath("$message-tts-12"))
        for(bad in listOf("","x","$message-tts-0","$message-tts-1/extra","$message?param","$message-tts-1-tts-1"))
            assertNull(speechPath(bad))
    }

    @Test fun savedQualityRespectsServerLeaseAndAudioBudget() {
        val policy=obj("id" to "lease","maxHeight" to 1080,"maxFrameRate" to 30,"maxBitrate" to 900000)
        val server=obj("maxFrameRate" to 30,"maxBitrate" to 1200000)
        val hd=captureConfig("1080p30",1500000,policy,server,true)
        assertEquals("1080p30",hd.str("quality"))
        assertEquals(852000,hd.get("bitrate").asInt)
        assertEquals(48000,hd.get("audioBitrate").asInt)
        val limited=captureConfig("1080p30",300000,obj("id" to "lease","maxFrameRate" to 15),server,false)
        assertEquals("720p15",limited.str("quality"))
        assertEquals(300000,limited.get("bitrate").asInt)
        assertEquals(0,limited.get("audioBitrate").asInt)
        assertTrue(runCatching { captureConfig("1440p15",450000,policy,server,true) }.isFailure)
        for(quality in shareQualities)for(rate in shareRates) {
            val value=captureConfig(quality,rate,policy,server,true)
            assertEquals(minOf(rate,900000),value.get("bitrate").asInt+value.get("audioBitrate").asInt)
        }
    }

    @Test fun qualityUsesMeasuredMediaInsteadOfApiLatency() {
        val metrics=MeshMetrics()
        assertTrue(qualitySummary(obj("connectionQuality" to metrics.summary()),false).isEmpty())
        metrics.pair(.115)
        metrics.pair(.05)
        metrics.receive(mapOf("kind" to "audio","totalSamplesReceived" to 100,"concealedSamples" to 5,"jitter" to .012))
        metrics.receive(mapOf("kind" to "audio","totalSamplesReceived" to 100,"concealedSamples" to 2,"packetsLost" to 18))
        metrics.receive(mapOf("kind" to "video","freezeCount" to 3,"framesDecoded" to 300))
        val stats=obj("connectionQuality" to metrics.summary(),"publisherVideo" to obj("frameWidth" to 1280,"frameHeight" to 720))
        val text=qualitySummary(stats,false)
        for(value in listOf("115 ms","12.0 ms","3.5%","18","Video freezes · 3","1280 × 720"))assertTrue(text,text.contains(value))
        assertTrue(qualitySummary(stats,true).contains("رفت و برگشت رسانه"))
    }

    @Test fun accountScopedPrefsAndMissingLatency() {
        assertNotEquals(voiceVolumeKey("one","sam"),voiceVolumeKey("two","sam"))
        assertNotEquals(musicFavoriteKey("one","001"),musicFavoriteKey("two","001"))
        val samples=latencySamples(listOf(obj("userId" to "a","milliseconds" to null),
            obj("userId" to "b","milliseconds" to 136),obj("userId" to "c","milliseconds" to -1)))
        assertEquals(mapOf("b" to 136),samples)
    }

    @Test fun libraryFiltersAndAlbumBatch() {
        val song=obj("artist" to "A","album" to "Persian Night","title" to "Melody","id" to "t1")
        val radio=obj("id" to "r","live" to true)
        val second=obj("album" to "Persian Night","id" to "t2")
        assertTrue(libraryMatches(song,"nIght","all",false))
        assertTrue(libraryMatches(song,"t1","favorites",true))
        assertFalse(libraryMatches(song,"","favorites",false))
        assertFalse(libraryMatches(song,"","radio",true))
        assertTrue(libraryMatches(radio,"","radio",false))
        assertEquals(listOf("t1","t2"),albumTrackIds(listOf(song,radio,second)," Persian NIGHT "))
        assertTrue(albumTrackIds(listOf(song,radio),"").isEmpty())
    }

    @Test fun listeningPartyFollowsBackendScheduleBounds() {
        val time=1735900800000L
        assertNull(musicSchedule("Soon","a",time+9999,time))
        assertNull(musicSchedule("Late","a",time+31L*86400000,time))
        assertNull(musicSchedule("  ","a",time+60000,time))
        assertNull(musicSchedule("Jam","",time+60000,time))
        val command=requireNotNull(musicSchedule(" Jam ","a",time+60000,time))
        assertEquals("Jam",command.str("title"))
        assertEquals("a",command.str("playlist"))
        assertEquals(time+60000,command.get("at").asLong)
    }
}
