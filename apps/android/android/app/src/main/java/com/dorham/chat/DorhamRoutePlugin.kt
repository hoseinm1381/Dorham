package com.dorham.chat

import androidx.webkit.ProxyConfig
import androidx.webkit.ProxyController
import androidx.webkit.WebViewFeature
import com.getcapacitor.Plugin
import com.getcapacitor.PluginCall
import com.getcapacitor.PluginMethod
import com.getcapacitor.annotation.CapacitorPlugin
import java.net.InetSocketAddress
import java.net.Proxy
import java.net.URL
import java.util.concurrent.Executor

@CapacitorPlugin(name = "DorhamRoute")
class DorhamRoutePlugin : Plugin() {
    companion object {
        const val HOST = "127.0.0.1"
        val PORT get() = RouteSocket.port
        @Volatile internal var backup = false
        fun open(url: URL) = if (backup && url.protocol == "https" && url.host == "dorhamapp.ir" && url.port in listOf(-1,443)) {
            url.openConnection(Proxy(Proxy.Type.HTTP, InetSocketAddress(HOST, PORT)))
        } else url.openConnection()
    }

    @PluginMethod fun select(call: PluginCall) {
        val alternate = call.getBoolean("alternate", false) == true
        activity.runOnUiThread {
            try {
                if (!WebViewFeature.isFeatureSupported(WebViewFeature.PROXY_OVERRIDE)) {
                    if (alternate) call.reject("Update Android System WebView to use the backup connection.")
                    else call.resolve()
                    return@runOnUiThread
                }
                val done = Runnable { backup = alternate; call.resolve(com.getcapacitor.JSObject().put("port", if (alternate) PORT else 0)) }
                val executor = Executor { it.run() }
                if (!alternate) {
                    ProxyController.getInstance().clearProxyOverride(executor, done)
                } else {
                    if (!WebViewFeature.isFeatureSupported(WebViewFeature.PROXY_OVERRIDE_REVERSE_BYPASS)) {
                        call.reject("Update Android System WebView to use the backup connection.")
                        return@runOnUiThread
                    }
                    val config = ProxyConfig.Builder().addProxyRule("http://$HOST:$PORT")
                        .addBypassRule("dorhamapp.ir").addBypassRule("voice.dorhamapp.ir")
                        .setReverseBypassEnabled(true).build()
                    ProxyController.getInstance().setProxyOverride(config, executor, done)
                }
            } catch (_: Exception) { call.reject("Could not select the connection.") }
        }
    }
}
