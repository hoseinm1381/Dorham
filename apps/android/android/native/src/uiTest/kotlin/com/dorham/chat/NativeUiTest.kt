package com.dorham.chat

import android.os.Looper
import android.view.View
import android.view.ViewGroup
import android.widget.Button
import android.widget.EditText
import androidx.core.view.children
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.security.KeyStoreSpi
import java.security.Provider
import java.security.Security
import java.security.cert.Certificate
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import java.util.Base64

// Only the key lookup is simulated. DeviceSession still handles AES-GCM,
// Android preferences and the server's refresh rotation in the activity.
class TestDeviceKeys:KeyStoreSpi() {
    companion object {
        val key=KeyGenerator.getInstance("AES").apply { init(256) }.generateKey()
    }
    override fun engineGetKey(alias:String?,password:CharArray?)=if(alias=="dorham.refresh.v1")key else null
    override fun engineLoad(input:java.io.InputStream?,password:CharArray?)=Unit
    override fun engineStore(output:java.io.OutputStream?,password:CharArray?)=error("Unexpected store")
    override fun engineGetCertificateChain(alias:String?):Array<Certificate>?=null
    override fun engineGetCertificate(alias:String?):Certificate?=null
    override fun engineGetCreationDate(alias:String?)=java.util.Date(0)
    override fun engineSetKeyEntry(a:String?,k:java.security.Key?,p:CharArray?,c:Array<out Certificate>?)=error("Unexpected key change")
    override fun engineSetKeyEntry(a:String?,k:ByteArray?,c:Array<out Certificate>?)=error("Unexpected key change")
    override fun engineSetCertificateEntry(a:String?,c:Certificate?)=error("Unexpected certificate")
    override fun engineDeleteEntry(a:String?)=error("Unexpected delete")
    override fun engineAliases()=java.util.Collections.enumeration(listOf("dorham.refresh.v1"))
    override fun engineContainsAlias(alias:String?)=alias=="dorham.refresh.v1"
    override fun engineSize()=1
    override fun engineIsKeyEntry(alias:String?)=engineContainsAlias(alias)
    override fun engineIsCertificateEntry(alias:String?)=false
    override fun engineGetCertificateAlias(c:Certificate?):String?=null
}

@RunWith(RobolectricTestRunner::class)
@Config(sdk=[34,35], qualifiers="en-rUS-w360dp-h740dp")
class NativeUiTest {
    private fun isolatedActivity()=Robolectric.buildActivity(MainActivity::class.java).also {
        val host=it.get()
        host.updater=NativeUpdate(host) { throw java.io.IOException("No external downloads during tests") }
    }

