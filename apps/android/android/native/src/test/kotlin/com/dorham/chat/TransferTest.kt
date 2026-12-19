package com.dorham.chat

import java.io.File
import java.io.IOException
import java.security.MessageDigest
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Assume.assumeTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class TransferTest {
    @get:Rule val folder=TemporaryFolder()

    @Test fun adoptsLegacyAndroidCacheWithoutMixingAccounts() {
        val root=folder.newFolder()
        val id=uuid()
        val account=uuid()
        fun hash(value:String)=MessageDigest.getInstance("SHA-256").digest(value.toByteArray()).joinToString("") { "%02x".format(it) }
        val cache=MediaDisk(root,BASE,account) { 16L }
        val legacy=File(root,hash("[\"$BASE\",\"$account\"]")).apply { mkdirs() }
        val original=File(legacy,hash("$BASE/api/v1/attachments/$id/download")+".ready")
        original.writeBytes(byteArrayOf(1,2,3))
        assertEquals(original,cache.lookup(id,size=3L))
        assertNull(cache.lookup(id,size=4L))
        assertNull(MediaDisk(root,BASE,uuid()) { 16L }.lookup(id))
        cache.store(id,true,2) { it.write(byteArrayOf(4,5)) }
        assertEquals(5L,cache.bytes())
        assertArrayEquals(byteArrayOf(4,5),cache.lookup(id,true)!!.readBytes())
        val recent=uuid()
        cache.store(recent,false,16) { it.write(ByteArray(16)) }
        assertNull(cache.lookup(id))
        assertNull(cache.lookup(id,true))
        assertEquals(16L,cache.bytes())
        cache.clear()
        assertEquals(0L,cache.bytes())
    }

    @Test fun legacyUploadRestoresOriginalReservationAfterRestart() {
        val root=folder.newFolder()
        val owner=uuid()
        val request=uuid()
        val reserved=uuid()
        val payload="تست".toByteArray()
        val snapshot=UploadLedger(root,owner).stage("general","document.txt",payload.inputStream(),request,reserved)
        val restored=UploadLedger(root,owner)
        assertTrue(UploadLedger(root,uuid()).entries().isEmpty())
        File(restored.body(snapshot).parentFile,"broken.json").writeText("broken")
        assertEquals(snapshot,restored.entries().single())
        assertArrayEquals(payload,restored.body(snapshot).readBytes())
        assertFalse(runCatching { restored.stage("general","../blob",payload.inputStream()) }.isSuccess)
        restored.discard(snapshot)
        assertTrue(restored.entries().isEmpty())
        assertFalse(restored.body(snapshot).exists())
    }

    @Test fun videoStartsBeforeFullDownloadAndSupportsSeekingAndOfflineReuse() {
        val cache=MediaDisk(folder.newFolder(),BASE,uuid()) { 1024L*1024L }
        cache.ensureDir()
        val id=uuid()
        val bytes=ByteArray(600000) { (it%251).toByte() }
        val offsets=mutableListOf<Long>()
        MovieBlocks(bytes.size.toLong(),folder.newFile(),{ cache.publish(id,it) }) { start,end ->
            offsets.add(start)
            bytes.copyOfRange(start.toInt(),end.toInt()+1)
        }.use { source->
            val destination=ByteArray(64)
            assertEquals(64,source.read(0,destination,0,64))
            assertArrayEquals(bytes.copyOfRange(0,64),destination)
            assertNull(cache.lookup(id))
            assertEquals(1,offsets.size)
            assertEquals(10,source.read(599990L,destination,0,64))
            assertEquals(-1,source.read(600000L,destination,0,64))
            assertEquals(64,source.read(15,destination,0,64))
            assertEquals(2,offsets.size)
            assertEquals(64,source.read(262144L,destination,0,64))
            assertArrayEquals(bytes.copyOfRange(262144,262208),destination)
        }
        assertEquals(listOf(0L,524288L,262144L),offsets)
        assertArrayEquals(bytes,cache.lookup(id)!!.readBytes())
    }

    @Test fun earlyPlayerCloseCannotPublishPartialMovie() {
        val temp=folder.newFile()
        MovieBlocks(400000,temp,{ fail("incomplete cache") }) { _,_->ByteArray(262144) }.use {
            assertEquals(1,it.read(0,ByteArray(1),0,1))
        }
        assertFalse(temp.exists())
    }

    @Test fun quotaWarnsBeforeSharedAndIndividualCaps() {
        fun state(personal:Int,shared:Int)=obj("usedBytes" to personal,"limitBytes" to 100,"sharedUsedBytes" to shared,
            "softBytes" to 80,"hardBytes" to 100).quotaAlert()
        assertEquals("",state(50,27))
        assertEquals("near",state(90,27))
        assertEquals("small",state(12,80))
        assertEquals("full",state(6,100))
        assertEquals("full",state(100,2))
    }

    @Test fun resumeAfterLostProcessUsesServerOffsetAndOnlyOneReservation()=runBlocking {
        assumeTrue(System.getenv("DORHAM_NATIVE_TEST")=="1")
        var saved:String?=null
        fun client()=Api("http://127.0.0.1:3101",{ saved },{ saved=it })
        val api=client()
        val username="File"+uuid().take(8)
        val account=api.authenticate("register",obj("username" to username,"displayName" to username,
            "password" to uuid(),"language" to "en-US")).child("user").str("id")
        api.call("/auth/recovery-acknowledge", Obj())
        val server=api.call("/servers",obj("name" to "File transfer")).str("id")
        val chat=api.call("/bootstrap").rows("channels").first { it.str("serverId")==server && it.str("kind")=="text" }.str("conversationId")
        val data=ByteArray(600000) { ('a'.code+it%25).toByte() }
        val root=folder.newFolder()
        val old=UploadLedger(root,account)
        val staged=old.stage(chat,"sample.txt",data.inputStream())
        val failure=runCatching { old.send(api,staged) { if(it>0)throw IOException("simulated stop") } }.exceptionOrNull()
        assertEquals("simulated stop",failure?.message)
        val fresh=client()
        assertTrue(fresh.restore())
        val store=UploadLedger(root,account)
        val restored=store.entries().single()
        assertEquals(staged.id,restored.id)
        assertEquals("262144",fresh.call("/attachments/"+restored.id+"/transfer").str("offset"))
        val offsets=mutableListOf<Long>()
        store.send(fresh,restored) { offsets.add(it) }
        assertEquals(listOf(262144L,524288L),offsets)
        assertTrue(store.entries().single().ready)
        assertFalse(store.body(restored).exists())
        assertEquals(data.size.toString(),fresh.call("/uploads/usage").str("usedBytes"))
        fresh.call("/messages",obj("conversationId" to chat,"content" to "file","attachmentIds" to listOf(restored.id)))
        fresh.client.newCall(fresh.mediaRequest("/attachments/"+restored.id+"/download").build()).execute().use {
            assertArrayEquals(data,it.body!!.bytes())
        }
        store.discard(restored)
        assertTrue(store.entries().isEmpty())
        fresh.logout()
    }
}
