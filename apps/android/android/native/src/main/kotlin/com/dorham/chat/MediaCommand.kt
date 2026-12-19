package com.dorham.chat

import com.google.gson.JsonParser
import kotlinx.coroutines.CompletableDeferred
import org.json.JSONObject
import org.json.JSONArray

internal class MediaCommand(source:Obj) {
    val data = JSONObject(source.toString())
    val result = CompletableDeferred<Obj>()
    fun resolve(value:JSONObject=JSONObject()) { result.complete(JsonParser.parseString(value.toString()).asJsonObject) }
    fun reject(message:String?,cause:Exception?=null) { result.completeExceptionally(IllegalStateException(message,cause)) }
    fun getArray(key:String) = data.optJSONArray(key)
    fun getObject(key:String) = data.optJSONObject(key)
    fun getString(key:String) = data.opt(key) as? String
    fun getBoolean(key:String) = data.opt(key) as? Boolean
    fun getInt(key:String) = (data.opt(key) as? Number)?.toInt()
    fun getDouble(key:String) = (data.opt(key) as? Number)?.toDouble()
}