    @Test fun automaticUpdateProgressAndResume()=exerciseUpdate(false)
    @Test fun unmeteredUpdateStartsWithoutDownloadTap()=exerciseUpdate(true)
    private fun exerciseUpdate(unmetered:Boolean) {
        val controller=Robolectric.buildActivity(MainActivity::class.java)
        val host=controller.get()
        val looper=shadowOf(Looper.getMainLooper())
        val content=ByteArray(2*1024*1024) { (it%251).toByte() }
        val digest=java.security.MessageDigest.getInstance("SHA-256").digest(content).joinToString("") { "%02x".format(it.toInt() and 255) }
        val bad="0".repeat(64)
        val version="2.7.5"
        val current=shadowOf(host.packageManager).getInternalMutablePackageInfo(host.packageName)
        val code=current.longVersionCode+1
        val signer=android.content.pm.Signature(byteArrayOf(1,2,3))
        val signing=android.content.pm.SigningInfo()
        org.robolectric.shadow.api.Shadow.extract<org.robolectric.shadows.ShadowSigningInfo>(signing).setSignatures(arrayOf(signer))
        current.signingInfo=signing
        current.signatures=arrayOf(signer)
        val pm=shadowOf(host.packageManager)
        val archive=java.io.File(host.cacheDir,"updates/$digest.apk")
        pm.setPackageArchiveInfo(archive.absolutePath,android.content.pm.PackageInfo().apply {
            packageName=host.packageName
            versionName=version
            longVersionCode=code
            signingInfo=signing
            signatures=arrayOf(signer)
        })
        val corrupt=java.util.concurrent.atomic.AtomicBoolean(false)
        val checks=java.util.concurrent.atomic.AtomicInteger()
        val ranges=java.util.concurrent.CopyOnWriteArrayList<String>()
        val gate=java.util.concurrent.CountDownLatch(1)
        val server=java.net.ServerSocket(0,8,java.net.InetAddress.getByName("127.0.0.1"))
        val fileName="/downloads/$version/Dorham-$version-Android.apk"
        val worker=kotlin.concurrent.thread(isDaemon=true) {
            while(!server.isClosed)try {
                server.accept().use { socket ->
                    socket.soTimeout=5000
                    val reader=socket.getInputStream().bufferedReader()
                    val path=reader.readLine()?.split(" ")?.getOrNull(1)?:return@use
                    var range=""
                    while(true) {
                        val line=reader.readLine()?:return@use
                        if(line.isEmpty())break
                        if(line.startsWith("Range:",true))range=line.substringAfter(':').trim()
                    }
                    val out=socket.getOutputStream()
                    fun header(length:Int,offset:Int=0) {
                        val status=if(offset>0)"206 Partial Content" else "200 OK"
                        val extra=if(offset>0)"Content-Range: bytes $offset-${content.lastIndex}/${content.size}\r\n" else ""
                        out.write("HTTP/1.1 $status\r\nConnection: close\r\nContent-Length: $length\r\n$extra\r\n".toByteArray())
                    }
                    if(path=="/downloads/android.json") {
                        checks.incrementAndGet()
                        val bytes=obj("schema" to 1,"version" to version,"releaseNotes" to obj("en" to "Testing update notes"),
                            "android" to obj("appId" to host.packageName,"version" to version,"versionCode" to code,
                                "url" to "https://dorhamapp.ir$fileName","size" to content.size,
                                "sha256" to if(corrupt.get())bad else digest)).toString().toByteArray()
                        header(bytes.size)
                        out.write(bytes)
                    } else {
                        check(path==fileName)
                        ranges.add(range)
                        val offset=range.removePrefix("bytes=").removeSuffix("-").toIntOrNull()?:0
                        header(content.size-offset,offset)
                        if(ranges.size==1) {
                            out.write(content,0,content.size/4)
                            out.flush()
                            gate.await(15,java.util.concurrent.TimeUnit.SECONDS)
                            out.write(content,content.size/4,content.size*3/4)
                        } else out.write(content,offset,content.size-offset)
                    }
                }
            } catch(_:java.io.IOException) { /* Pause and shutdown close sockets. */ }
        }
        host.updater=NativeUpdate(host,unmetered={ unmetered },installerUri={ apk ->
            // AndroidX compares root + "/" with the canonical path. Robolectric on Windows
            // supplies backslashes. Keep the actual root and normalize the relative path.
            val root=host.cacheDir.canonicalPath
            check(apk.canonicalFile.parentFile.parentFile==host.cacheDir.canonicalFile)
            val androidFile=if(java.io.File.separator=="/")apk else object:java.io.File(apk.path) {
                override fun getCanonicalPath()=root+"/"+apk.relativeTo(host.cacheDir).invariantSeparatorsPath
            }
            // Each Robolectric sandbox has its own cache root. Reattach the provider
            // to invalidate the previous test instance's AndroidX path strategy.
            val authority=host.packageName+".fileprovider"
            val provider=androidx.core.content.FileProvider()
            val info=requireNotNull(host.packageManager.resolveContentProvider(authority,android.content.pm.PackageManager.GET_META_DATA))
            provider.attachInfo(host,info)
            try { androidx.core.content.FileProvider.getUriForFile(host,authority,androidFile) }
            catch(e:Exception) { throw AssertionError("Installer URI failed",e) }
        }) { url ->
            check(url.host=="dorhamapp.ir" && url.protocol=="https")
            java.net.URL("http://127.0.0.1:${server.localPort}"+url.path).openConnection() as java.net.HttpURLConnection
        }
        fun views()=host.updater.dialog?.window?.decorView?.tree()?:emptySequence()
        fun labels()=views().filterIsInstance<android.widget.TextView>().map { it.text.toString() }.toList()
        fun waitFor(label:String,ready:()->Boolean) {
            repeat(350) {
                looper.idleFor(java.time.Duration.ofMillis(100))
                if(ready())return
                Thread.sleep(15)
            }
            fail("$label: ${labels()} checks=$checks ranges=$ranges")
        }
        fun tap(label:String) {
            waitFor(label) { views().filterIsInstance<Button>().any { it.text.toString()==label && it.isEnabled } }
            views().filterIsInstance<Button>().first { it.text.toString()==label }.performClick()
            looper.idle()
        }
        try {
            controller.setup()
            if(!unmetered) {
                waitFor("Automatic prompt") { labels().any { it.contains("Testing update notes") } }
                assertEquals(1,checks.get())
                assertTrue(ranges.isEmpty())
                tap("Download")
            }
            waitFor("25 percent") { views().filterIsInstance<android.widget.ProgressBar>().any { !it.isIndeterminate && it.progress==25 } }
            assertTrue(labels().any { it.contains("25%") && it.contains("2.10 MB") })
            assertTrue(labels().any { it.endsWith(" KB/s") && it!="0.0 KB/s" })
            tap("Pause")
            gate.countDown()
            tap("Resume")
            waitFor("Verified package") { "Install" in labels() }
            assertEquals(listOf("","bytes=524288-"),ranges.toList())
            assertArrayEquals(content,archive.readBytes())
            assertTrue(views().filterIsInstance<android.widget.ProgressBar>().any { it.progress==100 })
            pm.setCanRequestPackageInstalls(false)
            tap("Install")
            assertEquals(android.provider.Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,shadowOf(host).nextStartedActivity.action)
            controller.pause()
            pm.setCanRequestPackageInstalls(true)
            controller.resume()
            looper.idle()
            val installer=shadowOf(host).nextStartedActivity
            assertNotNull("No installer intent: ${labels()}",installer)
            assertEquals(android.content.Intent.ACTION_VIEW,installer.action)
            assertEquals("content",installer.data?.scheme)
            assertEquals(host.packageName+".fileprovider",installer.data?.authority)
            assertEquals("/my_cache_images/updates/$digest.apk",installer.data?.path)
            assertEquals("application/vnd.android.package-archive",installer.type)
            assertTrue(installer.flags and android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION!=0)
            looper.idleFor(java.time.Duration.ofSeconds(3))
            assertEquals(1,checks.get())
            corrupt.set(true)
            host.updater.checkForUpdate()
            tap("Download")
            waitFor("Damaged file rejected") { "Retry" in labels() }
            assertFalse(java.io.File(host.cacheDir,"updates/$bad.apk").exists())
            assertNull(shadowOf(host).nextStartedActivity)
        } finally {
            gate.countDown()
            server.close()
            worker.join(1000)
            controller.pause().stop().destroy()
        }
    }

