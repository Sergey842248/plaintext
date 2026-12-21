import XCTest
@testable import Plaintext

/// The Import sheet's words and bar (Import.swift), as the Android and Linux apps' tests have them.
final class ImportTests: XCTestCase {
    private func part(_ name: String, _ vault: String?) -> ImportPart { ImportPart(name: name, items: 1, attachments: 0, bytes: 0, vault: vault) }

    func testSummary() throws {
        let parts = [part("Personal", "p"), part("Work", nil), part("work", nil), part("Family", "f"), part("Shared", nil)]
        XCTAssertEqual(newVaults(parts), ["Work", "Shared"], "each new vault once, as the import makes it")
        XCTAssertTrue(newVaults([part("", nil), part("personal", nil)]).isEmpty, "the default vault, even unnamed here")
        XCTAssertTrue(namedPart(parts[1]) && !namedPart(parts[0]) && !namedPart(part("", nil)))
        // ASCII case only, as the core matches names.
        XCTAssertTrue(sameName("WORK", "work"))
        XCTAssertFalse(sameName("Ärzte", "ärzte"))
        XCTAssertFalse(sameName("a1", "A!"))
        let out = gather(parts) { p in p.vault == nil ? (p.name, .new) : ("Personal", .have) }
        XCTAssertEqual(out.map(\.name), ["Personal", "Work", "Shared"])
        XCTAssertEqual(out.map(\.items), [2, 2, 1])
        try XCTSkipUnless(appLanguage == "en", "the English strings, on a Mac set to English")
        XCTAssertEqual(andList(["Work", "Family", "Shared"]), "Work, Family and Shared")
        XCTAssertEqual(importButton(2, into: nil), "Create 2 vaults and import")
        XCTAssertEqual(importButton(0, into: nil), "Import")
        XCTAssertEqual(importButton(2, into: "Family"), "Import into Family")
        XCTAssertEqual(importGoes(parts[1], name: "Work", to: .new), "1 item → new vault Work")
        XCTAssertEqual(importStopped(3, made: ["Work", "Shared"]), "They're in your vaults. It made the vaults Work and Shared. Importing this file again would add them twice: add what's missing by hand, or delete what was imported and import it again.")
        XCTAssertEqual(importStopped(0, made: []), "Nothing was imported. You can import this file again.")
    }

    func testBar() throws {
        // The bar only goes forward through the stages, and is full at the end.
        func step(_ stage: ImportStage, _ done: UInt32, _ total: UInt32, _ bytes: UInt64, _ vault: String = "") -> ImportStep {
            ImportStep(stage: stage, done: done, total: total, bytes: bytes, bytesTotal: 100, vault: vault)
        }
        let steps = [step(.vaults, 0, 2, 0), step(.vaults, 2, 2, 0), step(.items, 5, 10, 0), step(.attachments, 1, 3, 40), step(.attachments, 3, 3, 100), step(.sync, 1, 2, 0), step(.sync, 2, 2, 0)]
        let bar = steps.map { importFraction($0, vaults: true, attachments: true) }
        XCTAssertEqual(bar, bar.sorted())
        XCTAssertEqual(bar.first, 0)
        XCTAssertEqual(bar.last, 1)
        XCTAssertEqual(importFraction(steps.last!, vaults: false, attachments: false), 1)
        // The listener stops the import once asked, and keeps the latest step.
        let watch = ImportWatch()
        XCTAssertTrue(watch.progress(step: steps[2]))
        watch.stop()
        XCTAssertFalse(watch.progress(step: steps[3]))
        XCTAssertEqual(watch.step, steps[3])
        try XCTSkipUnless(appLanguage == "en", "the English strings, on a Mac set to English")
        XCTAssertEqual(importStatus(steps[2]), "Saving items 5 of 10")
        XCTAssertEqual(importStatus(step(.sync, 1, 2, 0, "Work")), "Syncing Work…")
    }
}
