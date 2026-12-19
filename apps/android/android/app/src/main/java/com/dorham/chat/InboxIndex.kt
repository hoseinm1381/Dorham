package com.dorham.chat

import java.util.Locale

internal data class InboxEntry(val id: String, val title: String, val subtitle: String, val unread: Boolean)

/** Keep the original recency order within each unread/read group. */
internal class InboxIndex(entries: List<InboxEntry>) {
    private fun normalize(value: String) = value.lowercase(Locale.ROOT)
        .replace('ي', 'ی').replace('ك', 'ک').replace("\u200c", "").trim()

    private val rows = entries.sortedByDescending { it.unread }.map {
        it to normalize("${it.title} ${it.subtitle}")
    }

    fun search(query: String, unreadOnly: Boolean): List<InboxEntry> {
        val words = normalize(query).split(' ').filter { it.isNotEmpty() }
        return rows.filter { (entry, label) ->
            (!unreadOnly || entry.unread) && words.all { it in label }
        }.map { it.first }
    }
}
