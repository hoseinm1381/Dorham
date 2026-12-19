package com.dorham.chat

import org.junit.Assert.assertEquals
import org.junit.Test

class InboxIndexTest {
    private val index = InboxIndex(listOf(
        InboxEntry("a", "Alex", "@Alex1", false),
        InboxEntry("b", "کیوان", "@K1", true),
        InboxEntry("c", "#general", "Squad", true)
    ))

    @Test fun stableOrderAndFilters() {
        assertEquals(listOf("b", "c", "a"), index.search("", false).map { it.id })
        assertEquals(emptyList<InboxEntry>(), index.search("alex", true))
        assertEquals("c", index.search("sQUad   gen", true).single().id)
        assertEquals("b", index.search("كيوان", false).single().id)
        assertEquals("b", index.search("@k1", false).single().id)
        assertEquals(emptyList<InboxEntry>(), InboxIndex(emptyList()).search("", false))
    }
}
