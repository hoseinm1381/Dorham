package com.dorham.chat

internal fun Obj.array(key:String) = get(key)?.takeIf { it.isJsonArray }?.asJsonArray?.toList().orEmpty()
internal fun Obj.number(key:String, fallback:Int = -1) = str(key).toIntOrNull() ?: fallback
internal fun Obj.at(key:String, index:Int) = array(key).getOrNull(index)?.takeIf { it.isJsonPrimitive }?.asString.orEmpty()
internal fun Obj.numbers(key:String) = array(key).map { if(it.isJsonPrimitive)it.asString.toIntOrNull() else null }
internal fun Obj.seat(index:Int) = rows("seats").getOrNull(index)?.str("name").orEmpty().ifBlank { "#${index+1}" }
internal fun Obj.reconnecting() = (str("pausedUntil").toLongOrNull() ?: 0L)>0
internal fun Obj.gameSeconds(elapsedMs:Long):Long {
    val end=str(if(reconnecting())"pausedUntil" else "deadline").toLongOrNull() ?: return 0
    val now=str("serverNow").toLongOrNull() ?: return 0
    return ((end-now-elapsedMs+999)/1000).coerceAtLeast(0)
}

internal fun Obj.canAct():Boolean {
    val self=number("self")
    if(str("status")!="playing" || reconnecting() || self<0 || rows("seats").getOrNull(self)?.flag("left")!=false)return false
    val s=child("state")
    val phase=s.str("phase")
    if(phase=="between")return rows("seats")[self].str("id")==str("hostId")
    return when(str("kind")) {
        "telephone" -> phase!="reveal" && !s.flag("submitted")
        "drawing" -> phase=="drawing" && self !in s.numbers("guessed")
        "words" -> self%2==s.number("team") && when(phase) {
            "clue" -> s.numbers("captains").getOrNull(self%2)==self
            "guess" -> self !in s.numbers("captains")
            else -> false
        }
        else -> when(phase) {
            "quick-pick" -> s.at("submitted",self)=="false"
            "quick-pair","quick-watch","quick-reveal" -> false
            else -> self==s.number("turn")
        }
    }
}

internal const val TREASURE_WIDTH=5
internal fun nearGemClue(a:Int,b:Int) = a>=0 && b>=0 && a!=b &&
    kotlin.math.abs(a/TREASURE_WIDTH-b/TREASURE_WIDTH)<=1 && kotlin.math.abs(a%TREASURE_WIDTH-b%TREASURE_WIDTH)<=1
