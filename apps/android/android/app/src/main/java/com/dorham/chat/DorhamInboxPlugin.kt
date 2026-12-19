package com.dorham.chat

import android.app.Dialog
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.widget.*
import androidx.core.widget.doAfterTextChanged
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import com.getcapacitor.JSObject
import com.getcapacitor.Plugin
import com.getcapacitor.PluginCall
import com.getcapacitor.PluginMethod
import com.getcapacitor.annotation.CapacitorPlugin

@CapacitorPlugin(name = "DorhamInbox")
class DorhamInboxPlugin : Plugin() {
    private var active: Dialog? = null

    @PluginMethod fun dismiss(call: PluginCall) {
        activity.runOnUiThread { active?.dismiss(); call.resolve() }
    }

    override fun handleOnDestroy() {
        activity.runOnUiThread { active?.dismiss() }
        super.handleOnDestroy()
    }

    @PluginMethod fun open(call: PluginCall) {
        // Only display metadata crosses the bridge. Credentials and messages stay with the session owner.
        val items = call.getArray("items") ?: return call.reject("Missing conversations")
        val index = InboxIndex((0 until items.length()).mapNotNull { i ->
            val item = items.optJSONObject(i) ?: return@mapNotNull null
            InboxEntry(item.optString("id"), item.optString("title"), item.optString("subtitle"), item.optBoolean("unread"))
        })
        val fa = call.getBoolean("fa") == true
        activity.runOnUiThread {
            if (active != null || activity.isFinishing || activity.isDestroyed) {
                call.resolve()
                return@runOnUiThread
            }
            val dialog = Dialog(activity, android.R.style.Theme_Material_NoActionBar)
            dialog.window?.let { if (android.os.Build.VERSION.SDK_INT >= 30) it.setDecorFitsSystemWindows(false) }
            var choice = JSObject()
            fun finish(action: String, id: String = "") {
                choice = JSObject().put("action", action).put("id", id)
                dialog.dismiss()
            }
            dialog.setOnDismissListener {
                if (active === dialog) active = null
                call.resolve(choice)
            }
            val ctx = dialog.context
            fun dp(n: Int) = (n * ctx.resources.displayMetrics.density).toInt()
            fun label(en: String, persian: String) = if (fa) persian else en
            val accent = Color.rgb(176, 171, 255)
            val muted = Color.rgb(182, 185, 202)
            val root = LinearLayout(ctx).apply {
                orientation = LinearLayout.VERTICAL
                layoutDirection = if (fa) View.LAYOUT_DIRECTION_RTL else View.LAYOUT_DIRECTION_LTR
                setPadding(dp(16), dp(8), dp(16), dp(8))
                setBackgroundColor(Color.rgb(22, 23, 30))
            }
            fun action(text: String, click: () -> Unit) = Button(ctx).apply {
                isAllCaps = false
                this.text = text
                setTextColor(accent)
                setBackgroundResource(android.R.drawable.list_selector_background)
                minHeight = dp(48)
                setOnClickListener { click() }
            }
            val header = LinearLayout(ctx)
            header.addView(TextView(ctx).apply {
                text = label("Messages", "پیام‌ها")
                textSize = 22f
                setTypeface(null, Typeface.BOLD)
                setTextColor(Color.WHITE)
                isAccessibilityHeading = true
            }, LinearLayout.LayoutParams(0, -2, 1f))
            header.addView(action(label("Close", "بستن")) { dialog.cancel() })
            root.addView(header)
            val search = EditText(ctx).apply {
                hint = label("Search names and channels", "جستجوی نام و کانال")
                setSingleLine()
                textSize = 16f
                minHeight = dp(48)
                setPadding(dp(14), 0, dp(14), 0)
                setHintTextColor(muted)
                background = GradientDrawable().apply {
                    setColor(Color.rgb(39, 41, 53))
                    cornerRadius = dp(14).toFloat()
                }
            }
            root.addView(search)
            val unread = CheckBox(ctx).apply {
                text = label("Unread only", "فقط خوانده‌نشده‌ها")
                minHeight = dp(48)
            }
            root.addView(unread)
            val empty = TextView(ctx).apply {
                text = label("No conversations found", "گفت‌وگویی پیدا نشد")
                gravity = Gravity.CENTER
                setTextColor(muted)
            }
            var rows = index.search("", false)
            val adapter = object : BaseAdapter() {
                override fun getCount() = rows.size
                override fun getItem(position: Int) = rows[position]
                override fun getItemId(position: Int) = position.toLong()
                override fun getView(position: Int, recycled: View?, parent: ViewGroup): View {
                    val row = recycled as? LinearLayout ?: LinearLayout(ctx).apply {
                        orientation = LinearLayout.VERTICAL
                        setPadding(dp(8), dp(10), dp(8), dp(10))
                        repeat(2) { i -> addView(TextView(ctx).apply {
                            textSize = if (i == 0) 17f else 14f
                            maxLines = 1
                            ellipsize = TextUtils.TruncateAt.END
                            setTextColor(if (i == 0) Color.WHITE else muted)
                        }) }
                    }
                    val entry = getItem(position)
                    (row.getChildAt(0) as TextView).apply {
                        text = entry.title
                        setTypeface(null, if (entry.unread) Typeface.BOLD else Typeface.NORMAL)
                    }
                    (row.getChildAt(1) as TextView).apply {
                        text = if (entry.unread) label("Unread · ", "خوانده‌نشده · ") + entry.subtitle else entry.subtitle
                        setTextColor(if (entry.unread) accent else muted)
                    }
                    return row
                }
            }
            val list = ListView(ctx).apply {
                this.adapter = adapter
                emptyView = empty
                setOnItemClickListener { _, _, position, _ -> finish("open", rows[position].id) }
            }
            fun filter() {
                rows = index.search(search.text.toString(), unread.isChecked)
                adapter.notifyDataSetChanged()
                list.setSelection(0)
            }
            search.doAfterTextChanged { filter() }
            unread.setOnCheckedChangeListener { _, _ -> filter() }
            root.addView(list, LinearLayout.LayoutParams(-1, 0, 1f))
            root.addView(empty, LinearLayout.LayoutParams(-1, 0, 1f))
            val footer = LinearLayout(ctx)
            footer.addView(action(label("Friends", "دوستان")) { finish("friends") }, LinearLayout.LayoutParams(0, -2, 1f))
            footer.addView(action(label("New message", "پیام جدید")) { finish("new") }, LinearLayout.LayoutParams(0, -2, 1f))
            root.addView(footer)
            if (android.os.Build.VERSION.SDK_INT >= 30) {
                ViewCompat.setOnApplyWindowInsetsListener(root) { view, insets ->
                    val safe = insets.getInsets(WindowInsetsCompat.Type.systemBars() or
                        WindowInsetsCompat.Type.displayCutout() or WindowInsetsCompat.Type.ime())
                    view.setPadding(dp(16) + safe.left, dp(8) + safe.top, dp(16) + safe.right, dp(8) + safe.bottom)
                    val typing = insets.isVisible(WindowInsetsCompat.Type.ime())
                    footer.visibility = if (typing) View.GONE else View.VISIBLE
                    header.visibility = if (typing && ctx.resources.configuration.orientation ==
                        android.content.res.Configuration.ORIENTATION_LANDSCAPE) View.GONE else View.VISIBLE
                    insets
                }
            }
            dialog.setContentView(root)
            dialog.window?.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE or
                WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_HIDDEN)
            dialog.show()
            active = dialog
        }
    }
}
