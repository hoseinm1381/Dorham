package com.dorham.chat

import com.google.gson.*
import okhttp3.*
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.RequestBody.Companion.toRequestBody
import java.io.IOException
import java.util.UUID
import java.util.Base64
import java.security.SecureRandom
import java.util.concurrent.TimeUnit

internal typealias Obj = JsonObject
internal val gson = GsonBuilder().serializeNulls().create()
internal fun obj(vararg fields: Pair<String, Any?>): Obj = gson.toJsonTree(mapOf(*fields)).asJsonObject
internal fun Obj.str(key: String) = get(key)?.takeIf { it.isJsonPrimitive }?.asString.orEmpty()
internal fun Obj.flag(key: String) = str(key) == "true"
internal fun Obj.child(key: String) = get(key)?.takeIf { it.isJsonObject }?.asJsonObject ?: Obj()
internal fun Obj.rows(key: String) = get(key)?.takeIf { it.isJsonArray }?.asJsonArray?.filter { it.isJsonObject }?.map { it.asJsonObject }.orEmpty()
internal fun uuid() = UUID.randomUUID().toString()
internal class Refused(val status: Int, val code: String, message: String) : IOException(message)

internal class Api(val origin: String, private val read: () -> String?, private val save: (String?) -> Unit) {
    @Volatile var client = OkHttpClient.Builder().followRedirects(false).followSslRedirects(false)
        .callTimeout(35, TimeUnit.SECONDS).build()
    private var access = ""
    private var csrf = ""
    private var expires = 0L
    init {
        require(origin == "https://dorhamapp.ir" || Regex("http://127[.]0[.]0[.]1:[0-9]+").matches(origin))
    }
    private fun send(path: String, data: Obj?, method: String, authenticated: Boolean): Obj {
        require(path.startsWith("/") && !path.contains(".."))
        val payload = data?.toString()?.toRequestBody("application/json".toMediaType())
        val request = Request.Builder().url(origin + "/api/v1" + path)
            .header("X-Dorham-Native","1").header("Origin","https://localhost")
        if (authenticated) request.header("Authorization","Bearer $access").header("X-CSRF-Token",csrf)
        client.newCall(request.method(method, payload).build()).execute().use { response ->
            val raw = response.body?.string().orEmpty()
            val parsed = if (raw.isBlank()) Obj() else JsonParser.parseString(raw)
            val value = if (parsed.isJsonArray) obj("items" to parsed) else parsed.asJsonObject
            if (!response.isSuccessful) {
                val error = value.child("error")
                throw Refused(response.code,error.str("code"),error.str("message").ifBlank { "HTTP " + response.code })
            }
            return value
        }
    }
    fun invitation(code:String)=send("/features/invite?code="+java.net.URLEncoder.encode(code,"UTF-8"),null,"GET",false)
    private fun accept(value: Obj) {
        val token = value.str("refreshToken")
        require(token.isNotBlank() && value.str("accessToken").isNotBlank() && value.str("csrf").isNotBlank())
        save(token)
        access = value.str("accessToken")
        csrf = value.str("csrf")
        expires = System.nanoTime() + TimeUnit.MINUTES.toNanos(13)
    }
    @Synchronized fun restore(): Boolean {
        val raw = read() ?: return false
        val saved = if (raw.startsWith("{")) JsonParser.parseString(raw).asJsonObject else obj("token" to raw)
        val token = saved.str("token")
        val rotation = if (saved.has("rotation")) saved.child("rotation") else obj(
            "id" to uuid(), "proof" to Base64.getUrlEncoder().withoutPadding().encodeToString(ByteArray(32).also { SecureRandom().nextBytes(it) }))
        require(token.isNotBlank() && rotation.str("id").isNotBlank() && rotation.str("proof").matches(Regex("[A-Za-z0-9_-]{43}")))
        save(obj("token" to token, "rotation" to rotation).toString())
        val data = obj("requestId" to rotation.str("id"), "retryProof" to rotation.str("proof"), "refreshToken" to token)
        try {
            val response = try { send("/auth/refresh-safe", data, "POST", false) }
            catch (e: Refused) {
                if (e.status !in listOf(404,405)) throw e
                data.remove("retryProof")
                send("/auth/refresh", data, "POST", false)
            }
            accept(response)
            return true
        } catch (e: Refused) {
            if (e.status != 401 || e.code != "REFRESH_INVALID") throw e
            clear()
            return false
        }
    }
    @Synchronized fun clear() { access = ""; csrf = ""; expires = 0; save(null) }
    @Synchronized fun logout() {
        try { if (access.isNotEmpty()) send("/auth/logout",obj("requestId" to uuid()),"POST",true) }
        finally { clear() }
    }
    @Synchronized fun authenticate(mode: String, data: Obj): Obj {
        require(mode in listOf("login","register","guest","recover"))
        data.addProperty("requestId",uuid())
        return send("/auth/$mode",data,"POST",false).also { if (mode != "recover") accept(it) }
    }
    @Synchronized fun credentials(): Obj {
        if (access.isEmpty() || System.nanoTime() >= expires) {
            if (!restore()) throw Refused(401,"REFRESH_INVALID","Sign in again")
        }
        return obj("token" to access,"csrf" to csrf)
    }
    fun mediaRequest(path:String):Request.Builder {
        require(path.startsWith("/") && !path.contains(".."))
        val auth=credentials()
        return Request.Builder().url(origin+"/api/v1"+path)
            .header("Authorization","Bearer "+auth.str("token"))
            .header("X-CSRF-Token",auth.str("csrf"))
            .header("X-Dorham-Native","1")
            .header("X-Request-Id",uuid())
            .header("Origin","https://localhost")
    }
    fun uploadPicture(bytes:ByteArray,server:String?=null) {
        val key=if(server==null)"avatar" else "icon"
        val path=if(server==null)"/profile/avatar" else "/servers/"+UUID.fromString(server)+"/icon"
        val form=MultipartBody.Builder().setType(MultipartBody.FORM)
            .addFormDataPart(key,"$key.webp",bytes.toRequestBody("image/webp".toMediaType())).build()
        client.newCall(mediaRequest(path).post(form).build()).execute().use {
            if(!it.isSuccessful)throw IOException("Image upload HTTP "+it.code)
        }
    }
    @Synchronized fun call(path: String, body: Obj? = null, method: String = if (body == null) "GET" else "POST"): Obj {
        credentials()
        if (body != null && !body.has("requestId")) body.addProperty("requestId",uuid())
        val response = try { send(path,body,method,true) }
        catch (e: Refused) {
            if (e.status != 401 || e.code != "UNAUTHENTICATED") throw e
            if (!restore())throw Refused(401,"REFRESH_INVALID","Sign in again")
            send(path,body,method,true)
        }
        if (response.has("accessToken")) accept(response)
        return response
    }
}
