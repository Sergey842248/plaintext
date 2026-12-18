import Foundation

extension PlaintextError {
    /// The sentence to show (written in Rust, so every app says the same).
    var message: String {
        switch self {
        case .Network(let m), .SignedOut(let m), .WrongPassword(let m), .BadSecretKey(let m), .BadInvite(let m), .BadUsername(let m),
             .KeyChanged(let m), .Rollback(let m), .ManifestMismatch(let m), .ReadOnly(let m), .Server(let m), .NotFound(let m),
             .Invalid(let m), .Locked(let m), .KeyNeeded(let m):
            return m
        }
    }
}

/// The error's sentence in the app's language: the core's are looked up, so one with a value in it stays English.
func errorText(_ e: Error) -> String {
    (e as? PlaintextError).map { t($0.message) } ?? e.localizedDescription
}
