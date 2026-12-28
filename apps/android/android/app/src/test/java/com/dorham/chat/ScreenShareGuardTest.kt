package com.dorham.chat

import org.junit.Assert.*
import org.junit.Test

class ScreenShareGuardTest {
    @Test
    fun rejectsStaleProjectionResultAfterSessionChanges() {
        val guard = ScreenShareGuard()
        assertTrue(guard.beginProjectionRequest(sessionGeneration = 1L))

        // Voice session restarted before MediaProjection dialog returned.
        assertThrows(IllegalArgumentException::class.java) {
            guard.consumeProjectionResult(sessionGeneration = 2L)
        }
        assertEquals(-1L, guard.pendingProjectionGeneration)
    }

    @Test
    fun staleStopOrFailureCallbackCannotKillNewerActiveShare() {
        val guard = ScreenShareGuard()
        assertTrue(guard.beginProjectionRequest(sessionGeneration = 1L))
        assertEquals(1L, guard.consumeProjectionResult(sessionGeneration = 1L))
        val first = guard.activate(sessionGeneration = 1L, leaseId = "lease-1")
        assertTrue(guard.isCurrent(first, currentSessionGeneration = 1L))

        // User stops first share and starts a second share (even with the same lease or a new lease).
        guard.reset()
        assertTrue(guard.beginProjectionRequest(sessionGeneration = 1L))
        assertEquals(1L, guard.consumeProjectionResult(sessionGeneration = 1L))
        val second = guard.activate(sessionGeneration = 1L, leaseId = "lease-2")

        // Late onStop / error callback from the first share must NOT clear or match the second share.
        assertFalse(guard.isCurrent(first, currentSessionGeneration = 1L))
        assertFalse(guard.clearIfCurrent(first, currentSessionGeneration = 1L))
        assertEquals("lease-2", guard.activeLeaseId)
        assertTrue(guard.isCurrent(second, currentSessionGeneration = 1L))

        // Only the current attempt can clear itself.
        assertTrue(guard.clearIfCurrent(second, currentSessionGeneration = 1L))
        assertNull(guard.activeLeaseId)
    }

    @Test
    fun rejectsOverlappingProjectionRequestsAndIgnoresWhenAlreadySharing() {
        val guard = ScreenShareGuard()
        assertTrue(guard.beginProjectionRequest(sessionGeneration = 5L))
        assertThrows(IllegalArgumentException::class.java) {
            guard.beginProjectionRequest(sessionGeneration = 5L)
        }

        assertEquals(5L, guard.consumeProjectionResult(sessionGeneration = 5L))
        guard.activate(sessionGeneration = 5L, leaseId = "lease-active")
        assertFalse(guard.beginProjectionRequest(sessionGeneration = 5L))
    }
}
