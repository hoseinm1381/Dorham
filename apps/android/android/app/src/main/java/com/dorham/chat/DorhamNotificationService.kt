package com.dorham.chat

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.net.Network
import android.net.Uri
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import android.provider.Settings
import android.util.Log
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import org.json.JSONArray
import org.json.JSONObject
import java.io.ByteArrayOutputStream
import java.net.HttpURLConnection
import java.net.URL
import kotlin.random.Random

class DorhamNotificationService : Service() {
    companion object {
        private const val TAG = "DorhamNotifService"
        private const val CONNECTION_CHANNEL = "dorham.connection"
        private const val MESSAGES_CHANNEL = "dorham.messages"
        private const val CONNECTION_NOTIFICATION_ID = 8042

        @Volatile
        var appVisible = false

        @Volatile
        var status = "stopped"

        fun resume(context: Context) {
            val store = NotificationStore(context)
            if (!store.prefs.getBoolean("enabled", false) || store.credential() == null || !permitted(context)) {
                return
            }
            try {
                context.startForegroundService(Intent(context, DorhamNotificationService::class.java))
            } catch (_: IllegalStateException) {
                status = "open-app"
            } catch (_: SecurityException) {
                status = "permission"
            }
        }

        fun permitted(context: Context): Boolean {
            val manager = context.getSystemService(NotificationManager::class.java)
            return NotificationPolicy.canDeliver(
                manager.areNotificationsEnabled(),
                Build.VERSION.SDK_INT < 33 ||
                    context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED,
                manager.getNotificationChannel(MESSAGES_CHANNEL)?.importance == NotificationManager.IMPORTANCE_NONE,
            )
        }

        fun reset(context: Context) {
            NotificationStore(context).clear()
            stop(context)
        }

        fun stop(context: Context) {
            context.stopService(Intent(context, DorhamNotificationService::class.java))
            val manager = context.getSystemService(NotificationManager::class.java)
            manager.activeNotifications
                .filter { it.notification.channelId == MESSAGES_CHANNEL }
                .forEach { manager.cancel(it.tag, it.id) }
        }
    }

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val networkWake = Channel<Unit>(Channel.CONFLATED)
    private var job: Job? = null

    @Volatile
    private var connection: HttpURLConnection? = null

    private lateinit var store: NotificationStore
    private var registered = false

    private val network = object : ConnectivityManager.NetworkCallback() {
        override fun onAvailable(network: Network) {
            networkWake.trySend(Unit)
        }
    }

