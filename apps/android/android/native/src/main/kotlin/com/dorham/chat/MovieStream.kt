package com.dorham.chat

import android.app.Dialog
import android.media.MediaDataSource
import android.media.MediaPlayer
import android.view.Gravity
import android.view.Surface
import android.view.TextureView
import android.view.View
import android.widget.*
import kotlinx.coroutines.*
import okhttp3.Call
import java.io.*
import java.util.concurrent.atomic.AtomicReference

/** The decoder can seek to the tail for metadata before requesting the first video frame.
 * Only publish a cache file after all blocks were supplied by the same immutable attachment. */
internal class MovieBlocks(
    private val size:Long, private val scratch:File?, private val commit:(File)->Unit,
    private val fetch:(start:Long,end:Long)->ByteArray
):Closeable {
    private val step=256*1024
    private val received=BooleanArray(((size+step-1)/step).toInt())
    private var remaining=received.size
    private var last=-1
    private var bytes=byteArrayOf()
    private var file=scratch?.let { RandomAccessFile(it,"rw") }
    private var closed=false

    @Synchronized fun read(position:Long,dest:ByteArray,offset:Int,length:Int):Int {
        if(closed || position<0 || position>=size)return -1
        if(length==0)return 0
        val block=(position/step).toInt()
        val start=block.toLong()*step
        val end=minOf(start+step,size)
        if(last!=block) {
            val store=file
            val data=if(store!=null && received[block]) {
                ByteArray((end-start).toInt()).also { store.seek(start);store.readFully(it) }
            } else {
                val value=fetch(start,end-1)
                if(value.size.toLong()!=end-start)throw EOFException()
                if(store!=null) {
                    try {
                        store.seek(start);store.write(value)
                        received[block]=true
                        remaining--
                    } catch(_:IOException) {
                        runCatching { store.close() }
                        file=null
                        scratch?.delete()
                    }
                }
                value
            }
            bytes=data
            last=block
        }
        val index=(position-start).toInt()
        val count=minOf(length,bytes.size-index)
        bytes.copyInto(dest,offset,index,index+count)
        return count
    }
    @Synchronized override fun close() {
        if(closed)return
        closed=true
        try {
            file?.close()
            if(file!=null && remaining==0 && scratch!=null)commit(scratch)
        } finally { scratch?.delete() }
    }
}

private class MovieSource(private val host:MainActivity,val item:Obj,cache:MediaDisk):MediaDataSource() {
    private val owner=host.me.str("id")
    private val id=attachmentId(item.str("id"))
    private val length=item.str("size").toLong().also { require(it in 1..FILE_LIMIT) }
    private val active=AtomicReference<Call?>()
    @Volatile private var closed=false
    private val local=cache.lookup(id,size=length)?.let { RandomAccessFile(it,"r") }
    private val temp=if(local==null && length<=host.prefs.getInt("diskMediaMiB",100)*1024L*1024L)
        runCatching { File.createTempFile("movie-",".tmp",host.cacheDir) }.getOrNull() else null
    private val blocks=MovieBlocks(length,temp,{ file->
        if(owner==host.me.str("id")) {
            cache.ensureDir()
            cache.publish(id,file)
        }
    }) { start,end->
        if(closed || host.me.str("id")!=owner)throw IOException("Player closed")
        val request=host.api.mediaRequest("/attachments/$id/download").header("Range","bytes=$start-$end").build()
        val call=host.api.client.newCall(request)
        active.set(call)
        try {
            if(closed)throw IOException("Player closed")
            call.execute().use { response->
                if(response.code!=206 || response.header("Content-Range")!="bytes $start-$end/$length")
                    throw IOException("Video range unavailable")
                requireNotNull(response.body).source().readByteArray(end-start+1)
            }
        } finally { active.compareAndSet(call,null) }
    }
    override fun getSize()=length
    override fun readAt(position:Long,buffer:ByteArray,offset:Int,size:Int):Int {
        if(closed)return -1
        return try {
            if(local==null)blocks.read(position,buffer,offset,size)
            else synchronized(local) { local.seek(position);local.read(buffer,offset,size) }
        } catch(e:Exception) { throw IOException("Video read failed",e) }
    }
    override fun close() {
        closed=true
        active.getAndSet(null)?.cancel()
        runCatching { blocks.close() }
        runCatching { local?.close() }
    }
}

