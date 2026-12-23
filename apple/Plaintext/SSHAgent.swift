#if os(macOS)
import AppKit
import SwiftUI

/// The SSH agent (DESIGN "The SSH agent"): `ssh`, `git` and other programs of this user get signatures from the vaults'
/// SSH keys over a socket. Which keys there are, when to ask and every signature are the shared Rust's
/// (ffi/src/ssh_agent.rs), on threads of its own; here are its settings, the unlock and the questions it brings up.
@MainActor
final class SSHAgent: ObservableObject {
    static let shared = SSHAgent()

    struct Settings: Codable, Equatable {
        var on = false
        /// "once", "never", or "" for every time.
        var approval = ""
        /// The keys turned off, by fingerprint.
        var off: [String] = []
        /// What makes the two above count (`SshSettings.sig`).
        var sig = ""

        var signed: SshSettings { SshSettings(approval: SSHAgent.approval(approval), off: off, sig: sig) }
    }

    @Published private(set) var settings: Settings
    /// Why it isn't answering though it's on.
    @Published private(set) var problem: String?
    private weak var model: AppModel?
    private var agent: SshAgent?
    private let prompts = Prompts()
    /// The app to go back to, and whether Plaintext had no window up, when a request brought it to the front.
    private var before: (app: NSRunningApplication, hidden: Bool)?

    private init() {
        settings = UserDefaults.standard.data(forKey: Prefs.sshAgent).flatMap { try? JSONDecoder().decode(Settings.self, from: $0) } ?? Settings()
    }

    nonisolated static func approval(_ s: String) -> SshApproval { s == "once" ? .once : s == "never" ? .never : .always }

    /// Next to the bridge's (`Bridge.socketPath`), for the same reasons, and as short: a socket's path takes 103 bytes. Debug builds only listen where
    /// `PLAINTEXT_SSH_SOCKET` says.
    static func socketPath() -> String? {
        #if DEBUG
        return ProcessInfo.processInfo.environment["PLAINTEXT_SSH_SOCKET"].flatMap { $0.hasPrefix("/") ? $0 : nil }
        #else
        return FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: Bridge.group)?.appendingPathComponent("ssh.sock").path
        #endif
    }

    /// At the app's start.
    func start(_ model: AppModel) {
        self.model = model
        apply()
    }

    /// Listening or not, with these keys and this approval, as the settings have it.
    private func apply() {
        problem = nil
        guard settings.on, let model else {
            agent?.stop()
            agent = nil
            return
        }
        if let agent { return agent.setSettings(settings: settings.signed) }
        guard let path = SSHAgent.socketPath() else { return }
        let a = SshAgent(app: model.core, settings: settings.signed, prompts: prompts)
        do {
            try a.listen(path: path)
            agent = a
        } catch {
            problem = t("The SSH agent couldn't start: {why}", ["why": errorText(error)])
        }
    }

    private func save(_ s: Settings) {
        settings = s
        UserDefaults.standard.set(try? JSONEncoder().encode(s), forKey: Prefs.sshAgent)
    }

    func turn(on: Bool) {
        // Either way back to asking every time: a "never" kept while it's off is one another program could turn on.
        save(Settings(on: on, off: settings.off))
        apply()
    }

    /// A change to what's signed: when to ask, or which keys.
    func choose(_ change: (inout Settings) -> Void) {
        // Kept at once, so two quick changes don't lose one.
        var next = settings
        change(&next)
        save(next)
        // In force at once: until it's signed below, it asks every time.
        apply()
        guard let model else { return }
        Task { [next] in
            let approval = SSHAgent.approval(next.approval)
            // Locked meanwhile, or changed again (which signs its own).
            guard let signed = try? await model.call({ try $0.sshSettings(approval: approval, off: next.off) }), settings.approval == next.approval, settings.off == next.off else { return }
            var s = settings
            (s.off, s.sig) = (signed.off, signed.sig)
            save(s)
            apply()
        }
    }

    /// The last account left this Mac.
    func reset() {
        UserDefaults.standard.removeObject(forKey: Prefs.sshAgent)
        settings = Settings()
        apply()
    }

    // MARK: Asking

    fileprivate func unlock() async -> Bool {
        let bridge = Bridge.shared
        if bridge.appUnlocked { return true }
        // Signed out of every account: nothing to unlock, and nothing to offer.
        if model?.known.isEmpty != false { return false }
        if before == nil, let app = NSWorkspace.shared.frontmostApplication, app != .current {
            before = (app, !NSApp.windows.contains { $0.canBecomeMain && $0.isVisible })
        }
        guard (try? await bridge.waitUnlocked()) != nil else {
            // The person may still be at it: the window stays.
            before = nil
            return false
        }
        // The signature it was unlocked for asks next, and "Immediately" locks Plaintext as it leaves.
        leave(after: 1.5)
        return true
    }

    fileprivate func allow(_ ask: SshAsk) async -> Bool {
        let bridge = Bridge.shared
        guard bridge.appUnlocked else { return false }
        let ok = (try? await bridge.allowed(SSHAgent.reason(ask), gen: bridge.lockGen, front: false)) != nil
        // Once it's signed.
        leave(after: 0.5)
        return ok
    }

    /// Back to the app the person was in, unless Plaintext asks something else by then.
    private func leave(after seconds: Double) {
        Task {
            try? await Task.sleep(for: .seconds(seconds))
            guard !Bridge.shared.asking else { return }
            if let (app, hidden) = before, NSApp.isActive {
                if hidden { NSApp.hide(nil) }
                NSApp.yieldActivation(to: app)
                app.activate()
            }
            before = nil
            Bridge.shared.lockIfLeft()
        }
    }

    /// Follows the system's "Plaintext is trying to".
    static func reason(_ a: SshAsk) -> String {
        let vars = ["program": a.program.isEmpty ? t("a program on this computer") : a.program, "key": a.key, "user": a.user ?? ""]
        if a.forwarded {
            return a.user != nil ? t("let a server you're connected to, through agent forwarding, sign in as {user} with your SSH key “{key}”", vars)
                : t("let a server you're connected to, through agent forwarding, use your SSH key “{key}”", vars)
        }
        if a.user != nil { return t("let {program} sign in as {user} with your SSH key “{key}”", vars) }
        if a.namespace == "git" { return t("let {program} sign a Git commit or tag with your SSH key “{key}”", vars) }
        return t("let {program} use your SSH key “{key}”", vars)
    }

    /// The agent's side of the app, on its own threads: each question goes to the main thread, and waits.
    private final class Prompts: SshPrompts, @unchecked Sendable {
        private final class Answer: @unchecked Sendable { var ok = false }

        func unlock() -> Bool { wait { await SSHAgent.shared.unlock() } }
        func allow(ask: SshAsk) -> Bool { wait { await SSHAgent.shared.allow(ask) } }

        private func wait(_ ask: @escaping @MainActor @Sendable () async -> Bool) -> Bool {
            let (done, answer) = (DispatchSemaphore(value: 0), Answer())
            Task { @MainActor in
                answer.ok = await ask()
                done.signal()
            }
            done.wait()
            return answer.ok
        }
    }
}

