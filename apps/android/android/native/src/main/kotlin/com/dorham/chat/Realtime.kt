package com.dorham.chat

import com.google.gson.JsonParser
import kotlinx.coroutines.*
import okhttp3.*
import java.io.IOException
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicLong

/** Engine.IO 4 with the default Socket.IO namespace used by Dorham. */
internal class Realtime(private val api: Api, private val event: (String,Obj) -> Unit) {
    private val next = AtomicLong()
    private val pending = ConcurrentHashMap<Long, CompletableDeferred<Obj>>()
    private var runner: Job? = null
    @Volatile private var socket: WebSocket? = null

    fun start(scope: CoroutineScope) {
        if (runner?.isActive == true) return
        runner = scope.launch(Dispatchers.IO) {
            var pause = 750L
            while (isActive) {
                val closed = CompletableDeferred<Unit>()
                val ready = CompletableDeferred<Unit>()
                var ws: WebSocket? = null
                try {
                    if(pause>750L)api.call("/auth/me")
                    val auth = api.credentials().toString()
                    val request = Request.Builder().url(api.origin + "/socket.io/?EIO=4&transport=websocket")
                        .header("Origin","https://localhost").build()
                    ws = api.client.newBuilder().pingInterval(25,java.util.concurrent.TimeUnit.SECONDS)
                        .build().newWebSocket(request, object : WebSocketListener() {
                        override fun onMessage(web: WebSocket, text: String) {
                            if (closed.isCompleted) return
                            try {
                                when {
                                    text.startsWith("0") -> web.send("40" + auth)
                                    text.startsWith("2") -> web.send("3" + text.drop(1))
                                    text.startsWith("40") -> ready.complete(Unit)
                                    text.startsWith("42") -> {
                                        val start=text.indexOf('[')
                                        val values = JsonParser.parseString(text.substring(start)).asJsonArray
                                        val body=if(values.size()>1)values[1] else null
                                        val payload=when {
                                            body==null -> Obj()
                                            body.isJsonObject -> body.asJsonObject
                                            body.isJsonArray -> Obj().apply { add("items",body) }
                                            else -> Obj()
                                        }
                                        if(values[0].asString=="connection:probe") {
                                            val ack=text.substring(2,start).toLongOrNull()
                                            if(ack!=null && payload==obj("version" to 1))web.send("43$ack"+"[$payload]")
                                        } else event(values[0].asString,payload)
                                    }
                                    text.startsWith("43") -> {
                                        val start = text.indexOf('[')
                                        val id = text.substring(2,start).toLong()
                                        val answer = JsonParser.parseString(text.substring(start)).asJsonArray[0].asJsonObject
                                        val waiting = pending.remove(id) ?: return
                                        if (answer.flag("ok")) waiting.complete(answer.child("data"))
                                        else waiting.completeExceptionally(IOException(answer.child("error").str("message").ifEmpty { "Action failed" }))
                                    }
                                    text.startsWith("41") || text.startsWith("44") -> closed.complete(Unit)
                                }
                            } catch (_: Exception) { closed.complete(Unit) }
                        }
                        override fun onClosing(web: WebSocket, code: Int, reason: String) { closed.complete(Unit) }
                        override fun onFailure(web: WebSocket, t: Throwable, response: Response?) { closed.complete(Unit) }
                    })
                    closed.invokeOnCompletion { ready.completeExceptionally(IOException("Disconnected")) }
                    withTimeout(15000) { ready.await() }
                    socket = ws
                    pause = 750L
                    event("connected",Obj())
                    closed.await()
                } catch (e:Refused) {
                    if(e.code=="REFRESH_INVALID") {
                        event("revoked",Obj())
                        return@launch
                    }
                } catch (_: Exception) {
                    ensureActive()
                } finally {
                    closed.complete(Unit)
                    ws?.cancel()
                    socket = null
                    pending.values.forEach { it.completeExceptionally(IOException("Disconnected")) }
                    pending.clear()
                    event("disconnected",Obj())
                }
                delay(pause)
                pause = (pause * 2).coerceAtMost(20000L)
            }
        }
    }
    suspend fun ack(action: String, body: Obj = Obj()): Obj {
        val ws = socket ?: throw IOException("Reconnecting")
        val id = next.incrementAndGet()
        if (!body.has("requestId")) body.addProperty("requestId",uuid())
        val reply = CompletableDeferred<Obj>()
        pending[id] = reply
        try {
            if (!ws.send("42$id" + gson.toJson(listOf(action,body)))) throw IOException("Disconnected")
            return withTimeout(15000) { reply.await() }
        } finally { pending.remove(id) }
    }
    fun stop() { runner?.cancel(); socket?.cancel() }
}