internal fun diceStart(s:Obj):String {
    val dice=s.numbers("dice").filterNotNull()
    if(dice.size!=2 || dice.any { it !in 1..6 })return ""
    return dice.joinToString("  +  ") { "⚀⚁⚂⚃⚄⚅"[it-1].toString()+" "+it }+"  =  "+dice.sum()
}
internal val chessPrices=linkedMapOf("p" to 1,"n" to 3,"b" to 3,"r" to 5,"q" to 9)
internal fun chessMoves(actions:List<Obj>, selected:Int?, buy:String) = actions.filter {
    if(buy.isNotEmpty())it.str("buy")==buy else selected!=null && it.number("from")==selected && it.str("buy").isEmpty()
}
internal fun chessSquare(i:Int) = ('a'+i%8).toString()+(8-i/8)
internal fun pokerCard(n:Int) = if(n !in 0..51)"▣" else (if(n%13==8)"10" else "23456789TJQKA"[n%13].toString())+"♠♥♦♣"[n/13]
internal fun Obj.potTotal()=numbers("committed").filterNotNull().sum()
internal fun Obj.raiseRange():IntRange {
    val controls=child("controls")
    if(!controls.flag("canRaise"))return IntRange.EMPTY
    val high=controls.number("maxRaise")
    return minOf(high,controls.number("minRaise"))..high
}
internal fun gameGuide(kind:String, fa:Boolean):String {
    fun rule(en:String,ir:String)=if(fa)ir else en
    return when(kind) {
        "chess" -> rule("Checkmate the opposing king. Select a piece, then a marked square. The clocks start when both players join. In Elixer, begin with a king and 3 coins. Earn 1 coin each turn. Spend coins to place pieces in your first two ranks.",
            "شاه حریف را مات کن. اول مهره و بعد خانهٔ مشخص‌شده را بزن. ساعت از ورود هر دو بازیکن شروع می‌شود. در الیکسیر با یک شاه و ۳ سکه شروع می‌کنی و هر نوبت یک سکه می‌گیری. مهره‌ها را در دو ردیف خودت بخر.")
        "poker" -> rule("Use your private pair and five shared cards to form the best five-card hand. Call to match, raise to set the total for this street, or fold. The host deals between hands. Chips have no cash value.",
            "از دو کارت خودت و پنج کارت مشترک بهترین دست پنج‌تایی را بساز. شرط را برابر کن، مبلغ کل این مرحله را بالا ببر یا کنار بکش. میزبان دست جدید را شروع می‌کند. ژتون‌ها ارزش پولی ندارند.")
        "domino" -> rule("Play your last tile first or keep the fewest pips. The highest double opens. Match either end, draw if needed or pass in block mode. Reach 100 points to win.",
            "بالاترین جفت بازی را شروع می‌کند. به یک سر زنجیره مهره اضافه کن. اگر نمی‌توانی، بردار یا در حالت بسته رد کن. دستت را خالی کن یا کمترین نقطه را نگه دار. برنده به ۱۰۰ امتیاز می‌رسد.")
        "telephone" -> rule("Write a sentence. Take turns drawing what you read and describing what you see. Submit before time runs out. Browse the albums together at the end.",
            "جمله‌ای بنویس. هر نوبت آنچه می‌خوانی بکش یا آنچه می‌بینی توصیف کن. پیش از پایان زمان ثبت کن. آخر بازی آلبوم‌ها را با هم ببینید.")
        "drawing" -> rule("One player draws a secret word. Others guess before the clock runs out. Fast guesses score more. Each correct answer earns points for the artist too.",
            "نقاش کلمهٔ مخفی را می‌کشد و دیگران پیش از پایان زمان حدس می‌زنند. حدس سریع‌تر امتیاز بیشتری دارد. نقاش هم برای هر پاسخ درست امتیاز می‌گیرد.")
        "words" -> rule("Seats alternate teams. Captains see the key and give a single word and count. Guess up to that count plus one. Wrong words end the turn. Danger loses the game. Reveal your team's words first.",
            "صندلی‌ها یکی در میان هم‌تیم‌اند. کاپیتان کلید را می‌بیند و یک واژه و یک عدد می‌گوید. تا یک بار بیشتر از عدد حدس بزن. اشتباه نوبت را تمام می‌کند. واژهٔ خطر یعنی باخت. واژه‌های تیمت را زودتر پیدا کن.")
        "ludo" -> rule("Roll six to leave the yard and roll again. Three sixes lose the turn. Capture by landing on an opponent outside safe squares. Finish all four with exact rolls.",
            "با شش خارج شو و دوباره تاس بریز. سه شش پیاپی نوبت را می‌سوزاند. بیرون خانه‌های امن می‌توانی مهرهٔ حریف را بزنی. هر چهار مهره را با عدد دقیق به مقصد برسان.")
        "four" -> rule("Tap a column to drop a counter. Connect four across, down or diagonally before your opponent.",
            "ستونی را انتخاب کن تا مهره پایین بیفتد. چهار مهره را افقی، عمودی یا مورب زودتر از حریف به هم وصل کن.")
        "rps" -> rule("Choose in secret. Rock beats scissors, paper beats rock, scissors beat paper. Score a point for each opponent you beat over five rounds.",
            "مخفیانه انتخاب کن. سنگ قیچی، کاغذ سنگ و قیچی کاغذ را می‌برد. در پنج دور برای هر حریفی که ببری یک امتیاز بگیر.")
        "high-low" -> rule("Predict whether the next card is higher or lower. Ace is low. Ranks cannot tie. Score one per correct guess in five rounds.",
            "بالاتر یا پایین‌تر بودن کارت بعدی را حدس بزن. آس کمترین است و کارت‌ها برابر نمی‌شوند. در پنج دور هر حدس درست یک امتیاز دارد.")
        "target-dice" -> rule("Keep both dice or add one more roll. Closest to 12 without going over wins a point. Five rounds.",
            "جمع دو تاس را نگه دار یا یک تاس دیگر بریز. نزدیک‌ترین جمع به ۱۲ که از آن رد نشود یک امتیاز می‌گیرد. بازی پنج دور است.")
        "odd-one" -> rule("Find the different symbol before time runs out. Each correct choice earns one point over five rounds.",
            "قبل از پایان زمان نماد متفاوت را پیدا کن. در پنج دور به ازای هر انتخاب درست یک امتیاز بگیر.")
        "color-sequence" -> rule("Remember the numbered colors. Repeat the pattern in order when it disappears. Each of five rounds adds a number.",
            "رنگ‌های شماره‌دار را به خاطر بسپار. بعد از پنهان شدن به همان ترتیب تکرار کن. در هر یک از پنج دور یک عدد اضافه می‌شود.")
        "memory-match" -> rule("Reveal two cards each turn. Pairs stay face up and score a point. The turn changes after every attempt.",
            "هر نوبت دو کارت برگردان. جفت‌ها باز می‌مانند و یک امتیاز دارند. بعد از هر تلاش نوبت عوض می‌شود.")
        "number-hunt" -> rule("Guess a number from 1 to 50. Use the higher or lower clues. The first correct guess wins.",
            "عددی از ۱ تا ۵۰ حدس بزن. از نشانهٔ بالاتر و پایین‌تر کمک بگیر. اولین حدس درست برنده است.")
        "treasure-grid" -> rule("Tap one hidden square per turn. Numbers count gems in eight adjacent squares, including gems already found. Find the most of the five gems to win.",
            "هر نوبت یک خانهٔ بسته را بزن. عدد هر خانه تعداد جواهر در هشت خانهٔ اطراف، حتی جواهرهای پیدا شده، است. از پنج جواهر بیشترین را پیدا کن.")
        else -> ""
    }
}

