package com.dorham.chat

import android.view.View
import android.widget.*
import androidx.core.widget.doAfterTextChanged
import com.google.gson.JsonParser
import kotlinx.coroutines.*

internal fun MainActivity.filterSettings(box:LinearLayout,search:EditText) {
    val empty=text(t("No matching settings","نتیجه‌ای پیدا نشد"),14,SUB).apply { visibility=View.GONE }
    add(box,empty)
    search.doAfterTextChanged {
        val query=it.toString().trim()
        var hits=0
        for(i in 0 until box.childCount) {
            val child=box.getChildAt(i)
            if(child===search || child===empty)continue
            val label=(child as? TextView)?.text?.toString().orEmpty()+" "+(child as? TextView)?.hint?.toString().orEmpty()
            val visible=query.isEmpty() || label.contains(query,true)
            child.visibility=if(visible)View.VISIBLE else View.GONE
            if(visible)hits++
        }
        empty.visibility=if(hits==0)View.VISIBLE else View.GONE
    }
}
internal fun MainActivity.previousChanges(box:LinearLayout) {
    val items=assets.open("history.json").bufferedReader().use { JsonParser.parseReader(it).asJsonArray }
    for(raw in items) {
        val item=raw.asJsonObject
        val note=text(item.str(if(fa)"fa" else "en"),15,SUB).apply { visibility=View.GONE }
        add(box,button(item.str("version")) { note.visibility=if(note.visibility==View.GONE)View.VISIBLE else View.GONE })
        add(box,note)
    }
}
internal fun MainActivity.inviteBrand(box:LinearLayout,code:String) {
    if(!code.matches(Regex("[a-zA-Z0-9_-]{10,100}")))return
    val token=generation
    val card=column()
    add(box,card,false,0)
    scope.launch {
        val info=runCatching { withContext(Dispatchers.IO) { api.invitation(code) } }.getOrNull() ?: return@launch
        if(token!=generation || info.str("name").isBlank())return@launch
        if(info.str("banner").isNotEmpty())portrait(card,info.str("banner"),info.str("name"),100)
        add(card,text(info.str("name"),20,LILAC))
        if(info.str("blurb").isNotEmpty())add(card,text(info.str("blurb"),14,SUB))
    }
}
internal fun MainActivity.showAnnouncements(panel:LinearLayout) {
    if(offline)return
    val token=generation
    scope.launch {
        val info=runCatching { request("/features?platform=android&version=2.7.4&compatibility=1") }.getOrNull() ?: return@launch
        if(generation!=token)return@launch
        panel.removeAllViews()
        val notes=info.rows("announcements").map { it.str(if(fa)"fa" else "en").ifBlank { it.str("en") } }.filter { it.isNotBlank() }
        if(notes.isNotEmpty())add(panel,button(notes.first().take(78),HIGHLIGHT) {
            activeDialog=android.app.AlertDialog.Builder(this@showAnnouncements)
                .setTitle(t("Announcements","اطلاعیه‌ها")).setMessage(notes.joinToString("\n\n"))
                .setPositiveButton(android.R.string.ok,null).show()
        }.apply { maxLines=2 })
        val next=info.str("announcementBoundary").toLongOrNull() ?: return@launch
        if(next>System.currentTimeMillis()) {
            delay((next-System.currentTimeMillis()).coerceAtLeast(1500L))
            if(token==generation)showAnnouncements(panel)
        }
    }
}