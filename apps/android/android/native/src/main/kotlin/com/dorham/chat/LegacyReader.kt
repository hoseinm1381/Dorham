package com.dorham.chat

import android.annotation.SuppressLint
import android.app.AlertDialog
import android.webkit.*
import android.widget.ProgressBar
import com.google.gson.JsonParser
import kotlinx.coroutines.*
import java.io.ByteArrayInputStream
import java.io.File
import kotlin.coroutines.resume

// Only this one-time import reads the old Capacitor origin. No network, native bridge,
// page scripts, cookies, credentials, navigation or bundled web application.
internal const val LEGACY_READ = """
(async function(account,origin){
 const scope=JSON.stringify([origin,account]),key=k=>localStorage.getItem(k);
 const parse=(k,f)=>{try{return JSON.parse(key(k))??f}catch{return f}};
 const prefix=account+'\n'+origin+'\n';
 async function* records(){
  if(key('dorham-account:'+origin)!==account)return;
  yield {kind:'prefs',music:parse('dorham.music.'+account,{}),
    storage:parse('dorham-storage:'+scope,{}),activity:parse('dorham-activity-v1:'+scope,{}),
    levels:parse('dorham-audio:'+origin+':'+account,{}).levels,
    game:key('dorham.games.sound'),gameVolume:key('dorham.games.volume'),
    soundLevel:key('dorham.soundboard.volume'),muted:parse('dorham.soundboard.muted:'+origin+':'+account,[]),
    sounds:parse('dorham-sounds',{}),folders:parse('dorham.server-folders',[]),
    quality:parse('dorham.screen-sharing.v1',{}),still:key('dorham-share-stills'),
    classic:key('dorham.ui-mode')==='legacy',theme:key('dorham.discord-theme'),
    palette:key('dorham.palette'),large:key('dorham.large-text'),auto:key('dorham.auto-update')};
  for(const [id,draft] of parse('dorham-drafts-v1',[]))
   if(typeof id==='string' && id.startsWith(prefix))yield {kind:'draft',id:id.slice(prefix.length),draft};
  const get=req=>new Promise((resolve,reject)=>{req.onsuccess=()=>resolve(req.result);req.onerror=()=>reject(req.error)});
  if(indexedDB.databases && !(await indexedDB.databases()).some(db=>db.name==='dorham-local-content'))return;
  const opening=indexedDB.open('dorham-local-content');
  opening.onupgradeneeded=()=>opening.transaction.abort();
  const db=await get(opening);
  try{
   const store=()=>db.transaction('content','readonly').objectStore('content');
   for(const kind of ['outbox','upload','media']){
    const keys=await get(store().index('scopeKind').getAllKeys([scope,kind]));
    for(const k of keys){
     const row=await get(store().get(k));
     if(!row||row.scope!==scope||row.kind!==kind)continue;
     const id=row.id,d=row.data;
     if(kind==='outbox'){for(const message of d)yield {kind,message};continue}
     const file=kind==='upload'?d.file:d;
     if(!(file instanceof Blob)||!file.size||file.size>524288000)continue;
     if(kind==='media'&&!/^(thumb|full|file):[0-9a-f-]{36}$/.test(id))continue;
     const meta=kind==='upload'?{name:file.name,requestId:d.requestId,reserved:d.reserved}:{};
     yield {kind,id,meta,size:file.size};
     for(let i=0;i<file.size;i+=131072){
      const b=new Uint8Array(await file.slice(i,i+131072).arrayBuffer());
      let s='';for(let j=0;j<b.length;j+=8192)s+=String.fromCharCode(...b.subarray(j,j+8192));
      yield {kind:'bytes',value:btoa(s)};
     }
     yield {kind:'end'};
    }
   }
  }finally{db.close()}
 }
 const it=records();
 window.nextRecord=()=>{window.row=null;it.next().then(x=>window.row=x.done?{kind:'done'}:x.value).catch(()=>window.row={kind:'error'})};
 window.nextRecord();
})
"""

private suspend fun WebView.evaluate(script:String):String=suspendCancellableCoroutine { continuation ->
    evaluateJavascript(script) { result -> if(continuation.isActive)continuation.resume(result?:"null") }
}

