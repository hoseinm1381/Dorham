package com.dorham.chat

import java.net.*

internal object DorhamRoutePlugin {
    const val HOST = "127.0.0.1"
    @Volatile var backup = false
    fun proxy() = Proxy(Proxy.Type.HTTP, InetSocketAddress(HOST, RouteSocket.port))
    fun open(url: URL) = if (backup && url.host == "dorhamapp.ir" && url.protocol == "https") url.openConnection(proxy()) else url.openConnection()
}
