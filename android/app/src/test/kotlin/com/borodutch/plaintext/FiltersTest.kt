package com.borodutch.plaintext

import org.junit.Assert.assertEquals
import org.junit.Test

class FiltersTest {
    @Test
    fun kindsAndTags() {
        val items = listOf(
            "note" to listOf("work"),
            "login" to listOf("Work", "home"),
            "robot" to emptyList(),
            "login" to listOf("work"),
        )
        val (kinds, tags) = Model.kindsAndTags(items, listOf("login", "password", "note"))
        // The core's order, a kind it doesn't list last.
        assertEquals(listOf("login" to 2, "note" to 1, "robot" to 1), kinds)
        // By name whatever the case, each spelling its own tag.
        assertEquals(listOf("home" to 1, "Work" to 1, "work" to 2), tags)
    }
}
