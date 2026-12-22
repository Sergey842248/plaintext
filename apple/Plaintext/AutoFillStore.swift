import AuthenticationServices
import os

/// Keeps the system's AutoFill suggestions (the QuickType bar, the passkey sheet)
/// in step with the unlocked vaults. It holds sites, usernames, item titles and
/// passkey ids only, never a password, key or one-time code: those come from the
/// extension after Face ID / Touch ID.
@MainActor
enum AutoFillStore {
    private static let log = Logger(subsystem: "com.borodutch.plaintext", category: "autofill")
    /// What the store holds, once it took it.
    private static var saved: [AutofillIdentity]?
    /// The last list asked for (`[]` for a clear), so a repeat isn't sent but a change always is.
    private static var wanted: [AutofillIdentity]?
    /// The last change sent: each waits for the one before, so an older list never lands last.
    private static var last: Task<Void, Never>?

    private static func then(_ work: @escaping @MainActor () async -> Void) {
        let before = last
        last = Task { await before?.value; await work() }
    }

    /// `again`: write it even if unchanged (turning AutoFill off empties the store).
    static func update(_ ids: [AutofillIdentity], again: Bool = false) {
        guard again || ids != (wanted ?? saved) else { return }
        wanted = ids
        then {
            // Off until Plaintext is turned on in the system's AutoFill settings.
            guard await isOn() else {
                // Turning it back on starts with an empty list: write it all then.
                saved = nil
                if wanted == ids { wanted = nil }
                return log.info("AutoFill is off")
            }
            do {
                try await replace(ids)
                saved = ids
                log.info("AutoFill suggestions: \(ids.count)")
            } catch {
                // What the store holds now is unknown: the next update writes again.
                saved = nil
                if wanted == ids { wanted = nil }
                log.error("AutoFill suggestions not saved: \(error.localizedDescription)")
            }
        }
    }

    private static func replace(_ ids: [AutofillIdentity]) async throws {
        func password(_ i: AutofillIdentity) -> ASPasswordCredentialIdentity {
            ASPasswordCredentialIdentity(serviceIdentifier: ASCredentialServiceIdentifier(identifier: i.host, type: .domain), user: i.user, recordIdentifier: record(i))
        }
        // iOS 16 takes passwords from apps, no passkeys.
        guard #available(iOS 17, *) else {
            return try await ASCredentialIdentityStore.shared.replaceCredentialIdentities(with: ids.filter { !$0.oneTimeCode && $0.credentialId.isEmpty }.map(password))
        }
        try await ASCredentialIdentityStore.shared.replaceCredentialIdentities(ids.compactMap { i -> ASCredentialIdentity? in
            if i.oneTimeCode {
                // The system fills one-time codes from iOS 18 and macOS 15.
                guard #available(iOS 18, macOS 15, *) else { return nil }
                return ASOneTimeCodeCredentialIdentity(serviceIdentifier: ASCredentialServiceIdentifier(identifier: i.host, type: .domain), label: i.user, recordIdentifier: record(i))
            }
            if i.credentialId.isEmpty { return password(i) }
            return ASPasskeyCredentialIdentity(relyingPartyIdentifier: i.host, userName: i.user, credentialID: i.credentialId, userHandle: i.userHandle, recordIdentifier: record(i))
        })
    }

    private static func record(_ i: AutofillIdentity) -> String { "\(i.accountId)/\(i.vaultId)/\(i.itemId)" }

    static func isOn() async -> Bool { await ASCredentialIdentityStore.shared.state().isEnabled }

    /// Ask the system to turn Plaintext on (iOS 18, macOS 15), or open its settings.
    static func turnOn() async {
        if #available(iOS 18, macOS 15, *) {
            _ = await ASSettingsHelper.requestToTurnOnCredentialProviderExtension()
        } else if #available(iOS 17, *) { // iOS 16 can't open them from an app: Settings says where they are
            try? await ASSettingsHelper.openCredentialProviderAppSettings()
        }
    }

    /// An account left the device: every suggestion goes until the list can be replaced.
    static func clear() {
        saved = nil
        wanted = []
        then {
            // Again here: a list queued before this one may have set it meanwhile.
            saved = nil
            do {
                try await ASCredentialIdentityStore.shared.removeAllCredentialIdentities()
            } catch {
                // Tried again by the next update, even an empty one.
                if wanted == [] { wanted = nil }
                log.error("AutoFill suggestions not cleared: \(error.localizedDescription)")
            }
        }
    }
}
