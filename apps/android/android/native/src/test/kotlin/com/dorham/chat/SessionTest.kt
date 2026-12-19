package com.dorham.chat

import kotlinx.coroutines.*
import org.junit.Assert.*
import org.junit.Test
import java.io.IOException
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.RequestBody.Companion.toRequestBody

class SessionTest {
    @Test fun opensPreviousAndroidFixtureSession() {
        org.junit.Assume.assumeTrue(System.getenv("DORHAM_NATIVE_TEST")=="1" && System.getenv("DORHAM_TEST_264_USER")!=null)
        var saved:String?=requireNotNull(System.getenv("DORHAM_TEST_264_SEED"))
        val client=Api("http://127.0.0.1:3101",{ saved },{ saved=it })
        assertTrue(client.restore())
        val snapshot=client.call("/bootstrap")
        assertEquals(requireNotNull(System.getenv("DORHAM_TEST_264_USER")).lowercase(),snapshot.child("me").str("username").lowercase())
        val room=snapshot.rows("channels").first { it.str("name")=="general" }
        assertTrue(room.child("permissions").flag("view"))
        client.call("/features?platform=android&version=2.7.4&compatibility=1")
        val history=client.call("/conversations/"+room.str("conversationId")+"/messages")
        assertTrue(history.rows("messages").any { it.str("content")=="Hello from Discord Mobile 2.0.2!" })
        client.logout()
        assertNull(saved)
    }
    @Test fun ludoPathsAndYards() {
        for(offset in listOf(0,13,26,39)) {
            val cells=(0..56).map { ludoSquare(offset,it,0) }
            assertEquals(57,cells.distinct().size)
            // The four home lanes end on the four sides of the central square.
            assertEquals(listOf(111,97,113,127)[offset/13],cells.last())
            assertTrue(cells.all { it in 0..224 })
            assertEquals(4,(0..3).map { ludoSquare(offset,-1,it) }.distinct().size)
        }
    }
    @Test fun lockedDeviceDoesNotEraseSavedToken() {
        val api = Api("https://dorhamapp.ir", { error("locked") }, { fail("write on locked store") })
        assertTrue(runCatching { api.restore() }.isFailure)
    }

    @Test fun damagedRotationDoesNotOverwriteExistingValue() {
        val api = Api("https://dorhamapp.ir", { """{"token":"previous","rotation":{}}""" }, { fail("unexpected write") })
        assertTrue(runCatching { api.restore() }.isFailure)
    }

