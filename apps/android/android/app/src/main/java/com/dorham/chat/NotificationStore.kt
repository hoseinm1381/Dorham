package com.dorham.chat

import android.content.Context
import android.util.Log
import org.json.JSONObject

internal class NotificationStore(context: Context) {
    companion object {
        private const val TAG = "DorhamNotifStore"
        private const val KEY_ALIAS = "dorham.notifications.v1"
        val guard = Any()
    }

    val prefs = context.getSharedPreferences("dorham.notifications", 0)

    fun credential(): String? = synchronized(guard) {
        val encoded = prefs.getString("protectedCredential", null) ?: return@synchronized null
        try {
            KeystoreCipher.decrypt(alias = KEY_ALIAS, encoded = encoded, createIfMissing = true, minBytes = 28)
        } catch (error: Exception) {
            Log.w(TAG, "Stored notification credential could not be decrypted; clearing: ${error.javaClass.simpleName}")
            prefs.edit().remove("protectedCredential").commit()
            null
        }
    }

    fun save(
        credential: String,
        origin: String,
        account: String,
        language: String,
        generation: Long,
    ) = synchronized(guard) {
        require(generation == prefs.getLong("sessionGeneration", 0))
        require(credential.length in 32..128 && NotificationPolicy.identifier(account))
        val encoded = KeystoreCipher.encrypt(KEY_ALIAS, credential)
        val saved = prefs.edit()
            .putString("protectedCredential", encoded)
            .putString("origin", NotificationPolicy.origin(origin))
            .putString("accountId", account)
            .putString("language", language)
            .putBoolean("enabled", true)
            .commit()
        require(saved)
    }

    fun clear(disable: Boolean = true) = synchronized(guard) {
        val edit = prefs.edit()
            .remove("protectedCredential")
            .remove("accountId")
            .remove("handled")
        if (disable) {
            edit.putBoolean("enabled", false)
                .putLong("sessionGeneration", prefs.getLong("sessionGeneration", 0) + 1)
        }
        edit.commit()
    }

    fun handled(): List<String> = synchronized(guard) {
        prefs.getString("handled", "").orEmpty().split(',').filter { it.isNotEmpty() }
    }

    fun remember(id: String) = synchronized(guard) {
        val updated = NotificationPolicy.remember(handled(), id).joinToString(",")
        require(prefs.edit().putString("handled", updated).commit())
    }

    private fun chatScope(origin: String, account: String): String {
        require(NotificationPolicy.identifier(account))
        return TransferCachePolicy.sha256Hex("${NotificationPolicy.origin(origin)}\u0000$account")
    }

    fun mutedChats(origin: String, account: String): Set<String> = synchronized(guard) {
        prefs.getStringSet("mutedChats.${chatScope(origin, account)}", emptySet()).orEmpty().toSet()
    }

    fun setChatMuted(origin: String, account: String, conversation: String, muted: Boolean) = synchronized(guard) {
        require(NotificationPolicy.identifier(conversation))
        val chats = mutedChats(origin, account).toMutableSet()
        if (muted) chats.add(conversation) else chats.remove(conversation)
        require(chats.size <= 4096)
        require(prefs.edit().putStringSet("mutedChats.${chatScope(origin, account)}", chats).commit())
    }

    fun replaceRules(origin: String, account: String, muted: Set<String>, times: JSONObject) = synchronized(guard) {
        require(muted.size <= 4096 && muted.all { NotificationPolicy.identifier(it) })
        val quiet = JSONObject()
        val now = System.currentTimeMillis()
        for (id in times.keys()) {
            require(NotificationPolicy.identifier(id))
            val until = times.getLong(id)
            if (until > now) quiet.put(id, until)
        }
        val suffix = chatScope(origin, account)
        prefs.edit()
            .putStringSet("mutedChats.$suffix", muted)
            .putString("quietTimes.$suffix", quiet.toString())
            .apply()
    }

    fun setQuietTimes(origin: String, account: String, times: JSONObject) = synchronized(guard) {
        val safe = JSONObject()
        val now = System.currentTimeMillis()
        for (conversation in times.keys()) {
            require(NotificationPolicy.identifier(conversation))
            val until = times.getLong(conversation)
            if (until > now) safe.put(conversation, until)
        }
        require(prefs.edit().putString("quietTimes.${chatScope(origin, account)}", safe.toString()).commit())
    }

    fun reserveChatAlert(conversation: String, now: Long): Boolean = synchronized(guard) {
        val origin = prefs.getString("origin", "").orEmpty()
        val account = prefs.getString("accountId", "").orEmpty()
        val scope = chatScope(origin, account)
        val quiet = prefs.getString("quietTimes.$scope", "{}") ?: "{}"
        if (JSONObject(quiet).optLong(conversation, 0L) > now) return@synchronized false

        val key = "chatAlertTimes.$scope"
        val times = runCatching { JSONObject(prefs.getString(key, "{}") ?: "{}") }
            .getOrElse { JSONObject() }
        val previous = times.keys().asSequence().associateWith { times.optLong(it) }
        if (!NotificationPolicy.shouldAlert(conversation, mutedChats(origin, account), previous, now)) {
            return@synchronized false
        }

        val recent = JSONObject()
        for (id in times.keys()) {
            val at = times.optLong(id)
            if (at <= now && now - at < NotificationPolicy.ALERT_GAP_MILLIS) {
                recent.put(id, at)
            }
        }
        if (recent.length() >= 4096) return@synchronized false
        recent.put(conversation, now)
        require(prefs.edit().putString(key, recent.toString()).commit())
        true
    }
}
