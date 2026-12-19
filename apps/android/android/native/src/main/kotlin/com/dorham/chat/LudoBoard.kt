package com.dorham.chat

import android.graphics.*
import android.view.View
import android.widget.LinearLayout

private val path=intArrayOf(91,92,93,94,95,81,66,51,36,21,6,7,8,23,38,53,68,83,99,100,101,102,103,104,119,134,133,132,131,130,129,143,158,173,188,203,218,217,216,201,186,171,156,141,125,124,123,122,121,120,105,90)
internal fun ludoSquare(offset:Int,value:Int,piece:Int):Int {
    if(value<0) {
        val yard=intArrayOf(16,25,160,151)[offset/13]
        return yard+(piece/2)*30+piece%2*2
    }
    if(value<51)return path[(value+offset)%52]
    val step=value-50
    return when(offset/13) { 0->105+step;1->step*15+7;2->119-step;else->(14-step)*15+7 }
}
internal class LudoBoard(val host:MainActivity,state:Obj,game:Obj,private val legal:List<Int> = emptyList(),private val move:(Int)->Unit = {}):View(host) {
    private val colors=intArrayOf(0xffd84963.toInt(),0xff218668.toInt(),0xffe5a62f.toInt(),0xff416dcc.toInt())
    private val paint=Paint(Paint.ANTI_ALIAS_FLAG)
    private val cells=mutableMapOf<Int,MutableList<Pair<Int,Int>>>()
    private val ownOffset=state.at("offsets",game.number("self")).toIntOrNull()?.div(13)
    private val hitAreas=mutableListOf<Pair<RectF,Int>>()
    init {
        val offsets=state.getAsJsonArray("offsets")
        state.getAsJsonArray("tokens")?.forEachIndexed { seat,tokens->
            val offset=offsets?.get(seat)?.asInt ?: seat*13
            if(offset in 0..39 && offset%13==0 && game.rows("seats").getOrNull(seat)?.flag("left")!=true)
                tokens.asJsonArray.forEachIndexed { piece,value->
                    cells.getOrPut(ludoSquare(offset,value.asInt,piece)) { mutableListOf() }.add(offset/13 to piece)
                }
        }
        contentDescription=host.t("Ludo board","صفحهٔ منچ")
        layoutParams=LinearLayout.LayoutParams(-1,-2)
    }
    override fun onMeasure(w:Int,h:Int) {
        val size=MeasureSpec.getSize(w)
        setMeasuredDimension(size,size)
    }
    override fun onTouchEvent(event:android.view.MotionEvent):Boolean {
        if(width==0 || legal.isEmpty())return false
        val x=event.x*15f/width
        val y=event.y*15f/width
        val hit=hitAreas.firstOrNull { it.first.contains(x,y) }?:return false
        if(event.action==android.view.MotionEvent.ACTION_UP) {
            performClick()
            move(hit.second)
        }
        return true
    }
    override fun performClick():Boolean { super.performClick();return true }
    override fun onDraw(canvas:Canvas) {
        hitAreas.clear()
        val unit=width/15f
        canvas.scale(unit,unit)
        canvas.drawColor(0xff151923.toInt())
        fun tile(cell:Int,color:Int) {
            val x=(cell%15).toFloat();val y=(cell/15).toFloat()
            paint.color=color
            canvas.drawRoundRect(x+.04f,y+.04f,x+.96f,y+.96f,.14f,.14f,paint)
        }
        for((index,cell) in path.withIndex())tile(cell,when(index%13) {
            0->colors[index/13];8->0xffbfcaf8.toInt();else->0xffe6e9f3.toInt()
        })
        for(i in 0..3) {
            val left=if(i==0 || i==3)0f else 9f
            val top=if(i<2)0f else 9f
            paint.color=colors[i]
            canvas.drawRoundRect(left+.1f,top+.1f,left+5.9f,top+5.9f,.45f,.45f,paint)
            paint.color=0xff1f2130.toInt()
            canvas.drawRoundRect(left+.6f,top+.6f,left+5.4f,top+5.4f,.38f,.38f,paint)
            for(step in 51..56)tile(ludoSquare(i*13,step,0),colors[i])
        }
        tile(112,Color.WHITE)
        for((cell,tokens) in cells) {
            val side=kotlin.math.ceil(kotlin.math.sqrt(tokens.size.toDouble())).toInt()
            for((i,token) in tokens.withIndex()) {
                val x=cell%15+(.5f+i%side)/side
                val y=cell/15+(.5f+i/side)/side
                val r=.47f/side
                if(token.first==ownOffset && token.second in legal) {
                    hitAreas+=RectF(x-r,y-r,x+r,y+r) to token.second
                    paint.color=Color.CYAN;canvas.drawCircle(x,y,r*1.17f,paint)
                }
                paint.color=Color.WHITE;canvas.drawCircle(x,y,r,paint)
                paint.color=colors[token.first];canvas.drawCircle(x,y,r*.87f,paint)
                paint.color=Color.WHITE;paint.textSize=r*1.25f;paint.textAlign=Paint.Align.CENTER
                canvas.drawText((token.second+1).toString(),x,y+r*.4f,paint)
            }
        }
    }
}
