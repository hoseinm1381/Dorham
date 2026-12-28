package com.dorham.chat

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.util.Log
import com.getcapacitor.Plugin
import com.getcapacitor.PluginCall
import com.getcapacitor.PluginMethod
import com.getcapacitor.annotation.CapacitorPlugin

@CapacitorPlugin(name = "DorhamClipboard")
class DorhamClipboardPlugin : Plugin() {
    companion object {
        private const val TAG = "DorhamClipboard"
        private const val MAX_TEXT_LENGTH = 16000
    }

    @PluginMethod
    fun write(call: PluginCall) {
        val text = call.getString("text")
        if (text == null || text.length > MAX_TEXT_LENGTH) {
            call.reject("Invalid message text.")
            return
        }
        activity.runOnUiThread {
            try {
                val clipboard = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                clipboard.setPrimaryClip(ClipData.newPlainText("Dorham message", text))
                call.resolve()
            } catch (error: Exception) {
                Log.w(TAG, "Clipboard write failed: ${error.javaClass.simpleName}")
                call.reject("Could not copy this message.")
            }
        }
    }
}
