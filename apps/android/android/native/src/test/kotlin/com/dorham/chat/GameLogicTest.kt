package com.dorham.chat

import org.junit.Assert.*
import org.junit.Test

class GameLogicTest {
    private fun view(kind:String,phase:String,self:Int=0,vararg fields:Pair<String,Any?>)=obj(
        "kind" to kind,"status" to "playing","self" to self,"hostId" to "p0",
        "seats" to List(4) { obj("id" to "p$it","name" to "Player $it","left" to false) },
        "state" to obj("phase" to phase,*fields)
    )
    @Test fun allGamesHaveLocalizedGuidesAndCurrentClientVersion() {
        assertEquals(15,games.size)
        for(kind in games.keys+"chess") {
            assertTrue(kind,gameGuide(kind,false).contains(" "))
            assertTrue(kind,gameGuide(kind,true).any { it in '\u0600'..'\u06ff' })
        }
        assertEquals("/games?channelId=c&clientVersion=2.7.4",gameUrl("/games?channelId=c"))
        assertEquals("/games/id?clientVersion=2.7.4",gameUrl("/games/id"))
    }
    @Test fun treasuryGeometryMatchesServerAndDoesNotWrap() {
        assertEquals(5,TREASURE_WIDTH)
        assertEquals(listOf(1,5,6),(0 until 25).filter { nearGemClue(0,it) })
        assertEquals(listOf(3,8,9),(0 until 25).filter { nearGemClue(4,it) })
        assertEquals(8,(0 until 25).count { nearGemClue(12,it) })
        assertFalse(nearGemClue(-1,0))
    }
    @Test fun diceAvailableBeforeRollOrTotals() {
        val v=view("target-dice","quick-pick",0,"dice" to listOf(4,6),"submitted" to listOf(false,true))
        val s=v.child("state")
        assertFalse(s.has("totals"))
        assertTrue(diceStart(s).endsWith("=  10"))
        assertTrue(v.canAct())
        v.addProperty("self",1)
        assertFalse(v.canAct())
        v.addProperty("self",-1)
        assertFalse(v.canAct())
    }
    @Test fun deadlineUsesServerClockAndRespectsReconnection() {
        val v=view("memory-match","quick-turn",0,"turn" to 0)
        v.addProperty("serverNow",1800000000000L)
        v.addProperty("deadline",1800000006500L)
        assertEquals(7L,v.gameSeconds(0))
        assertEquals(1L,v.gameSeconds(6000))
        assertEquals(0L,v.gameSeconds(6600))
        assertTrue(v.canAct())
        v.addProperty("pausedUntil",1800000030000L)
        assertEquals(25L,v.gameSeconds(5000))
        assertFalse(v.canAct())
        assertFalse(view("memory-match","quick-pair",0,"turn" to 0).canAct())
        assertFalse(view("color-sequence","quick-watch",0).canAct())
    }
    @Test fun partyActionsFollowPrivateServerState() {
        val clue=view("words","clue",0,"team" to 0,"captains" to listOf(0,1))
        assertTrue(clue.canAct())
        clue.child("state").addProperty("phase","guess")
        assertFalse(clue.canAct())
        clue.addProperty("self",2)
        assertTrue(clue.canAct())
        clue.addProperty("self",3)
        assertFalse(clue.canAct())
        assertFalse(view("telephone","write",1,"submitted" to true).canAct())
        assertTrue(view("telephone","draw",2,"submitted" to false).canAct())
        assertFalse(view("drawing","drawing",2,"guessed" to listOf(2)).canAct())
        assertTrue(view("drawing","drawing",0,"drawer" to 0).canAct())
        assertFalse(view("drawing","reveal",0,"drawer" to 0).canAct())
    }
    @Test fun pokerAndDominoRespectHostAndChips() {
        assertTrue(view("domino","between",0).canAct())
        assertFalse(view("poker","between",2).canAct())
        val s=obj("committed" to listOf(20,40,120),"controls" to obj("canRaise" to true,"minRaise" to 100,"maxRaise" to 80))
        assertEquals(180,s.potTotal())
        assertEquals(80..80,s.raiseRange())
        s.child("controls").addProperty("canRaise",false)
        assertTrue(s.raiseRange().isEmpty())
        assertEquals("▣",pokerCard(-1))
        assertEquals("10♠",pokerCard(8))
        assertEquals("A♣",pokerCard(51))
    }
    @Test fun legalMovesPreservePromotionChoicesAndOnlyShowSelectedPurchases() {
        val moves=listOf(obj("from" to 8,"to" to 0,"promotion" to "q"),
            obj("from" to 8,"to" to 0,"promotion" to "r"),obj("buy" to "n","to" to 48))
        assertTrue(chessMoves(moves,null,"").isEmpty())
        assertEquals(2,chessMoves(moves,8,"").size)
        assertEquals(48,chessMoves(moves,null,"n").single().number("to"))
        assertEquals("a8",chessSquare(0))
        assertEquals("h1",chessSquare(63))
        assertEquals(listOf(1,3,3,5,9),chessPrices.values.toList())
    }
    @Test fun liveUpdatesRequireSameRoomAndContiguousRevisions() {
        val current=obj("id" to "room","revision" to 2,"state" to obj("token" to "a","phase" to "drawing",
            "picture" to obj("points" to 0,"strokes" to emptyList<Obj>())))
        val stroke=obj("id" to "room","token" to "a","type" to "stroke","revision" to 3,"serverNow" to 5,
            "stroke" to obj("points" to listOf(listOf(0,0),listOf(500,500))))
        val updated=requireNotNull(current.advanceGame(stroke,true))
        assertEquals(2,updated.child("state").child("picture").number("points"))
        assertEquals(0,current.child("state").child("picture").number("points"))
        assertNull(updated.advanceGame(stroke,true))
        val delta=obj("id" to "room","revision" to 4,"delta" to obj("from" to 3,
            "changed" to obj("revision" to 4),"state" to obj("phase" to "reveal"),"stateRemoved" to listOf("token")))
        assertNull(current.advanceGame(delta,false))
        val reveal=requireNotNull(updated.advanceGame(delta,false))
        assertEquals("reveal",reveal.child("state").str("phase"))
        assertFalse(reveal.child("state").has("token"))
        delta.addProperty("id","another")
        assertNull(updated.advanceGame(delta,false))
    }
}