    @Test fun fixtureUpgradeAndChat() = runBlocking {
        org.junit.Assume.assumeTrue(System.getenv("DORHAM_NATIVE_TEST") == "1")
        var stored: String? = null
        fun client() = Api("http://127.0.0.1:3101", { stored }, { stored = it })
        val first = client()
        val name = "Native" + uuid().take(8)
        val login = obj("username" to name, "password" to uuid())
        val user = first.authenticate("register",login.deepCopy().apply { addProperty("displayName",name); addProperty("language","fa-IR") })
        first.call("/auth/recovery-acknowledge", Obj())
        val before = stored
        // Simulate process loss after a successful server rotation but before
        // the refreshed token can be committed on the client.
        val interrupted=Api("http://127.0.0.1:3101",{ stored },{ next ->
            if(next!=null && next.startsWith("{"))stored=next else throw IOException("Interrupted save")
        })
        assertTrue(runCatching { interrupted.restore() }.exceptionOrNull() is IOException)
        assertTrue(stored!!.contains("rotation"))
        val native = client()
        assertTrue(native.restore())
        assertNotEquals(before, stored)
        assertEquals(user.child("user").str("id"),native.call("/bootstrap").child("me").str("id"))
        val server = native.call("/servers",obj("name" to "Kotlin test")).str("id")
        val avatar=java.io.File("../../../web/public/profile-pictures/fox.webp").readBytes()
        native.uploadPicture(avatar)
        native.uploadPicture(avatar,server)
        val data = native.call("/bootstrap")
        assertTrue(data.child("me").str("avatar").startsWith("/avatars/"))
        assertTrue(data.rows("servers").first { it.str("id")==server }.str("icon").startsWith("/avatars/"))
        assertTrue(native.call("/servers/$server/members").rows("items").any { it.child("user").str("id")==data.child("me").str("id") })
        val invite=native.call("/servers/$server/invites",obj("hours" to 24,"uses" to 10))
        assertTrue(invite.str("code").isNotBlank() || invite.child("invite").str("code").isNotBlank())
        native.call("/profile",obj("displayName" to name,"status" to "online","bio" to "Kotlin","language" to "fa-IR"),"PATCH")
        val channels = data.rows("channels").filter { it.str("serverId") == server }
        val id = channels.first { it.str("kind") == "text" }.str("conversationId")
        val category=native.call("/servers/$server/categories",obj("name" to "Native category")).str("id")
        val roomId=channels.first { it.str("kind")=="text" }.str("id")
        native.call("/channels/$roomId",obj("categoryId" to category),"PATCH")
        assertEquals(category,native.call("/bootstrap").rows("channels").first { it.str("id")==roomId }.str("categoryId"))
        native.call("/categories/$category",obj("delete" to true),"PATCH")
        val custom=native.call("/servers/$server/invites",obj("hours" to 168,"uses" to 3,"channelId" to roomId))
        val code=custom.str("code").ifBlank { custom.child("invite").str("code") }
        assertTrue(native.call("/invites/$code/preview").str("serverName").isNotBlank())
        assertTrue(native.call("/servers/$server/moderation-log").has("events"))
        assertTrue(native.call("/uploads/usage").has("limitBytes"))
        val reservation=native.call("/attachments",obj("name" to "sample.webp","conversationId" to id,"size" to avatar.size,"resumable" to true))
        val attachment=reservation.str("id")
        val route="/attachments/$attachment"
        assertEquals("0",native.call("$route/transfer").str("offset"))
        val upload=native.mediaRequest("$route/content?offset=0").patch(avatar.toRequestBody("application/octet-stream".toMediaType())).build()
        native.client.newCall(upload).execute().use { assertEquals(200,it.code) }
        assertEquals("ready",native.call("$route/transfer").str("state"))
        native.call("/messages",obj("conversationId" to id,"content" to "file","attachmentIds" to listOf(attachment)))
        native.client.newCall(native.mediaRequest("$route/download").build()).execute().use {
            assertArrayEquals(avatar,it.body!!.bytes())
        }
        val ticket=native.call("$route/preview",Obj()).str("path")
        assertTrue(ticket.startsWith("/api/v1/attachments/$attachment/media?media_ticket="))
        val parts=java.io.ByteArrayOutputStream()
        for((start,end) in listOf(0 to 63,64 to avatar.lastIndex)) {
            val part=native.mediaRequest("$route/download").header("Range","bytes=$start-$end").build()
            native.client.newCall(part).execute().use {
                assertEquals(206,it.code)
                assertEquals("bytes $start-$end/"+avatar.size,it.header("Content-Range"))
                parts.write(it.body!!.bytes())
            }
        }
        assertArrayEquals(avatar,parts.toByteArray())
        val message = obj("conversationId" to id,"content" to "سلام Kotlin","attachmentIds" to emptyList<String>())
        native.call("/messages",message)
        native.call("/messages",message)
        val history = native.call("/conversations/$id/messages").rows("messages")
        assertEquals(1,history.count { it.str("content") == "سلام Kotlin" })
        assertTrue(native.call("/messages/search?server=$server&q=Kotlin").rows("messages").any { it.str("conversationId")==id })
        val mid=history.first { it.str("content")=="سلام Kotlin" }.str("id")
        native.call("/messages/$mid",obj("content" to "سلام Android"),"PATCH")
        native.call("/conversations/$id/pins/$mid",obj("pinned" to true),"PATCH")
        assertEquals(mid,native.call("/conversations/$id/pins").rows("messages").first().str("id"))
        assertTrue(native.call("/conversations/$id/messages?around=$mid").rows("messages").any { it.str("id")==mid })
        native.call("/conversations/$id/pins/$mid",obj("pinned" to false),"PATCH")
        assertTrue(native.call("/messages/search?conversation=$id&q=Android").rows("messages").any { it.str("id")==mid })
        native.call("/messages/$mid",obj("emoji" to "👍","removeReaction" to false),"PATCH")
        val connected = CompletableDeferred<Unit>()
        val directory=CompletableDeferred<Obj>()
        var wire = Realtime(native) { key,body ->
            if(key=="connected")connected.complete(Unit)
            if(key=="voice:directory" && body.rows("items").any { it.rows("members").size>=2 })directory.complete(body)
        }
        wire.start(this)
        try {
            withTimeout(12000) { connected.await() }
            val voice = channels.first { it.str("kind") == "voice" }.str("id")
            native.call("/voice/$voice/policy",obj("locked" to false,"userLimit" to 4,"tagMode" to "ALL","requiredTags" to emptyList<String>()),"PATCH")
            assertEquals("4",native.call("/bootstrap").rows("channels").first { it.str("id")==voice }.str("userLimit"))
            val joined = wire.ack("voice:join",obj("channelId" to voice,"eligible" to true,"recoverable" to true,"nativeKeepalive" to true))
            assertEquals(voice,joined.child("room").str("channelId"))
            assertTrue(wire.ack("share:audience",obj("watching" to emptyList<String>())).has("viewers"))
            wire.ack("voice:state",obj("muted" to true,"deafened" to false))
            val other=Api("http://127.0.0.1:3101",{null},{})
            val second="Guest"+uuid().take(7)
            val code=invite.str("code").ifEmpty { invite.child("invite").str("code") }
            other.authenticate("guest",obj("displayName" to second,"code" to code,"language" to "en-US"))
            val otherId=other.call("/bootstrap").child("me").str("id")
            val dm=native.call("/dms",obj("userId" to otherId)).str("id")
            native.call("/messages",obj("conversationId" to dm,"content" to "Direct","attachmentIds" to emptyList<String>()))
            assertEquals("Direct",other.call("/conversations/$dm/messages").rows("messages").last().str("content"))
            native.call("/dms/$dm/close",Obj())
            val ready=CompletableDeferred<Unit>()
            val secondWire=Realtime(other) { event,_ -> if(event=="connected")ready.complete(Unit) }
            secondWire.start(this)
            try {
                withTimeout(12000) { ready.await() }
                secondWire.ack("voice:join",obj("channelId" to voice,"eligible" to true,"recoverable" to true,"nativeKeepalive" to true))
                val visible=withTimeout(8000) { directory.await() }.rows("items").first { it.str("channelId")==voice }
                assertTrue(visible.rows("members").any { it.child("user").str("id")==otherId })
                wire.stop()
                val again=CompletableDeferred<Unit>()
                wire=Realtime(native) { key,_ -> if(key=="connected")again.complete(Unit) }
                wire.start(this)
                withTimeout(12000) { again.await() }
                val resumed=wire.ack("voice:resume",obj("channelId" to voice,"epoch" to joined.str("epoch"),
                    "resumeToken" to joined.str("resumeToken"),"nativeKeepalive" to true))
                assertEquals(joined.str("epoch"),resumed.str("epoch"))
                assertEquals(2,resumed.child("room").rows("members").size)
                wire.ack("voice:heartbeat",obj("eligible" to true))
                val lobby=native.call(gameUrl("/games"),obj("kind" to "four","channelId" to voice,"settings" to gameSettings("four",false)))
                val path=gameUrl("/games/"+lobby.str("id"))
                fun play(client:Api,kind:String,action:Obj?=null):Obj {
                    val cmd=obj("kind" to kind,"revision" to client.call(path).str("revision").toInt())
                    if(action!=null)cmd.add("action",action)
                    return client.call(path,cmd)
                }
                assertTrue(other.call(path).flag("canPlay"))
                play(other,"join")
                val match=play(native,"start")
                assertEquals("playing",match.str("status"))
                val firstSeat=match.child("state").str("turn").toInt()
                val mover=if(firstSeat==match.str("self").toInt())native else other
                val moved=play(mover,"action",obj("type" to "drop","column" to 3))
                assertNotEquals(match.child("state").get("board"),moved.child("state").get("board"))
                assertEquals(native.call(path).child("state").get("board"),other.call(path).child("state").get("board"))
                play(other,"leave")
                secondWire.ack("voice:leave")
            } finally { secondWire.stop();other.logout() }
            for(kind in games.keys) {
                val game=native.call(gameUrl("/games"),obj("kind" to kind,"channelId" to voice,"settings" to gameSettings(kind,true)))
                assertEquals(kind,game.str("kind"))
                native.call(gameUrl("/games/"+game.str("id")),obj("revision" to game.str("revision").toInt(),"kind" to "close"))
            }
            val chess=native.call("/chess",obj("channelId" to voice,"serverId" to server,"difficulty" to "Easy","mode" to "standard","minutes" to 5,"increment" to 0))
            assertEquals(64,chess.child("position").getAsJsonArray("board").size())
            val chessPath="/chess/"+chess.str("id")
            val moved=native.call(chessPath,obj("kind" to "action","revision" to chess.str("revision").toInt(),"action" to chess.rows("actions").first()))
            assertNotEquals(chess.child("position").get("board"),moved.child("position").get("board"))
            native.call(chessPath,obj("kind" to "resign","revision" to native.call(chessPath).str("revision").toInt()))
            wire.ack("voice:leave")
        } finally { wire.stop() }
        native.logout()
        assertNull(stored)
        assertEquals(user.child("user").str("id"),client().authenticate("login",login).child("user").str("id"))
        val recoveryClient=client()
        assertTrue(recoveryClient.restore())
        val codes=recoveryClient.call("/auth/recovery-codes",obj("password" to login.str("password")))
        val recoveryCode=codes.getAsJsonArray("codes").first().asString
        recoveryClient.logout()
        val password=uuid()
        client().authenticate("recover",obj("username" to name,"code" to recoveryCode,"password" to password))
        val recovered=client()
        val signedIn=recovered.authenticate("login",obj("username" to name,"password" to password))
        assertEquals(user.child("user").str("id"),signedIn.child("user").str("id"))
        assertTrue(recovered.call("/auth/sessions").rows("sessions").any { it.flag("current") })
        recovered.call("/auth/sessions/revoke",obj("all" to true))
        assertFalse(client().restore())
        assertNull(stored)
    }
}
