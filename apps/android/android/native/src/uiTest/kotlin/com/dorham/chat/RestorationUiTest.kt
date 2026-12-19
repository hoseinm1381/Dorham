package com.dorham.chat

import android.net.Uri
import android.text.Spanned
import android.text.style.BackgroundColorSpan
import android.view.View
import android.widget.EditText
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk=[34,35],qualifiers="en-rUS-w360dp-h740dp")
class RestorationUiTest {
    private fun exercise(block:MainActivity.()->Unit) {
        val c=Robolectric.buildActivity(MainActivity::class.java)
        val host=c.get()
        host.updater=NativeUpdate(host) { throw java.io.IOException("No external requests") }
        c.setup()
        try {
            host.prefs.edit().clear().commit()
            host.offline=true
            host.data=obj("me" to obj("id" to "alice","displayName" to "Alice"),
                "servers" to listOf(obj("id" to "s","name" to "Dorham")),
                "channels" to listOf(obj("id" to "ch","serverId" to "s","kind" to "text","conversationId" to "cv",
                    "name" to "English","permissions" to obj("view" to true))))
            host.block()
        } finally { c.pause().stop().destroy() }
    }

    @Test fun updateDefersDuringEditingAndHonorsReminder()=exercise {
        val file=org.json.JSONObject().put("versionCode",2007005)
        updater.snooze(file)
        val now=System.currentTimeMillis()
        assertTrue(updater.reminderDelay(2007005,now) in 3590000L..3600000L)
        assertEquals(0L,updater.reminderDelay(2007006,now))
        assertEquals(0L,updater.reminderDelay(2007005,now+3600001L))
        prefs.edit().putString("draft.edit.alice.cv","dirty").apply()
        assertTrue(kotlinx.coroutines.runBlocking { updater.waitingForWork() })
        prefs.edit().remove("draft.edit.alice.cv").apply()
        assertFalse(kotlinx.coroutines.runBlocking { updater.waitingForWork() })
        importing=true
        assertTrue(kotlinx.coroutines.runBlocking { updater.waitingForWork() })
    }

    @Test fun migratedDraftRetainsReplyFilesEditAndNewerText()=exercise {
        prefs.edit().putString("draft.alice.cv","newer").apply()
        val files=listOf(obj("id" to "active","name" to "photo.jpg","expiresAt" to System.currentTimeMillis()+60000),
            obj("id" to "old","name" to "expired.jpg","expiresAt" to 2))
        importDraft("alice","cv",obj("text" to "old","replyId" to "r1","editingId" to "e1","editText" to "edit","files" to files))
        assertEquals("newer",prefs.getString("draft.alice.cv",null))
        assertEquals("r1",chatDraft("alice","cv").str("replyId"))
        assertEquals("photo.jpg",chatDraft("alice","cv").rows("files").single().str("name"))
        assertEquals("edit",pendingEdit("cv")?.str("editText"))
        assertNull(pendingEdit("other"))
    }
    @Test fun recoveredQueueRequiresReview() {
        val item=obj("conversationId" to "cv","content" to "send later","requestId" to "id1","tts" to true)
        val payload=reviewedPayload(item,setOf("cv"))!!
        assertTrue(payload.flag("review"))
        assertFalse(payload.flag("tts"))
        assertNull(reviewedPayload(item,setOf("other")))
    }
    @Test fun settingsAndAlertOverrides()=exercise {
        val rule=obj("mode" to "silent","until" to 0)
        importPreferences("alice",obj("activity" to obj("alerts" to obj("s" to rule)),
            "classic" to true,"palette" to "forest","levels" to obj("u1" to 62),
            "music" to obj("favorites" to listOf("favorite"))))
        assertEquals("s",alertSource("cv"))
        syncAlertPolicy()
        assertTrue("cv" in NotificationStore(this).mutedChats(BASE,"alice"))
        prefs.edit().putString("alerts.alice.cv","all").apply()
        assertEquals("cv",alertSource("cv"))
        syncAlertPolicy()
        assertFalse("cv" in NotificationStore(this).mutedChats(BASE,"alice"))
        assertEquals(62,prefs.getInt("voiceLevel.alice.u1",0))
        assertEquals("Forest",prefs.getString("palette",null))
        assertTrue(prefs.getBoolean("musicFavorite.alice.favorite",false))
        val box=column()
        val query=EditText(this)
        filterSettings(box,query)
        val button=button("Notifications") {}
        add(box,button)
        query.setText("voice")
        assertEquals(View.GONE,button.visibility)
        query.setText("notifi")
        assertEquals(View.VISIBLE,button.visibility)
    }
    @Test fun mentionRangesAndChannelLinks()=exercise {
        val item=obj("mentions" to listOf(obj("username" to "Alice","userId" to "alice")))
        val text=highlightMentions("Hi @alice email@alice @alice2",item,"alice") as Spanned
        assertEquals(1,text.getSpans(0,text.length,BackgroundColorSpan::class.java).size)
        assertFalse(openChannelLink(Uri.parse("https://other.invalid/?server=s&channel=ch")))
        assertTrue(openChannelLink(Uri.parse("$BASE/?server=s&channel=ch")))
        assertEquals("cv",current)
        val root=column()
        previousChanges(root)
        assertEquals(70,root.childCount)
    }
}