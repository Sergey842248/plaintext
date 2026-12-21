package com.borodutch.plaintext

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.plaintext_ffi.ImportPart
import uniffi.plaintext_ffi.ImportStage
import uniffi.plaintext_ffi.ImportStep

/** The Import screen's words and bar, as the Linux app's tests have them (unit tests have no resources: English). */
class ImportTest {
    private fun part(name: String, vault: String?) = ImportPart(name, 1u, 0u, 0uL, vault)

    @Test
    fun summary() {
        val parts = listOf(part("Personal", "p"), part("Work", null), part("work", null), part("Family", "f"), part("Shared", null))
        assertEquals("each new vault once, as the import makes it", listOf("Work", "Shared"), newVaults(parts))
        assertTrue("the default vault, even unnamed here", newVaults(listOf(part("", null), part("personal", null))).isEmpty())
        assertTrue(namedPart(parts[1]) && !namedPart(parts[0]) && !namedPart(part("", null)))
        // ASCII case only, as the core matches names.
        assertTrue(sameName("WORK", "work"))
        assertFalse(sameName("Ärzte", "ärzte"))
        assertEquals("Work, Family and Shared", andList(listOf("Work", "Family", "Shared")))
        assertEquals("Create 2 vaults and import", importButton(2, null))
        assertEquals("Import", importButton(0, null))
        assertEquals("Import into Family", importButton(2, "Family"))
        assertEquals("1252 items, 17 attachments (0 B)", importCounts(1252, 17, 0) { "$it B" })
        assertEquals("1 items → new vault Work", importGoes(parts[1], "Work", ImportTo.NEW) { "" })
        val out = gather(parts) { p -> (if (p.vault == null) p.name else "Personal") to if (p.vault == null) ImportTo.NEW else ImportTo.HAVE }
        assertEquals(listOf("Personal" to 2L, "Work" to 2L, "Shared" to 1L), out.map { it.name to it.items })
        assertEquals("They're in your vaults. It made the vaults Work and Shared. Importing this file again would add them twice: add what's missing by hand, or delete what was imported and import it again.", importStopped(3, listOf("Work", "Shared")))
        assertEquals("Nothing was imported. You can import this file again.", importStopped(0, emptyList()))
    }

    @Test
    fun bar() {
        // The bar only goes forward through the stages, and is full at the end.
        fun step(stage: ImportStage, done: UInt, total: UInt, bytes: ULong, vault: String = "") = ImportStep(stage, done, total, bytes, 100uL, vault)
        val steps = listOf(
            step(ImportStage.VAULTS, 0u, 2u, 0uL),
            step(ImportStage.VAULTS, 2u, 2u, 0uL),
            step(ImportStage.ITEMS, 5u, 10u, 0uL),
            step(ImportStage.ATTACHMENTS, 1u, 3u, 40uL),
            step(ImportStage.ATTACHMENTS, 3u, 3u, 100uL),
            step(ImportStage.SYNC, 1u, 2u, 0uL),
            step(ImportStage.SYNC, 2u, 2u, 0uL),
        )
        val bar = steps.map { importFraction(it, vaults = true, attachments = true) }
        assertEquals(bar.toString(), bar.sorted(), bar)
        assertEquals(0f, bar.first())
        assertEquals(1f, bar.last())
        assertEquals(1f, importFraction(steps.last(), vaults = false, attachments = false))
        assertEquals("Saving items 5 of 10", importStatus(steps[2]) { "" })
        assertEquals("Syncing Work…", importStatus(step(ImportStage.SYNC, 1u, 2u, 0uL, "Work")) { "" })
    }
}