/// Settings → SSH agent: on or off, when it asks, the keys, and how to point ssh at it.
struct SSHAgentSection: View {
    @EnvironmentObject private var model: AppModel
    @ObservedObject private var agent = SSHAgent.shared
    @State private var keys: [SshKeyInfo] = []

    var body: some View {
        Section {
            Toggle("Use Plaintext as the SSH agent", isOn: Binding(get: { agent.settings.on }, set: { agent.turn(on: $0) }))
            if let problem = agent.problem { Text(problem).font(.caption).foregroundStyle(.red) }
            if agent.settings.on {
                Picker(selection: Binding(get: { agent.settings.approval }, set: { a in agent.choose { $0.approval = a } })) {
                    Text("Every time").tag("")
                    Text("Once per key, until Plaintext locks").tag("once")
                    Text("Never ask").tag("never")
                } label: {
                    Text("Ask before a key is used")
                    Text("What a server you're connected to asks for, through agent forwarding, always asks.")
                }
                DisclosureGroup {
                    ForEach(keys, id: \.id, content: row)
                } label: {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Keys")
                        Text(count).font(.caption).foregroundStyle(Palette.muted)
                    }
                }
                DisclosureGroup("Set up ssh and git") {
                    line(t("In ~/.ssh/config, for ssh and git:"), "Host *\n    IdentityAgent \"\(path(home: "~"))\"")
                    line(t("In ~/.bashrc or ~/.zshrc, for signing Git commits and other programs:"), "export SSH_AUTH_SOCK=\"\(path(home: "$HOME"))\"")
                }
            }
        } header: {
            Text("SSH agent")
        } footer: {
            Text("ssh, git and other programs can sign in with the SSH keys in your vaults. The private keys never leave Plaintext.")
        }
        .task(id: agent.settings.on) {
            if agent.settings.on { keys = (try? await model.call { $0.sshKeys() }) ?? [] }
        }
    }

    private var count: String {
        let usable = keys.filter { $0.problem == nil }
        let on = usable.filter { !agent.settings.off.contains($0.fingerprint) }.count
        if usable.isEmpty { return t("No SSH keys yet. Save one in an SSH Key item.") }
        return on > 5 ? t("Servers often stop after about 6 keys. Turn off the ones you don't use on this computer.") : t("{on} of {all} on", ["on": on, "all": usable.count])
    }

    private func row(_ k: SshKeyInfo) -> some View {
        HStack {
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: k.title).foregroundStyle(Palette.fg)
                Text(verbatim: k.problem.map { t($0) } ?? "\(k.algorithm)\n\(k.fingerprint)").font(.caption).foregroundStyle(Palette.muted)
            }
            Spacer()
            if k.problem == nil {
                Button { model.copy(k.publicKey, what: t("Public key")) } label: { Image(systemName: "doc.on.doc") }
                    .buttonStyle(.borderless).help(t("Copy public key")).accessibilityLabel(t("Copy public key"))
                Toggle(isOn: Binding(get: { !agent.settings.off.contains(k.fingerprint) }, set: { on in agent.choose { s in
                    s.off.removeAll { $0 == k.fingerprint }
                    if !on { s.off.append(k.fingerprint) }
                } })) { Text(verbatim: k.title) }.labelsHidden()
            }
        }
    }

    /// The socket's path as a config file takes it.
    private func path(home: String) -> String {
        let path = SSHAgent.socketPath() ?? ""
        guard let real = Manifests.realHome()?.path, path.hasPrefix(real + "/") else { return path }
        return home + path.dropFirst(real.count)
    }

    /// What to put in a file, with a button that copies it.
    private func line(_ what: String, _ text: String) -> some View {
        HStack {
            VStack(alignment: .leading, spacing: 4) {
                Text(what).foregroundStyle(Palette.fg)
                Text(verbatim: text).font(.caption.monospaced()).textSelection(.enabled)
            }
            Spacer()
            Button { model.copy(text, what: t("Text")) } label: { Image(systemName: "doc.on.doc") }
                .buttonStyle(.borderless).help(t("Copy")).accessibilityLabel(t("Copy"))
        }
    }
}
#endif
