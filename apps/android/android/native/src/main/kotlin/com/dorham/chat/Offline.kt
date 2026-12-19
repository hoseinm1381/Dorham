package com.dorham.chat

import android.content.Context
import android.util.AtomicFile
import com.google.gson.JsonParser
import java.io.File
import java.security.KeyStore
import java.security.MessageDigest
import javax.crypto.*
import javax.crypto.spec.GCMParameterSpec

/** Encrypted native cache, isolated from both the login slot and WebView storage. */
internal class Offline(context:Context) {
    private val folder=File(context.noBackupFilesDir,"native-chat")
    private val key get()=KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        .getKey("dorham.refresh.v1",null) as SecretKey
    private fun file(name:String):AtomicFile {
        val digest=MessageDigest.getInstance("SHA-256").digest(name.toByteArray())
        return AtomicFile(File(folder,digest.joinToString("") { "%02x".format(it) }))
    }
    @Synchronized fun read(name:String):Obj? {
        val target=file(name)
        if(!target.baseFile.exists())return null
        val raw=target.readFully()
        val cipher=Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE,key,GCMParameterSpec(128,raw.copyOfRange(0,12)))
        cipher.updateAAD(name.toByteArray())
        return JsonParser.parseString(String(cipher.doFinal(raw,12,raw.size-12),Charsets.UTF_8)).asJsonObject
    }
    @Synchronized fun write(name:String,data:Obj?) {
        val target=file(name)
        if(data==null) { target.delete();return }
        val cipher=Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE,key)
        cipher.updateAAD(name.toByteArray())
        val bytes=cipher.doFinal(data.toString().toByteArray())
        val stream=target.startWrite()
        try {
            stream.write(cipher.iv)
            stream.write(bytes)
            target.finishWrite(stream)
        } catch(e:Exception) { target.failWrite(stream);throw e }
    }
    @Synchronized fun size(keys:List<String>)=keys.sumOf { file(it).baseFile.length() }
    @Synchronized fun clear() {
        folder.listFiles()?.filter { it.isFile }?.forEach { it.delete() }
    }
    @Synchronized fun enqueue(key:String,message:Obj) {
        val rows=read(key)?.rows("messages").orEmpty()
        if(rows.any { it.str("requestId")==message.str("requestId") })return
        check(rows.size<100)
        write(key,obj("messages" to (rows+message).distinctBy { it.str("requestId") }))
    }
    @Synchronized fun remove(key:String,id:String) {
        val rows=read(key)?.rows("messages").orEmpty().filter { it.str("requestId")!=id }
        write(key,if(rows.isEmpty())null else obj("messages" to rows))
    }
}
