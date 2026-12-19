package com.dorham.chat

import com.getcapacitor.JSObject
import com.getcapacitor.Plugin
import com.getcapacitor.PluginCall
import com.getcapacitor.PluginMethod
import com.getcapacitor.annotation.CapacitorPlugin

@CapacitorPlugin(name = "DorhamSecrets")
class DorhamSecretsPlugin : Plugin() {
    // 2.7 used a fixed server and had its own account cache. Never expose
    // a saved credential here, or rotate it until the normal refresh request.
    @PluginMethod fun previousClient(call: PluginCall) {
        val ui = context.getSharedPreferences("native.ui", 0)
        val migrated = java.io.File(context.noBackupFilesDir, "native-chat").isDirectory || ui.all.isNotEmpty()
        val result = JSObject().put("nativeClient", migrated)
        if (migrated) {
            result.put("signedIn", context.getSharedPreferences("dorham.secrets", 0).contains("value"))
            if (ui.contains("autoUpdate")) result.put("autoUpdate", ui.getBoolean("autoUpdate", true))
        }
        call.resolve(result)
    }
    @PluginMethod fun get(call: PluginCall) {
        try {
            val saved = DeviceSession(context).read()
            call.resolve(JSObject().put("value", saved ?: org.json.JSONObject.NULL))
        } catch (e: Exception) {
            // Android can briefly lock Keystore while resuming or unlocking. A failed
            // read must never destroy the only copy of a pending token rotation.
            call.reject("Cannot unlock the saved sign-in yet. Unlock this device and retry.", e)
        }
    }
    @PluginMethod fun set(call: PluginCall) {
        try {
            DeviceSession(context).write(call.getString("value"))
            call.resolve()
        } catch (e: Exception) { call.reject("Protected storage is unavailable", e) }
    }
}
