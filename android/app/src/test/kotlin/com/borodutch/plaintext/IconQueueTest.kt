package com.borodutch.plaintext

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class IconQueueTest {
    @Test
    fun order() {
        val q = IconQueue(atOnce = 2)
        assertTrue(q.want("a", "one.com", false))
        assertTrue(q.want("a", "two.com", false))
        assertTrue(q.want("a", "three.com", false))
        // Asked once since the last clear.
        assertFalse(q.want("a", "one.com", false))
        // The open item jumps the list's rows.
        assertFalse(q.want("a", "three.com", true))
        assertTrue(q.want("a", "open.com", true))
        assertEquals("a" to "open.com", q.next())
        assertEquals("a" to "three.com", q.next())
        // Two at once.
        assertNull(q.next())
        val run = q.run
        assertEquals(false, q.done(run))
        assertEquals("a" to "one.com", q.next())
        assertEquals(false, q.done(run))
        assertEquals("a" to "two.com", q.next())
        assertEquals(false, q.done(run))
        // The last of the batch saves.
        assertEquals(true, q.done(run))
    }

    @Test
    fun clear() {
        val q = IconQueue()
        q.want("a", "one.com", false)
        q.want("a", "two.com", false)
        val run = q.run
        q.next()
        // A lock or the setting changed: a fetch still running keeps nothing, nothing waits, and every host is asked again.
        q.clear()
        assertNull(q.done(run))
        assertNull(q.next())
        assertTrue(q.want("a", "one.com", false))
        assertEquals("a" to "one.com", q.next())
        assertEquals(true, q.done(q.run))
    }

    @Test
    fun savesEvery16() {
        val q = IconQueue(atOnce = 1)
        repeat(20) { q.want("a", "s$it.com", false) }
        val saves = (0 until 20).map { q.next(); q.done(q.run) }
        assertEquals(listOf(15, 19), saves.indices.filter { saves[it] == true })
    }
}
