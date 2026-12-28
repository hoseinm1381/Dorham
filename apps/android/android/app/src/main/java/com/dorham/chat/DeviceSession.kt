package com.dorham.chat

import android.content.Context

internal class DeviceSession(private val context: Context) {
    companion object {
        private const val KEY_ALIAS = "dorham.refresh.v1"
        private const val PREFS_NAME = "dorham.secrets"
        private const val KEY_VALUE = "value"
    }

    fun read(): String? {
        val prefs = context.getSharedPreferences(PREFS_NAME, 0)
        val ciphertext = prefs.getString(KEY_VALUE, null) ?: return null
        return KeystoreCipher.decrypt(
            alias = KEY_ALIAS,
            encoded = ciphertext,
            createIfMissing = false,
            minBytes = 12,
        )
    }

    fun write(value: String?) {
        val prefs = context.getSharedPreferences(PREFS_NAME, 0)
        val stored = if (value == null) {
            prefs.edit().remove(KEY_VALUE).commit()
        } else {
            val encoded = KeystoreCipher.encrypt(KEY_ALIAS, value)
            prefs.edit().putString(KEY_VALUE, encoded).commit()
        }
        check(stored) { "Failed to write the device credential" }
        if (value == null) {
            DorhamNotificationService.reset(context)
        }
    }
}
