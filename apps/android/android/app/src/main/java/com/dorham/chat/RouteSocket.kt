package com.dorham.chat

import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okio.ByteString
import okio.ByteString.Companion.toByteString
import java.net.ServerSocket
import java.net.InetAddress
import java.net.Socket
import java.net.Proxy
import java.util.concurrent.TimeUnit
import java.util.concurrent.Semaphore
import kotlin.concurrent.thread

// A loopback-only bridge. The inner TLS session still belongs to WebView / the native HTTPS client.
internal object RouteSocket {
    private val slots = Semaphore(48)
    private val client = OkHttpClient.Builder().proxy(Proxy.NO_PROXY).followRedirects(false)
        .connectTimeout(7, TimeUnit.SECONDS).pingInterval(25, TimeUnit.SECONDS).build()
    private val request = Request.Builder().url("wss://dorham.bot-keep.xyz/dorham/v1").build()
    val port: Int by lazy {
        val server = ServerSocket(0, 32, InetAddress.getByName("127.0.0.1"))
        thread(isDaemon = true, name = "Dorham route") {
            while (!server.isClosed) {
                val peer = server.accept()
                if (!slots.tryAcquire()) { peer.close(); continue }
                thread(isDaemon = true) {
                    try { peer.use { serve(it) } } catch (_: Exception) { peer.close() }
                    finally { slots.release() }
                }
            }
        }
        server.localPort
    }

    private fun serve(peer: Socket) {
        if (!DorhamRoutePlugin.backup) return
        peer.tcpNoDelay = true
        peer.soTimeout = 5000
        val input = peer.getInputStream().buffered()
        val out = peer.getOutputStream()
        val first = input.read()
        if (first == 'C'.code) {
            val head = StringBuilder("C")
            while (!head.endsWith("\r\n\r\n")) {
                val b = input.read()
                if (b < 0 || head.length >= 8192) return
                head.append(b.toChar())
            }
            if (head.toString().substringBefore("\r\n") !in listOf("CONNECT dorhamapp.ir:443 HTTP/1.1","CONNECT voice.dorhamapp.ir:443 HTTP/1.1")) return
            out.write("HTTP/1.1 200 Connection Established\r\n\r\n".toByteArray())
        } else if (first != 0) return
        peer.soTimeout = 155000
        val ws = client.newWebSocket(request, object : WebSocketListener() {
            override fun onMessage(webSocket: WebSocket, bytes: ByteString) {
                try { bytes.write(out) } catch (_: Exception) { webSocket.cancel(); peer.close() }
            }
            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) { peer.close() }
            override fun onClosing(webSocket: WebSocket, code: Int, reason: String) { peer.close() }
        })
        try {
            val block = ByteArray(32768)
            var offset = if (first == 0) 1 else 0
            while (!peer.isClosed) {
                val count = input.read(block,offset,block.size-offset)
                if (count < 0) break
                while (ws.queueSize() > 524288 && !peer.isClosed) Thread.sleep(8)
                if (!ws.send(block.toByteString(0,count+offset))) break
                offset = 0
            }
        } finally { ws.cancel() }
    }
}
