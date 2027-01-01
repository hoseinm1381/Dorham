package com.dorham.chat

import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.ComponentName
import android.content.Context
import android.os.PersistableBundle
import kotlinx.coroutines.*
import java.net.HttpURLConnection
import java.net.URL

// Keep only the encrypted registration being stopped. A later sign-in may have
// replaced the device token by the time Android gives the job network access.
class NotificationUnregisterJob : JobService() {
    companion object {
        internal fun schedule(context: Context, store: NotificationStore) {
            val token = store.prefs.getString("protectedCredential", null) ?: return
            val origin = store.prefs.getString("origin", null) ?: return
            val job = JobInfo.Builder(token.hashCode(), ComponentName(context, NotificationUnregisterJob::class.java))
                .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
                .setPersisted(true)
                .setExtras(PersistableBundle().apply {
                    putString("token", token)
                    putString("origin", origin)
                }).build()
            check(context.getSystemService(JobScheduler::class.java).schedule(job) == JobScheduler.RESULT_SUCCESS)
        }
    }

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private val pending = mutableMapOf<Int, Job>()

    override fun onStartJob(params: JobParameters): Boolean {
        pending[params.jobId] = scope.launch {
            val retry = withContext(Dispatchers.IO) {
                try {
                    val origin = NotificationPolicy.origin(params.extras.getString("origin").orEmpty())
                    val token = KeystoreCipher.decrypt(NotificationStore.KEY_ALIAS,
                        params.extras.getString("token").orEmpty(), createIfMissing = false)
                    val conn = DorhamRoutePlugin.open(URL("$origin/api/v1/notifications/unregister")) as HttpURLConnection
                    try {
                        conn.instanceFollowRedirects = false
                        conn.connectTimeout = 10000
                        conn.readTimeout = 10000
                        conn.requestMethod = "POST"
                        conn.doOutput = true
                        conn.setRequestProperty("Content-Type", "application/json")
                        conn.setRequestProperty("Authorization", "Bearer $token")
                        conn.outputStream.use { it.write("{}".toByteArray()) }
                        conn.responseCode !in setOf(200, 401, 403)
                    } finally {
                        conn.disconnect()
                    }
                } catch (_: Exception) {
                    true
                }
            }
            pending.remove(params.jobId)
            jobFinished(params, retry)
        }
        return true
    }

    override fun onStopJob(params: JobParameters): Boolean {
        pending.remove(params.jobId)?.cancel()
        return true
    }

    override fun onDestroy() {
        scope.cancel()
        super.onDestroy()
    }
}
