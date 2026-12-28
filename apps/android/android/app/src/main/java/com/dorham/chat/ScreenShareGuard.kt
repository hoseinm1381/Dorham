package com.dorham.chat

/**
 * Pure state machine guarding MediaProjection requests, active screen-share leases,
 * and asynchronous stop/error callbacks against stale sessions or superseded share attempts.
 */
internal class ScreenShareGuard {
    data class Attempt(
        val sessionGeneration: Long,
        val attemptId: Long,
        val leaseId: String,
    )

    var pendingProjectionGeneration: Long = -1L
        private set
    var activeAttempt: Attempt? = null
        private set

    private var nextAttemptId: Long = 0L

    val activeLeaseId: String?
        get() = activeAttempt?.leaseId

    fun beginProjectionRequest(sessionGeneration: Long): Boolean {
        if (activeAttempt != null) return false
        require(pendingProjectionGeneration < 0L) { "A screen capture request is already open" }
        pendingProjectionGeneration = sessionGeneration
        return true
    }

    fun consumeProjectionResult(sessionGeneration: Long): Long {
        val expected = pendingProjectionGeneration
        pendingProjectionGeneration = -1L
        require(expected == sessionGeneration) { "Voice session changed. Retry sharing." }
        return expected
    }

    fun activate(sessionGeneration: Long, leaseId: String): Attempt {
        val attempt = Attempt(
            sessionGeneration = sessionGeneration,
            attemptId = ++nextAttemptId,
            leaseId = leaseId,
        )
        activeAttempt = attempt
        return attempt
    }

    fun isCurrent(attempt: Attempt, currentSessionGeneration: Long): Boolean =
        activeAttempt == attempt && attempt.sessionGeneration == currentSessionGeneration

    fun clearIfCurrent(attempt: Attempt, currentSessionGeneration: Long): Boolean {
        if (!isCurrent(attempt, currentSessionGeneration)) return false
        activeAttempt = null
        return true
    }

    fun reset() {
        pendingProjectionGeneration = -1L
        activeAttempt = null
    }
}
