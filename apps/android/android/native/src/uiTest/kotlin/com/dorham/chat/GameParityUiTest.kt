package com.dorham.chat

import android.os.Looper
import android.view.View
import android.view.ViewGroup
import android.widget.Button
import android.widget.TextView
import androidx.core.view.children
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk=[35], qualifiers="en-rUS-w360dp-h740dp")
class GameParityUiTest {
    private fun View.descendants():Sequence<View> = sequence {
        yield(this@descendants)
        if(this@descendants is ViewGroup)for(child in this@descendants.children)yieldAll(child.descendants())
    }
    private fun activity(run:(MainActivity)->Unit) {
        val controller=Robolectric.buildActivity(MainActivity::class.java)
        val host=controller.get()
        host.updater=NativeUpdate(host) { throw java.io.IOException("No external downloads during tests") }
        controller.setup()
        try {
            for(i in 0..150) {
                shadowOf(Looper.getMainLooper()).idle()
                if(!host.busy)break
                Thread.sleep(20)
            }
            host.fa=false
            host.data=obj("me" to obj("id" to "p0","displayName" to "Ali","status" to "busy"))
            run(host)
        } finally { controller.pause().stop().destroy() }
    }
    private fun MainActivity.labels()=screen.descendants().filterIsInstance<TextView>().map { it.text.toString() }.toList()
    private fun MainActivity.checkRoom(fragment:String) {
        val width=dp(360)
        val height=dp(740)
        screen.measure(View.MeasureSpec.makeMeasureSpec(width,View.MeasureSpec.EXACTLY),
            View.MeasureSpec.makeMeasureSpec(height,View.MeasureSpec.EXACTLY))
        screen.layout(0,0,width,height)
        assertTrue("Missing $fragment in "+labels(),labels().any { it.contains(fragment) })
        assertTrue(labels().any { it=="How to play" || it=="راهنمای بازی" })
    }
    private fun room(kind:String,state:Obj)=obj("id" to kind,"kind" to kind,"revision" to 1,
        "hostId" to "p0","self" to 0,"status" to "playing","serverNow" to 1700000000000L,"deadline" to 1700000015000L,
        "players" to 4,"seats" to List(4) { obj("id" to "p$it","name" to "P$it","left" to false) },"state" to state)
    @Test fun allArcadeRoomsRenderAndRespectServerInformation()=activity { host ->
        val ui=Games(host,"voice")
        val tested=mutableSetOf<String>()
        fun render(kind:String,phase:String,fragment:String,vararg fields:Pair<String,Any?>) {
            tested.add(kind)
            val state=obj("phase" to phase,"turn" to 0,"token" to "turn","submitted" to listOf(false,false,false,false),
                "round" to 1,"roundCount" to 5,*fields)
            ui.draw(room(kind,state))
            host.checkRoom(fragment)
        }
        render("target-dice","quick-pick","=  11","dice" to listOf(5,6))
        assertTrue(host.labels().containsAll(listOf("Bank","Roll")))
        render("treasure-grid","quick-turn","Gems remaining","tiles" to List<Int?>(25) { null },"remaining" to 5)
        val tiles=host.screen.descendants().filterIsInstance<Button>().filter { it.text.toString()=="?" }.toList()
        assertEquals(25,tiles.size)
        assertEquals(5,tiles.map { it.parent }.toSet().size)
        assertTrue(tiles.all { it.isEnabled })
        render("rps","quick-reveal","Round results","entries" to listOf(0,1,2,null),"gains" to listOf(1,1,1,0))
        render("high-low","quick-pick","K","rank" to 13)
        render("odd-one","quick-pick","◆","symbols" to listOf(0,0,1,0,0,0,0,0,0,0))
        render("color-sequence","quick-watch","Watch the pattern","sequence" to "123")
        render("memory-match","quick-pair","Match!","cards" to listOf(0,null,null,0),"matched" to listOf(true,false,false,true),"flipped" to listOf(0,3))
        render("number-hunt","quick-turn","↑","last" to obj("choice" to 38,"seat" to 2,"hint" to "higher"),"low" to 39,"high" to 42)
        render("poker","betting","Pot 120","hand" to 1,"blind" to 20,"bet" to 60,"board" to listOf(0,7,9),
            "stack" to listOf(980,920),"holes" to listOf(listOf(8,51),listOf(-1,-1)),"street" to listOf(60,60),
            "committed" to listOf(60,60),"controls" to obj("call" to 0,"canCheck" to true,"canRaise" to true,"minRaise" to 120,"maxRaise" to 1040))
        assertTrue(host.labels().containsAll(listOf("10♠","A♣","Check","Fold")))
        render("domino","turn","Tiles left to draw","counts" to listOf(4,4,4,4),"boneyard" to 11,
            "chain" to listOf(listOf(6,6)),"hand" to listOf(0,1,2,3),"mode" to "draw")
        render("words","guess","Guesses left","team" to 0,"captains" to listOf(0,1),"remaining" to listOf(8,7),
            "clue" to obj("text" to "dog","count" to 2),"guesses" to 3,"board" to List(25) { "word$it" },
            "roles" to List(25) { it%4 },"revealed" to List(25) { false })
        assertFalse(host.labels().contains("End guesses"))
        render("telephone","write","Submitted","done" to listOf(0,1),"submitted" to true,"total" to 4,"step" to 0)
        render("drawing","drawing","5 letters","drawer" to 2,"wordLength" to 5,"picture" to obj("strokes" to emptyList<Obj>()),
            "guesses" to listOf(obj("seat" to 1,"correct" to true)))
        render("ludo","roll","🎲 Roll","tokens" to List(4) { listOf(-1,-1,-1,-1) },"offsets" to listOf(0,13,26,39))
        render("four","turn","Your turn","board" to List(42) { -1 })
        assertEquals(games.keys,tested)
        host.fa=true
        render("target-dice","quick-pick","نگه دار","dice" to listOf(2,3))
    }
    @Test fun chessTapsRevealServerDestinationsAndShop()=activity { host ->
        val room=obj("id" to "chess","whiteId" to "p0","blackId" to "p1","whiteName" to "P0","blackName" to "P1",
            "status" to "playing","revision" to 5,"remaining" to listOf(30000,60000),
            "position" to obj("mode" to "elixer","turn" to 0,"coins" to listOf(4,2),"ply" to 2,
                "board" to List(64) { if(it==60)"K" else if(it==4)"k" else "" }),
            "log" to listOf("e1–e2","e8–d8"),"actions" to listOf(obj("from" to 60,"to" to 52),obj("buy" to "n","to" to 48)))
        Games(host,"voice").draw(room)
        host.checkRoom("Piece shop")
        fun tap(part:String) { host.screen.descendants().filterIsInstance<Button>().first { it.text.contains(part) }.performClick() }
        tap("♔")
        assertTrue(host.labels().contains("e1  →  e2"))
        tap("Knight")
        assertTrue(host.labels().contains("Knight  →  a2"))
        tap("Move history")
        assertTrue(host.activeDialog?.isShowing==true)
        host.activeDialog?.dismiss()
    }
}