/** Only apply adjacent revisions of this viewer's game. Missing packets require an authorized reload. */
internal fun Obj.advanceGame(event:Obj, canvas:Boolean):Obj? {
    if(str("id")!=event.str("id") || number("revision")+1!=event.number("revision"))return null
    val next=deepCopy()
    val state=next.child("state")
    if(canvas) {
        if(event.str("token")!=state.str("token") || !state.has("picture"))return null
        val picture=state.child("picture")
        when(event.str("type")) {
            "clear" -> state.add("picture",obj("points" to 0,"strokes" to emptyList<Obj>()))
            "stroke" -> {
                val stroke=event.child("stroke")
                val count=stroke.array("points").size
                val lines=picture.getAsJsonArray("strokes")?:return null
                if(count !in 1..100 || lines.size()>=160)return null
                lines.add(stroke)
                picture.addProperty("points",picture.number("points",0)+count)
            }
            else -> return null
        }
        next.add("serverNow",event.get("serverNow"))
        next.add("revision",event.get("revision"))
    } else {
        val delta=event.child("delta")
        if(delta.number("from")!=number("revision"))return null
        fun merge(into:Obj,fields:String,removed:String) {
            for((k,v) in delta.child(fields).entrySet())into.add(k,v)
            for(k in delta.array(removed))into.remove(k.asString)
        }
        merge(next,"changed","removed")
        merge(state,"state","stateRemoved")
    }
    return next.takeIf { it.str("id")==str("id") && it.number("revision")==event.number("revision") }
}