    private fun isPersian(): Boolean =
        store.prefs.getString("language", "en-US").orEmpty().startsWith("fa")

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        store = NotificationStore(this)
        val manager = getSystemService(NotificationManager::class.java)
        manager.activeNotifications
            .filter { it.tag?.startsWith("message:") == true }
            .forEach { manager.cancel(it.tag, it.id) }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == "stop-alerts") {
            synchronized(NotificationStore.guard) {
                runCatching { NotificationUnregisterJob.schedule(this, store) }
                    .onFailure { Log.w(TAG, "Unable to schedule notification removal") }
                reset(this)
            }
            stopSelf()
            return START_NOT_STICKY
        }

        if (intent?.action == "mute-chat") {
            val conversation = intent.getStringExtra("conversationId").orEmpty()
            val origin = store.prefs.getString("origin", "").orEmpty()
            val account = store.prefs.getString("accountId", "").orEmpty()
            if (
                NotificationPolicy.identifier(conversation) &&
                account.isNotEmpty() &&
                intent.getStringExtra("accountId") == account &&
                intent.getStringExtra("origin") == origin
            ) {
                store.setChatMuted(origin, account, conversation, true)
                getSystemService(NotificationManager::class.java).cancel("conversation:$conversation", 0)
            }
        }

        if (!store.prefs.getBoolean("enabled", false) || store.credential() == null || !permitted(this)) {
            stopSelf()
            return START_NOT_STICKY
        }

        val manager = getSystemService(NotificationManager::class.java)
        manager.createNotificationChannel(
            NotificationChannel(
                CONNECTION_CHANNEL,
                if (isPersian()) "اتصال اعلان‌ها" else "Notification connection",
                NotificationManager.IMPORTANCE_LOW,
            )
        )

        try {
            if (Build.VERSION.SDK_INT >= 34) {
                startForeground(
                    CONNECTION_NOTIFICATION_ID,
                    connectionNotification(),
                    ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE,
                )
            } else {
                startForeground(CONNECTION_NOTIFICATION_ID, connectionNotification())
            }
        } catch (error: Exception) {
            Log.w(TAG, "Foreground notification start failed: ${error.javaClass.simpleName}")
            status = "permission"
            stopSelf()
            return START_NOT_STICKY
        }

        if (job?.isActive != true) {
            runCatching {
                getSystemService(ConnectivityManager::class.java).registerDefaultNetworkCallback(network)
                registered = true
            }.onFailure { Log.w(TAG, "Network callback registration failed: ${it.message}") }
            job = scope.launch { receive() }
        }
        return START_STICKY
    }

    private fun connectionNotification(): Notification {
        val pendingFlags = PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        val open = PendingIntent.getActivity(this, 8042, Intent(this, MainActivity::class.java), pendingFlags)
        val stop = PendingIntent.getService(
            this,
            8043,
            Intent(this, DorhamNotificationService::class.java).setAction("stop-alerts"),
            pendingFlags,
        )
        val hide = PendingIntent.getActivity(
            this,
            8044,
            Intent(Settings.ACTION_CHANNEL_NOTIFICATION_SETTINGS)
                .putExtra(Settings.EXTRA_APP_PACKAGE, packageName)
                .putExtra(Settings.EXTRA_CHANNEL_ID, CONNECTION_CHANNEL),
            pendingFlags,
        )
        val text = if (status == "connected") {
            if (isPersian()) "دریافت پیام‌ها و اشاره‌ها در پس‌زمینه" else "Listening for messages and mentions"
        } else {
            if (isPersian()) "در انتظار اتصال به سرور دورهم" else "Waiting for the Dorham server connection"
        }
        return Notification.Builder(this, CONNECTION_CHANNEL)
            .setSmallIcon(android.R.drawable.ic_dialog_email)
            .setContentTitle("Dorham")
            .setContentText(text)
            .setContentIntent(open)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .addAction(
                Notification.Action.Builder(
                    null,
                    if (isPersian()) "پنهان کردن اعلان اتصال" else "Hide connection notice",
                    hide,
                ).build()
            )
            .addAction(
                Notification.Action.Builder(
                    null,
                    if (isPersian()) "توقف اعلان‌ها" else "Stop alerts",
                    stop,
                ).build()
            )
            .build()
    }

    private fun state(value: String) {
        if (status == value) return
        status = value
        if (store.prefs.getBoolean("enabled", false) && permitted(this)) {
            getSystemService(NotificationManager::class.java)
                .notify(CONNECTION_NOTIFICATION_ID, connectionNotification())
        }
    }

    private fun exchange(origin: String, credential: String, body: JSONObject): JSONObject {
        val conn = DorhamRoutePlugin.open(URL("$origin/api/v1/notifications/poll")) as HttpURLConnection
        connection = conn
        try {
            conn.instanceFollowRedirects = false
            conn.connectTimeout = 15000
            conn.readTimeout = 70000
            conn.requestMethod = "POST"
            conn.doOutput = true
            conn.setRequestProperty("Content-Type", "application/json")
            conn.setRequestProperty("Authorization", "Bearer $credential")
            conn.outputStream.use { it.write(body.toString().toByteArray(Charsets.UTF_8)) }

            val code = conn.responseCode
            if (code == 401 || code == 403) throw CredentialExpired()
            require(code == 200) { "Poll HTTP $code" }

            val output = ByteArrayOutputStream()
            conn.inputStream.use { input ->
                val buffer = ByteArray(4096)
                while (true) {
                    val size = input.read(buffer)
                    if (size < 0) break
                    require(output.size() + size <= 65536) { "Poll response too large" }
                    output.write(buffer, 0, size)
                }
            }
            return JSONObject(output.toString("UTF-8"))
        } finally {
            conn.disconnect()
            if (connection === conn) connection = null
        }
    }

    private class CredentialExpired : Exception()

    private suspend fun receive() {
        val session = synchronized(NotificationStore.guard) {
            store.credential()?.let { it to store.prefs.getString("protectedCredential", null) }
        } ?: run {
            stopSelf()
            return
        }
        val credential = session.first
        fun isCurrentSession(): Boolean =
            store.prefs.getString("protectedCredential", null) == session.second

        val origin = try {
            NotificationPolicy.origin(store.prefs.getString("origin", "").orEmpty())
        } catch (_: Exception) {
            stopSelf()
            return
        }

        var failures = 0
        var ack = emptyList<String>()
        var connected = false

        while (currentCoroutineContext().isActive && store.prefs.getBoolean("enabled", false) && isCurrentSession()) {
            if (!permitted(this)) {
                status = "permission"
                stopSelf()
                return
            }
            try {
                state(if (connected) "connected" else "connecting")
                val payload = JSONObject()
                    .put("ack", JSONArray(ack))
                    .put("waitSeconds", if (connected) 55 else 0)
                val response = exchange(origin, credential, payload)
                currentCoroutineContext().ensureActive()
                if (!isCurrentSession()) return

                ack = emptyList()
                connected = true
                state("connected")
                failures = 0

                val items = response.getJSONArray("items")
                require(items.length() <= 64)
                val received = mutableListOf<String>()
                val wake = if (items.length() > 0) {
                    getSystemService(PowerManager::class.java)
                        .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "Dorham:notificationDelivery")
                        .apply { acquire(10000) }
                } else {
                    null
                }
                try {
                    for (index in 0 until items.length()) {
                        currentCoroutineContext().ensureActive()
                        val item = items.getJSONObject(index)
                        val id = item.getString("id")
                        val conversation = item.getString("conversationId")
                        require(NotificationPolicy.identifier(id) && NotificationPolicy.identifier(conversation))
                        if (!isCurrentSession() || !store.prefs.getBoolean("enabled", false)) return
                        if (!permitted(this)) {
                            status = "permission"
                            stopSelf()
                            return
                        }
                        if (id !in store.handled()) {
                            if (!appVisible) {
                                synchronized(NotificationStore.guard) {
                                    if (store.reserveChatAlert(conversation, System.currentTimeMillis())) {
                                        showMessage(conversation, origin)
                                    }
                                }
                            }
                            store.remember(id)
                        }
                        received.add(id)
                    }
                } finally {
                    if (wake?.isHeld == true) wake.release()
                }
                ack = received
            } catch (_: CredentialExpired) {
                synchronized(NotificationStore.guard) {
                    if (isCurrentSession()) {
                        store.clear(false)
                        status = "sign-in"
                        stopSelf()
                    }
                }
                return
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (error: Exception) {
                currentCoroutineContext().ensureActive()
                Log.w(TAG, "Notification poll failed: ${error.javaClass.simpleName}")
                state("reconnecting")
                val pause = NotificationPolicy.retryMillis(failures++) + Random.nextLong(0, 1000)
                withTimeoutOrNull(pause) { networkWake.receive() }
            }
        }
    }

    private fun showMessage(conversation: String, origin: String) {
        val manager = getSystemService(NotificationManager::class.java)
        manager.createNotificationChannel(
            NotificationChannel(
                MESSAGES_CHANNEL,
                if (isPersian()) "پیام‌ها و اشاره‌ها" else "Messages and mentions",
                NotificationManager.IMPORTANCE_DEFAULT,
            )
        )
        val pendingFlags = PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        val openIntent = Intent(this, MainActivity::class.java)
            .setData(Uri.parse("$origin/?conversation=$conversation"))
        val open = PendingIntent.getActivity(this, conversation.hashCode(), openIntent, pendingFlags)
        val account = store.prefs.getString("accountId", "").orEmpty()
        val muteIntent = Intent(this, DorhamNotificationService::class.java)
            .setAction("mute-chat")
            .setData(Uri.parse("dorham://mute/$account/$conversation"))
            .putExtra("conversationId", conversation)
            .putExtra("origin", origin)
            .putExtra("accountId", account)
        val mute = PendingIntent.getService(this, conversation.hashCode(), muteIntent, pendingFlags)

        manager.notify(
            "conversation:$conversation",
            0,
            Notification.Builder(this, MESSAGES_CHANNEL)
                .setSmallIcon(android.R.drawable.ic_dialog_email)
                .setContentTitle("Dorham")
                .setContentText(if (isPersian()) "پیام جدید در دورهم" else "New message in Dorham")
                .setVisibility(Notification.VISIBILITY_PRIVATE)
                .setContentIntent(open)
                .setAutoCancel(true)
                .addAction(
                    Notification.Action.Builder(
                        null,
                        if (isPersian()) "بی‌صدا کردن این گفتگو" else "Mute this chat",
                        mute,
                    ).build()
                )
                .build(),
        )
    }

    override fun onDestroy() {
        job?.cancel()
        connection?.disconnect()
        networkWake.close()
        scope.cancel()
        if (registered) {
            runCatching { getSystemService(ConnectivityManager::class.java).unregisterNetworkCallback(network) }
                .onFailure { Log.w(TAG, "Network callback unregister failed: ${it.message}") }
            registered = false
        }
        if (status !in listOf("sign-in", "permission", "open-app")) {
            status = "stopped"
        }
        stopForeground(STOP_FOREGROUND_REMOVE)
        super.onDestroy()
    }
}

class DorhamNotificationBootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action in listOf(Intent.ACTION_BOOT_COMPLETED, Intent.ACTION_MY_PACKAGE_REPLACED)) {
            DorhamNotificationService.resume(context)
        }
    }
}