@SuppressLint("SetJavaScriptEnabled")
private suspend fun MainActivity.readLegacy(account:String,report:(String)->Unit):Int {
    val reader=WebView(this)
    val ready=CompletableDeferred<Unit>()
    val url="https://localhost/__dorham_read_once__"
    var temp:File?=null
    var expected=0L
    var header=Obj()
    var total=0
    val currentIds=entries().map { it.id }.toSet()
    try {
        reader.settings.apply {
            blockNetworkLoads=true
            allowFileAccess=false
            allowContentAccess=false
            domStorageEnabled=true
            javaScriptEnabled=true
            javaScriptCanOpenWindowsAutomatically=false
            setSupportMultipleWindows(false)
        }
        reader.webViewClient=object:WebViewClient() {
            override fun shouldOverrideUrlLoading(view:WebView,r:WebResourceRequest)=true
            override fun shouldInterceptRequest(view:WebView,r:WebResourceRequest)=
                WebResourceResponse("text/plain","utf-8",ByteArrayInputStream(byteArrayOf()))
            override fun onPageFinished(view:WebView,location:String) { if(location==url)ready.complete(Unit) }
        }
        reader.loadDataWithBaseURL(url,"<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'\">","text/html","UTF-8",null)
        withTimeout(15000) { ready.await() }
        check(reader.url==url)
        reader.evaluate(LEGACY_READ+"("+gson.toJson(account)+","+gson.toJson(BASE)+")")
        while(true) {
            val row=withTimeout(20000) {
                var value=reader.evaluate("window.row")
                while(value=="null") { delay(12);value=reader.evaluate("window.row") }
                JsonParser.parseString(value).asJsonObject
            }
            ensureOwner(account)
            when(row.str("kind")) {
                "done" -> return total
                "prefs" -> { importPreferences(account,row);total++ }
                "draft" -> if(row.str("id") in currentIds) {
                    importDraft(account,row.str("id"),row.child("draft"))
                    total++
                }
                "outbox" -> {
                    val message=row.child("message")
                    reviewedPayload(message,currentIds)?.let {
                        withContext(Dispatchers.IO) { cache.enqueue("outbox.$account",it) }
                        total++
                    }
                }
                "upload","media" -> {
                    header=row
                    expected=row.str("size").toLong()
                    require(expected in 1..524288000L && temp==null)
                    temp=File.createTempFile("legacy-",".part",cacheDir)
                }
                "bytes" -> {
                    val file=requireNotNull(temp)
                    withContext(Dispatchers.IO) {
                        val bytes=android.util.Base64.decode(row.str("value"),android.util.Base64.NO_WRAP)
                        require(bytes.size<=131072 && file.length()+bytes.size<=expected)
                        file.appendBytes(bytes)
                    }
                    report((100*file.length()/expected).toString()+"%")
                }
                "end" -> {
                    val file=requireNotNull(temp)
                    require(file.length()==expected)
                    val id=header.str("id")
                    if(header.str("kind")=="media")files.importMedia(id,file)
                    else if(id in currentIds)files.importUpload(id,header.child("meta"),file)
                    file.delete();temp=null;total++
                }
                else -> error("Legacy data unavailable")
            }
            reader.evaluate("window.nextRecord()")
        }
    } finally {
        temp?.delete()
        reader.stopLoading()
        reader.destroy()
    }
}
private fun MainActivity.ensureOwner(account:String) {
    check(!isDestroyed && account==me.str("id"))
}

internal fun MainActivity.maybeImportLegacy(manual:Boolean=false) {
    val account=me.str("id")
    if(account.isEmpty() || importing)return
    val key="import264.$account"
    if(prefs.getBoolean(key,false)) {
        if(manual)notice(t("Already imported","قبلاً بازیابی شده"))
        return
    }
    if(!manual && (!File(applicationInfo.dataDir,"app_webview").isDirectory || activeDialog?.isShowing==true || current.isNotBlank()))return
    importing=true
    scope.launch {
        val title=t("Recovering local data","بازیابی اطلاعات محلی")
        val dialog=AlertDialog.Builder(this@maybeImportLegacy).setTitle(title).setMessage("…")
            .setView(ProgressBar(this@maybeImportLegacy)).setCancelable(false).create()
        try {
            activeDialog=dialog;dialog.show()
            val count=readLegacy(account) { dialog.setMessage(it) }
            ensureOwner(account)
            if(count>0 || !manual)prefs.edit().putBoolean(key,true).apply()
            if(count>0) {
                applyPalette();syncAlertPolicy()
                notice(t("Recovered. Review your outbox and transfers.","بازیابی شد. صف ارسال و انتقال فایل‌ها را بررسی کنید."))
                if(manual)settings() else home()
            } else if(manual)notice(t("No matching data on this device","اطلاعاتی برای این حساب پیدا نشد"))
        } catch(e:CancellationException) {
            if(e is TimeoutCancellationException)notice(t("Import timed out. Retry in settings.","مهلت بازیابی تمام شد. از تنظیمات دوباره تلاش کنید."))
            else throw e
        } catch(_:Exception) {
            notice(t("Import incomplete. Retry in settings.","بازیابی کامل نشد. از تنظیمات دوباره تلاش کنید."))
        } finally { importing=false;dialog.dismiss() }
    }
}