    @GraphicsMode(GraphicsMode.Mode.NATIVE)
    @Config(sdk=[35],qualifiers="en-rUS-w360dp-h740dp-xhdpi")
    @Test fun smallScreenLayouts() {
        val controller=isolatedActivity().setup()
        val host=controller.get()
        val looper=shadowOf(Looper.getMainLooper())
        val output=java.io.File("build/reports/native-screens")
        output.mkdirs()
        fun capture(name:String,root:View=host.screen) {
            looper.idle()
            val width=host.dp(360)
            val height=host.dp(740)
            root.measure(View.MeasureSpec.makeMeasureSpec(width,View.MeasureSpec.EXACTLY),
                View.MeasureSpec.makeMeasureSpec(height,View.MeasureSpec.EXACTLY))
            root.layout(0,0,width,height)
            val bitmap=android.graphics.Bitmap.createBitmap(width,height,android.graphics.Bitmap.Config.ARGB_8888)
            root.draw(android.graphics.Canvas(bitmap))
            java.io.File(output,"$name.png").outputStream().use {
                assertTrue(bitmap.compress(android.graphics.Bitmap.CompressFormat.PNG,100,it))
            }
            bitmap.recycle()
            for(button in root.tree().filterIsInstance<Button>().filter { it.isShown }) {
                assertTrue("Cut off: "+button.text,button.width>0 && button.height>=host.dp(44))
            }
        }
        try {
            for(i in 0..150) {
                looper.idle()
                if(!host.busy)break
                Thread.sleep(20)
            }
            host.fa=true
            host.signIn()
            capture("login-fa")
            host.data=obj("me" to obj("id" to "test","language" to "fa-IR","displayName" to "امیر","username" to "amir","bio" to "شب‌ها با بچه‌ها بازی می‌کنم."),
                "dms" to listOf("سارا","نیما","Alex").mapIndexed { i,name -> obj("id" to "dm$i","lastMessageAt" to System.currentTimeMillis()-i*5400000L,"user" to obj("id" to "u$i","displayName" to name,"username" to "contact$i","status" to if(i==1)"idle" else "online")) },
                "servers" to listOf(obj("id" to "s","name" to "دورهم","ownerId" to "test"),obj("id" to "b","name" to "بازی"),obj("id" to "m","name" to "Music")),
                "voicePresence" to listOf(obj("channelId" to "v","members" to listOf(obj("user" to obj("id" to "u0","displayName" to "سارا"))))),
                "channels" to listOf("گفت‌وگو","بازی‌ها","موسیقی").mapIndexed { i,name ->
                    obj("id" to "t$i","conversationId" to "c$i","name" to name,"kind" to "text",
                        "serverId" to "s","permissions" to obj("view" to true,"write" to true))
                } + obj("id" to "v","name" to "دورهمی","kind" to "voice","serverId" to "s","permissions" to obj("view" to true)),
                "unread" to obj("dm0" to obj("sequence" to 15,"readSequence" to 3)))
            host.connected=true
            host.present.addAll(listOf("u0","u1"))
            host.lastOpened="c1"
            host.home()
            capture("inbox-fa")
            fun press(label:String) { host.screen.tree().first { it.isClickable && it.contentDescription==label }.performClick() }
            press("پیوستن به دورهمی")
            val room=host.activeDialog!!.window!!.decorView
            assertTrue(room.tree().filterIsInstance<Button>().any { it.text=="پیوستن به تماس" })
            host.activeDialog?.dismiss()
            press("شما")
            capture("profile-fa")
            press("اعلان‌ها")
            capture("notifications-fa")
            press("خانه")
            host.screen.tree().first { it.contentDescription=="دورهم" }.performClick()
            capture("server-fa")
            assertEquals("s",host.selectedServer)
            host.screen.tree().first { it.contentDescription=="گزینه‌های سرور" }.performClick()
            assertTrue(host.activeDialog?.isShowing==true)
            assertTrue(host.activeDialog!!.window!!.decorView.tree().filterIsInstance<Button>().any { it.text=="مدیریت سرور" })
            host.activeDialog?.dismiss()
            host.fa=false
            host.home()
            capture("server-en")
            host.fa=true
            host.home()
            host.onBackPressedDispatcher.onBackPressed()
            val provider=object:Provider("LayoutTest",1.0,"Test-only cache") {
                init { put("KeyStore.AndroidKeyStore",TestDeviceKeys::class.java.name) }
            }
            Security.insertProviderAt(provider,1)
            host.offline=true
            host.connected=false
            val first=host.entries().first()
            val historyKey="history.test."+first.id
            val time=System.currentTimeMillis()
            host.cache.write(historyKey,obj("messages" to listOf(
                obj("id" to "a","author" to obj("id" to "friend","displayName" to first.title),
                    "content" to "امشب برای بازی میای؟","createdAt" to time-62000),
                obj("id" to "a2","author" to obj("id" to "friend","displayName" to first.title),
                    "content" to "نیما هم میاد.","createdAt" to time-59000),
                obj("id" to "b","author" to host.me,"content" to "آره، ساعت ۹ تو اتاق منتظرم.",
                    "replyTo" to "a","createdAt" to time,"reactions" to listOf(obj("emoji" to "👍","userIds" to listOf("friend"))))
            )))
            host.chat(host.entries().first())
            val list=host.screen.tree().filterIsInstance<android.widget.ListView>().single()
            for(i in 0..150) {
                looper.idle()
                if(list.count>0)break
                Thread.sleep(20)
            }
            assertEquals(3,list.count)
            capture("chat-fa")
            list.performItemClick(list.getChildAt(0),0,0)
            assertTrue(host.activeDialog!!.window!!.decorView.tree().filterIsInstance<Button>().any { it.text=="👍" })
            host.activeDialog?.dismiss()
            press("شکلک")
            val emoji=host.activeDialog!!.window!!.decorView.tree().filterIsInstance<Button>().first { it.text.toString()=="🎮" }
            emoji.performClick()
            val composer=host.screen.tree().filterIsInstance<EditText>().single()
            assertEquals("🎮",composer.text.toString())
            composer.text.clear()
            fun swipe(from:Int,to:Int) {
                val y=list.getChildAt(0).bottom-8f
                val time=android.os.SystemClock.uptimeMillis()
                for((i,step) in listOf(0 to from,2 to to,1 to to).withIndex()){
                    val event=android.view.MotionEvent.obtain(time,time+i*32L,step.first,host.dp(step.second).toFloat(),y,0)
                    list.onTouchEvent(event)
                    event.recycle()
                }
            }
            swipe(80,210)
            assertTrue(host.screen.tree().filterIsInstance<android.widget.TextView>().any { it.text.startsWith("پاسخ به") })
            swipe(210,80)
            assertEquals("",host.current)
            host.cache.clear()
            host.fa=false
            host.data=Obj()
            host.signIn()
            capture("login-en")
        } finally { Security.removeProvider("LayoutTest");controller.pause().stop().destroy() }
    }
    @Test @Config(sdk=[35]) fun upgradeIntoConversation() {
        org.junit.Assume.assumeTrue(System.getenv("DORHAM_NATIVE_TEST")=="1")
        val seed=requireNotNull(System.getenv("DORHAM_TEST_264_SEED"))
        val provider=object:Provider("DorhamTest",1.0,"Temporary test key") {
            init { put("KeyStore.AndroidKeyStore",TestDeviceKeys::class.java.name) }
        }
        Security.insertProviderAt(provider,1)
        val controller=isolatedActivity()
        val host=controller.get()
        val looper=shadowOf(Looper.getMainLooper())
        fun until(label:String,ready:()->Boolean) {
            repeat(400) {
                looper.idle()
                if(ready())return
                Thread.sleep(25)
            }
            fail(label)
        }
        try {
            val api=host.api
            org.robolectric.util.ReflectionHelpers.setField(api,"origin","http://127.0.0.1:3101")
            check(api.origin=="http://127.0.0.1:3101")
            val cipher=Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.ENCRYPT_MODE,TestDeviceKeys.key)
            val encoded=Base64.getEncoder().encodeToString(cipher.iv+cipher.doFinal(seed.toByteArray()))
            val prefs=host.getSharedPreferences("dorham.secrets",0)
            prefs.edit().putString("value",encoded).commit()
            controller.setup()
            until("Restore account") { !host.busy && host.me.has("id") }
            assertEquals(requireNotNull(System.getenv("DORHAM_TEST_264_USER")).lowercase(),host.me.str("username").lowercase())
            assertTrue(prefs.contains("value") && prefs.getString("value",null)!=encoded)
            val entry=host.entries().first { it.title=="# general" }
            val inbox=host.screen.tree().filterIsInstance<android.widget.ListView>().single()
            val position=(0 until inbox.count).first { (inbox.adapter.getItem(it) as InboxEntry).id==entry.id }
            inbox.performItemClick(inbox.adapter.getView(position,null,inbox),position,position.toLong())
            val chat=host.screen.tree().filterIsInstance<android.widget.ListView>().single()
            until("Old channel history") { chat.count>0 }
            val first=chat.adapter.getView(0,null,chat)
            assertTrue(first.tree().filterIsInstance<android.widget.TextView>().any { it.text.toString()=="Hello from Discord Mobile 2.0.2!" })
            until("Socket connected") { host.connected }
            host.screen.tree().filterIsInstance<EditText>().single().setText("سلام از Kotlin")
            host.screen.tree().single { it.contentDescription=="Send" }.performClick()
            until("Message posted") { chat.count>=2 && !host.busy }
            val last=chat.adapter.getView(chat.count-1,null,chat)
            assertTrue(last.tree().filterIsInstance<android.widget.TextView>().any { it.text.toString()=="سلام از Kotlin" })
            host.offline=true
            val queue="outbox."+host.me.str("id")
            host.screen.tree().filterIsInstance<EditText>().single().setText("ذخیره تا اتصال")
            host.screen.tree().single { it.contentDescription=="Send" }.performClick()
            until("Persist pending message") { !host.busy && host.cache.read(queue)?.rows("messages")?.size==1 }
            val pending=host.cache.read(queue)!!.rows("messages").single()
            assertEquals("ذخیره تا اتصال",pending.str("content"))
            host.cache.enqueue(queue,pending)
            assertEquals(1,host.cache.read(queue)!!.rows("messages").size)
            host.live?.stop()
            host.live=null
            host.connected=false
            host.scheduleRecovery()
            looper.idleFor(java.time.Duration.ofSeconds(4))
            until("Replay queued message") { chat.count>=3 && host.cache.read(queue)==null }
            assertTrue(host.connected && !host.offline)
            assertEquals(entry.id,host.current)
            assertEquals(1,api.call("/conversations/"+entry.id+"/messages").rows("messages").count { it.str("content")=="ذخیره تا اتصال" })
            host.live?.stop()
            api.logout()
            assertFalse(prefs.contains("value"))
            assertNull(host.cache.read("home"))
            host.reset()
            fun action(label:String)=host.screen.tree().firstOrNull { (it is Button && it.text.toString()==label) || (it.isClickable && it.contentDescription==label) }
            fun tap(label:String) {
                until(label) { !host.busy && action(label)!=null }
                assertTrue(action(label)!!.performClick())
                looper.idle()
            }
            fun enter(vararg values:String) {
                val fields=host.screen.tree().filterIsInstance<EditText>().toList()
                assertEquals(values.size,fields.size)
                fields.zip(values.toList()).forEach { (field,value)->field.setText(value) }
            }
            val user="betatester"
            val secret=java.util.UUID.randomUUID().toString()+"Aa1!"
            tap("Create account")
            enter("Beta Tester",user,secret)
            tap("Create account")
            tap("I saved my codes")
            tap("You")
            tap("Settings")
            val registeredId=host.me.str("id")
            assertTrue(registeredId.isNotBlank())
            tap("Sign out")
            (host.activeDialog as android.app.AlertDialog).getButton(android.content.DialogInterface.BUTTON_POSITIVE).performClick()
            until("Signed out") { !host.busy && action("Sign in")!=null }
            assertFalse(prefs.contains("value"))
            enter(user,secret)
            tap("Sign in")
            until("Signed back in") { !host.busy && action("You")!=null }
            assertEquals(registeredId,host.me.str("id"))
            assertTrue(prefs.contains("value"))
            host.live?.stop()
            api.logout()
        } finally {
            try { controller.pause().stop().destroy() } finally { Security.removeProvider(provider.name) }
        }
    }
    private fun View.tree():Sequence<View> = sequence {
        yield(this@tree)
        if(this@tree is ViewGroup)for(child in children)yieldAll(child.tree())
    }
    @Test fun settingsAndCatalog() {
        val controller=isolatedActivity().setup()
        val host=controller.get()
        try {
            host.fa=false
            host.offline=true
            host.data=obj("me" to obj("id" to "x","displayName" to "Preview"),"servers" to listOf(obj("id" to "s","name" to "Server","ownerId" to "x")))
            fun tap(title:String) {
                val target=host.screen.tree().filterIsInstance<android.widget.TextView>().first { it.text.toString()==title }
                val checked=(target as? android.widget.CheckBox)?.isChecked
                val handled=target.performClick()
                if(checked!=null)assertNotEquals(checked,(target as android.widget.CheckBox).isChecked)
                else assertTrue(title,handled)
            }
            host.settings()
            tap("Check automatically and download on unmetered networks")
            assertFalse(host.prefs.getBoolean("autoUpdate",true))
            tap("Check automatically and download on unmetered networks")
            assertTrue(host.prefs.getBoolean("autoUpdate",false))
            tap("Interface & text")
            tap("Light")
            assertEquals(0xffffffff.toInt(),CANVAS)
            tap("Larger chat text")
            tap("Classic navigation")
            host.home()
            assertTrue(host.screen.tree().filterIsInstance<Button>().any { it.text.toString()=="Servers" })
            host.interfaceSettings()
            tap("Dark")
            tap("Classic navigation")
            host.manageServer(host.data.rows("servers").first())
            for(label in listOf("Edit roles","Edit tags","Moderation log","Delete server"))
                assertTrue(label,host.screen.tree().filterIsInstance<Button>().any { it.text.toString()==label })
            val index=host.assets.open("emotes/index.json").bufferedReader().use { com.google.gson.JsonParser.parseReader(it).asJsonArray }
            assertEquals(64,index.size())
            for(icon in index)host.assets.open("emotes/"+icon.asJsonObject.str("id")+".webp").use { assertTrue(it.read()>=0) }
            assertTrue(obj("name" to "a.WEBP").image())
            assertTrue(obj("name" to "clip.MP4").video())
            assertFalse(obj("name" to "image.jpg.txt").image())
        } finally { controller.pause().stop().destroy() }
    }
    @Test fun signedOutNavigationAndOfflineHome() {
        val controller=isolatedActivity().setup()
        try {
            val host=controller.get()
            val looper=shadowOf(Looper.getMainLooper())
            for(i in 0..150) {
                looper.idle()
                if(!host.busy)break
                Thread.sleep(20)
            }
            assertFalse(host.busy)
            fun tap(label:String) {
                val button=host.screen.tree().firstOrNull { (it is Button && it.text.toString()==label) || (it.isClickable && it.contentDescription?.toString()==label) }
                assertNotNull(label,button)
                assertTrue(button!!.performClick())
                looper.idle()
            }
            fun fields()=host.screen.tree().filterIsInstance<EditText>().map { it.hint.toString() }.toList()
            assertEquals(listOf("Username","Password"),fields())
            tap("Create account")
            assertEquals(listOf("Display name","Username","Password"),fields())
            host.onBackPressedDispatcher.onBackPressed()
            tap("Forgot password?")
            assertEquals(listOf("Username","Recovery code","New password"),fields())
            tap("Back")
            tap("Join as guest")
            assertEquals(listOf("Display name","Invitation code"),fields())
            tap("Back")
            tap("فارسی")
            assertEquals(View.LAYOUT_DIRECTION_RTL,host.screen.layoutDirection)
            assertEquals(listOf("نام کاربری","گذرواژه"),fields())
            tap("English")
            host.data=obj("me" to obj("id" to "demo","username" to "test","language" to "en-US"),
                "servers" to listOf(obj("id" to "s","name" to "Local")),
                "channels" to listOf(obj("id" to "t","conversationId" to "c","name" to "general","kind" to "text",
                    "serverId" to "s","permissions" to obj("view" to true))))
            host.offline=true
            host.home()
            assertEquals("# general",host.entries().single().title)
            tap("You")
            tap("Settings")
            tap("Change password")
            assertTrue(host.activeDialog?.isShowing==true)
            host.activeDialog?.dismiss()
            tap("Back")
            tap("Local")
            assertEquals("s",host.selectedServer)
            tap("# general")
            assertEquals("c",host.current)
            host.screen.tree().filterIsInstance<EditText>().single().setText("پیش‌نویس")
            tap("Back")
            assertEquals("",host.current)
            assertEquals("s",host.selectedServer)
            host.chat(host.entries().single())
            assertEquals("پیش‌نویس",host.screen.tree().filterIsInstance<EditText>().single().text.toString())
            host.reset()
            assertTrue(host.prefs.all.keys.none { it.startsWith("draft.") })
        } finally { controller.pause().stop().destroy() }
    }
}