internal fun MainActivity.streamMovie(item:Obj,cache:MediaDisk) {
    val player=MediaPlayer()
    val source=try { MovieSource(this,item,cache) } catch(e:Exception) {
        player.release();problem(e);return
    }
    val dialog=Dialog(this,android.R.style.Theme_Black_NoTitleBar_Fullscreen)
    val panel=column()
    val stage=FrameLayout(this)
    val view=TextureView(this)
    stage.addView(view,FrameLayout.LayoutParams(-1,-1,Gravity.CENTER))
    val spinner=ProgressBar(this)
    stage.addView(spinner,FrameLayout.LayoutParams(-2,-2,Gravity.CENTER))
    add(panel,stage,true,0)
    val seek=SeekBar(this).apply { isEnabled=false;contentDescription=t("Video position","موقعیت ویدئو") }
    val timeline=row()
    val time=text("0:00",13,SUB).apply { layoutDirection=View.LAYOUT_DIRECTION_LTR }
    fun stamp(ms:Int)="%d:%02d".format(ms/60000,(ms/1000)%60)
    add(timeline,seek,true)
    add(timeline,time)
    add(panel,timeline)
    val controls=row()
    val play=button("⏸") {}.apply { isEnabled=false }
    add(controls,play,true)
    add(controls,button(t("Save","ذخیره")) { files.save(item) },true)
    add(controls,button(t("Close","بستن")) { dialog.dismiss() },true)
    add(panel,controls)
    var ready=false
    var started=false
    var surface:Surface?=null
    var ticker:Job?=null
    fun fit() {
        if(!ready || player.videoWidth<=0 || player.videoHeight<=0 || stage.width==0 || stage.height==0)return
        val ratio=minOf(stage.width.toDouble()/player.videoWidth,stage.height.toDouble()/player.videoHeight)
        val width=(ratio*player.videoWidth).toInt()
        val height=(ratio*player.videoHeight).toInt()
        if(view.width!=width || view.height!=height)view.layoutParams=FrameLayout.LayoutParams(width,height,Gravity.CENTER)
    }
    fun toggle() {
        if(!ready)return
        if(player.isPlaying)player.pause() else player.start()
        play.text=if(player.isPlaying)"⏸" else "▶"
    }
    mediaGestures(view) { toggle() }
    play.setOnClickListener { toggle() }
    stage.addOnLayoutChangeListener { _,_,_,_,_,_,_,_,_->fit() }
    seek.setOnSeekBarChangeListener(object:SeekBar.OnSeekBarChangeListener {
        override fun onProgressChanged(bar:SeekBar,p:Int,user:Boolean) {}
        override fun onStartTrackingTouch(bar:SeekBar) {}
        override fun onStopTrackingTouch(bar:SeekBar) { if(ready)player.seekTo(bar.progress) }
    })
    player.setOnPreparedListener {
        if(dialog.isShowing) {
            ready=true;fit()
            spinner.visibility=View.GONE
            seek.max=it.duration.coerceAtLeast(1)
            seek.isEnabled=true;play.isEnabled=true
            toggle()
            ticker=scope.launch {
                while(ready) {
                    if(!seek.isPressed)seek.progress=player.currentPosition
                    time.text=stamp(seek.progress)+" / "+stamp(seek.max)
                    delay(350)
                }
            }
        }
    }
    player.setOnCompletionListener { play.text="▶" }
    player.setOnErrorListener { _,_,_->
        notice(t("Video unavailable. Save the file to open it.","ویدئو در دسترس نیست. فایل را ذخیره و باز کنید."))
        dialog.dismiss();true
    }
    view.surfaceTextureListener=object:TextureView.SurfaceTextureListener {
        override fun onSurfaceTextureAvailable(texture:android.graphics.SurfaceTexture,w:Int,h:Int) {
            try {
                surface=Surface(texture)
                player.setSurface(surface)
                if(!started) {
                    started=true
                    player.setDataSource(source)
                    player.prepareAsync()
                }
            } catch(e:Exception) { dialog.dismiss();problem(e) }
        }
        override fun onSurfaceTextureSizeChanged(texture:android.graphics.SurfaceTexture,w:Int,h:Int) {}
        override fun onSurfaceTextureUpdated(texture:android.graphics.SurfaceTexture) {}
        override fun onSurfaceTextureDestroyed(texture:android.graphics.SurfaceTexture):Boolean {
            if(ready)player.setSurface(null)
            surface?.release();surface=null
            return true
        }
    }
    dialog.setOnDismissListener {
        ready=false
        ticker?.cancel()
        view.surfaceTextureListener=null
        source.close()
        player.release()
        surface?.release()
    }
    dialog.setContentView(panel)
    activeDialog=dialog;dialog.show()
}
