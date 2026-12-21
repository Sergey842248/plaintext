package com.borodutch.plaintext

import org.junit.Assert.assertEquals
import org.junit.Test
import uniffi.plaintext_ffi.AgentAccess
import uniffi.plaintext_ffi.AgentChanges
import uniffi.plaintext_ffi.AgentContents
import uniffi.plaintext_ffi.AgentEvent
import uniffi.plaintext_ffi.AgentInfo
import uniffi.plaintext_ffi.AgentPolicy
import uniffi.plaintext_ffi.Role

class AgentsTest {
    private fun ev(seq: Int) = AgentEvent(seq.toULong(), 0u, "CI", "", "e$seq")
    private fun agent(name: String, disabled: Boolean, vaults: Int) = AgentInfo(
        name, disabled,
        List(vaults) { AgentAccess("v$it", "V$it", Role.READER, null, AgentPolicy(AgentContents.USE, AgentChanges.NONE, emptyList(), false, false)) },
        null, false, emptyList(), false, emptyList(),
    )

    @Test
    fun loadMoreAfterTheFirstPage() {
        // A reload's first page moved on (40 is new): the older pages keep only what's older than its end, once.
        assertEquals(listOf(40, 30, 20, 10), activity(listOf(ev(40), ev(30), ev(20)), listOf(ev(20), ev(10))).map { it.seq.toInt() })
        assertEquals(listOf(5), activity(emptyList(), listOf(ev(5))).map { it.seq.toInt() })
    }

    @Test
    fun removedAgentsAreGone() {
        // Off with no vault left is what Remove agent leaves; off with vaults still shows, to finish removing it.
        val l = listOf(agent("on", false, 0), agent("off", true, 1), agent("removed", true, 0))
        assertEquals(listOf("on", "off"), listed(l).map { it.name })
    }
}
