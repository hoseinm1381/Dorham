package com.dorham.chat

import android.view.*
import android.widget.ListView
import kotlin.math.abs

/** Keep ListView's native press, long-press and vertical fling until a horizontal gesture wins. */
internal class MessageList(private val host:MainActivity):ListView(host) {
    var replyAt:((Int)->Unit)?=null
    var backToRooms:(()->Unit)?=null
    private var startX=0f
    private var startY=0f
    private var position=INVALID_POSITION
    private var dragging=false
    private var item:View?=null
    private val slop=ViewConfiguration.get(host).scaledTouchSlop
    private fun release() {
        item?.translationX=0f
        item=null
        dragging=false
        position=INVALID_POSITION
    }
    override fun onTouchEvent(event:MotionEvent):Boolean {
        val x=(event.x-startX)*(if(host.fa)-1 else 1)
        val y=abs(event.y-startY)
        when(event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                release()
                startX=event.x
                startY=event.y
                position=pointToPosition(startX.toInt(),startY.toInt())
                item=getChildAt(position-firstVisiblePosition)
            }
            MotionEvent.ACTION_POINTER_DOWN, MotionEvent.ACTION_CANCEL -> release()
            MotionEvent.ACTION_MOVE -> {
                if(!dragging && position!=INVALID_POSITION) {
                    if(y>slop && y>=abs(x))release()
                    else if(abs(x)>slop*2 && abs(x)>y*1.5f && (x>0 || replyAt!=null)) {
                        val cancel=MotionEvent.obtain(event)
                        cancel.action=MotionEvent.ACTION_CANCEL
                        super.onTouchEvent(cancel)
                        cancel.recycle()
                        dragging=true
                    }
                }
                if(dragging) {
                    item?.translationX=(event.x-startX).coerceIn(-host.dp(70).toFloat(),host.dp(70).toFloat())
                    return true
                }
            }
            MotionEvent.ACTION_UP -> {
                if(dragging) {
                    val index=position
                    val stable=item===getChildAt(index-firstVisiblePosition)
                    release()
                    if(stable && abs(x)>host.dp(56) && abs(x)>y) {
                        performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY)
                        if(x<0)replyAt?.invoke(index) else backToRooms?.invoke()
                    }
                    return true
                }
                release()
            }
        }
        return super.onTouchEvent(event)
    }
}
