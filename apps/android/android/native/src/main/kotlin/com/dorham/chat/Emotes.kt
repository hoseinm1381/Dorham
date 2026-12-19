package com.dorham.chat

import android.graphics.*
import android.text.SpannableString
import android.text.style.ImageSpan
import android.widget.*
import androidx.core.widget.doAfterTextChanged
import kotlinx.coroutines.*
import com.google.gson.JsonParser

private val icons=android.util.LruCache<String,Bitmap>(80)
private val codes=Regex(":((?:emoji|dorham)-[a-z0-9-]+|dx-[a-f0-9-]{36}):")
private val legacy=mapOf("emoji-thumbs-up" to "👍","emoji-heart" to "❤️","emoji-laughing" to "😂","emoji-party" to "🎉","emoji-checkmark" to "✅")
internal fun MainActivity.loadEmotes() {
    if(emotes.isNotEmpty() || emoteLoad?.isActive==true)return
    val account=me.str("id")
    emoteLoad=scope.launch {
        val local=withContext(Dispatchers.IO) {
            assets.open("emotes/index.json").bufferedReader().use { JsonParser.parseReader(it).asJsonArray.map { x->x.asJsonObject } }
        }
        if(account!=me.str("id"))return@launch
        emotes=local
        val remote=if(offline)emptyList() else runCatching { request("/features").rows("catalog") }.getOrDefault(emptyList())
        if(account==me.str("id")) {
            emotes=local+remote.filter { it.flag("active") && it.str("kind") in listOf("emoji","sticker") }
            emoteRefresh?.invoke()
        }
    }
}
private fun MainActivity.localIcon(id:String):Bitmap? {
    if(!id.matches(Regex("(?:emoji|dorham)-[a-z0-9-]{1,70}")))return null
    return icons.get(id) ?: runCatching { assets.open("emotes/$id.webp").use { BitmapFactory.decodeStream(it) } }.getOrNull()?.also { icons.put(id,it) }
}
internal fun MainActivity.renderEmoji(label:TextView) {
    val raw=label.text.toString()
    if(':' !in raw)return
    val spans=SpannableString(label.text)
    val seen=generation
    for(match in codes.findAll(raw).take(32)) {
        val id=match.groupValues[1]
        fun applyIcon(bitmap:Bitmap) {
            if(generation!=seen || label.text.toString()!=raw)return
            val drawable=android.graphics.drawable.BitmapDrawable(resources,bitmap)
            val side=dp(if(raw==match.value)64 else 21)
            drawable.setBounds(0,0,side,side)
            spans.setSpan(ImageSpan(drawable),match.range.first,match.range.last+1,33)
            label.text=spans
        }
        if(id.startsWith("dx-")) {
            val url=emotes.find { it.str("id")==id.drop(3) }?.str("url") ?: continue
            publicPictures.get(url)?.let { applyIcon(it) } ?: scope.launch {
                val temp=ImageView(this@renderEmoji)
                bindPicture(temp,url)
                repeat(40) {
                    delay(100)
                    if(generation!=seen || label.text.toString()!=raw)return@launch
                    publicPictures.get(url)?.let { applyIcon(it);return@launch }
                }
            }
        } else localIcon(id)?.let { applyIcon(it) }
    }
}
internal fun MainActivity.catalogPicker(reaction:Boolean,insert:(String)->Unit) {
    loadEmotes()
    val dialog=android.app.Dialog(this)
    val panel=column().apply { setPadding(dp(12),dp(10),dp(12),dp(12));setBackgroundColor(SURFACE) }
    val search=input(t("Search emojis","جستجوی شکلک"))
    add(panel,search)
    val keep=checkRow(t("Keep open","باز بماند"),false)
    if(!reaction)add(panel,keep)
    val groups=Spinner(this)
    add(panel,groups)
    val grid=GridLayout(this).apply { columnCount=5 }
    add(panel,ScrollView(this).apply { addView(grid) },true)
    val sid=data.rows("channels").find { it.str("conversationId")==current }?.str("serverId")
    fun render() {
        grid.removeAllViews()
        for(item in emotes) {
            val id=item.str("id")
            val custom=item.has("kind")
            if(custom && (!item.flag("usable") || (reaction && item.str("kind")=="sticker") || (item.str("serverId").isNotBlank() && item.str("serverId")!=sid)))continue
            val group=item.str("category").ifBlank { "Custom" }
            if(groups.selectedItemPosition>0 && group!=groups.selectedItem.toString())continue
            if(!item.toString().contains(search.text.toString(),true))continue
            val tile=ImageView(this).apply {
                setPadding(dp(5),dp(5),dp(5),dp(5));contentDescription=item.str("label")
                if(custom)bindPicture(this,item.str("url")) else setImageBitmap(localIcon(id))
                setOnClickListener {
                    if(!keep.isChecked)dialog.dismiss()
                    insert(if(custom)":dx-$id:" else if(reaction)legacy[id] ?: ":$id:" else ":$id:")
                }
            }
            grid.addView(tile,GridLayout.LayoutParams().apply { width=dp(48);height=dp(48) })
        }
    }
    groups.adapter=ArrayAdapter(this,android.R.layout.simple_spinner_dropdown_item,listOf(t("All","همه"),"expressions","gaming","reactions","dorham-exclusive","Custom"))
    groups.onItemSelectedListener=object:AdapterView.OnItemSelectedListener {
        override fun onNothingSelected(p:AdapterView<*>?) {}
        override fun onItemSelected(p:AdapterView<*>?,v:android.view.View?,i:Int,l:Long)=render()
    }
    search.doAfterTextChanged { render() }
    dialog.setContentView(panel);activeDialog=dialog;dialog.show()
    dialog.window?.setLayout(-1,(resources.displayMetrics.heightPixels*.72).toInt())
    render()
    scope.launch { emoteLoad?.join();if(dialog.isShowing)render() }
}
