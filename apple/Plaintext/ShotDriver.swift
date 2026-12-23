#if DEBUG && os(macOS)
import AppKit
import SwiftUI

/// Mac screenshots for design review (Debug builds only). Agents on the shared
/// Mac can't show windows or record the screen, so this draws each screen
/// off-screen into PNGs in the app's container (tmp/shots):
/// PT_SHOTS=1, PT_LOGIN="server<TAB>secret key<TAB>password" for the account to
/// show, PT_INVITE2 for a throwaway signup that reaches the Emergency Kit.
@MainActor
enum ShotDriver {
    static var dir: URL { FileManager.default.temporaryDirectory.appendingPathComponent("shots", isDirectory: true) }
    static let size = NSSize(width: 1180, height: 740)
    static let sheet = NSSize(width: 560, height: 640)

    static func start() {
        guard ProcessInfo.processInfo.environment["PT_SHOTS"] != nil else { return }
        Task { @MainActor in
            await run(AppModel())
            exit(0)
        }
    }

    /// PT_SIGNIN="server<TAB>secret key<TAB>password": the app signs in to that account at
    /// launch, sizes its window for the Mac App Store (1440×900) and steps through the screens
    /// of its screenshots, logging "PT_SIGNIN <screen>" when each is ready to capture (apple/TESTING.md).
    static func signIn(_ model: AppModel) async {
        let login = (ProcessInfo.processInfo.environment["PT_SIGNIN"] ?? "").components(separatedBy: "\t")
        guard login.count == 3 else { return }
        guard model.known.isEmpty else { return NSLog("PT_SIGNIN failed: the app already knows an account") }
        UserDefaults.standard.set(false, forKey: Prefs.biometrics)
        UserDefaults.standard.set(false, forKey: Prefs.hideOnShare)
        do {
            let r = try await model.call { try $0.login(server: login[0], secretKey: login[1], password: login[2]) }
            model.added(r.account, unlock: r.unlock, secretKey: login[1])
        } catch {
            return NSLog("PT_SIGNIN failed: %@", errorText(error))
        }
        // The store's shots show no Getting started card.
        UserDefaults.standard.set(true, forKey: DesktopPrefs.setupImported)
        UserDefaults.standard.set(true, forKey: DesktopPrefs.setupBrowserDismissed)
        await model.syncAll()
        if let window = NSApp.windows.first(where: { $0.isVisible }) {
            window.setFrame(NSRect(x: 120, y: 120, width: 1440, height: 900), display: true)
            window.orderFrontRegardless()
        }
        NSApp.activate()
        NoCapture.apply()
        if ProcessInfo.processInfo.environment["PT_TIME"] != nil { return await perf(model) }
        var screens: [(String, Nav)] = [("items", .all)]
        let family = ProcessInfo.processInfo.environment["PT_SIGNIN_VAULT"] ?? "Family" // its name in the shots' language
        if let v = model.vaults.first(where: { $0.name == family }) { screens.append(("shared-vault", .vault(account: v.accountId, id: v.id))) }
        screens.append(("watchtower", .watchtower))
        for (name, nav) in screens {
            model.nav = nav
            model.selection = model.items.first { $0.hasTotp }?.key ?? model.items.first?.key
            try? await Task.sleep(for: .seconds(3))
            NSLog("PT_SIGNIN %@", name)
            try? await Task.sleep(for: .seconds(5))
        }
        // PT_QUICK="query": Quick Access over the app in front, searching for that (apple/TESTING.md).
        if let q = ProcessInfo.processInfo.environment["PT_QUICK"], let quick = QuickAccess.shared {
            quick.show()
            quick.query = q
            try? await Task.sleep(for: .seconds(1))
            NSLog("PT_SIGNIN quick")
            try? await Task.sleep(for: .seconds(4))
            model.lock()
            quick.show()
            try? await Task.sleep(for: .seconds(1))
            NSLog("PT_SIGNIN quick-locked")
            try? await Task.sleep(for: .seconds(4))
        }
        NSLog("PT_SIGNIN done")
    }

    /// PT_TIME="router,willow ri" with the PT_SIGNIN sign-in: each search typed a letter at a time and taken back, then
    /// reloads and items opened, logging the worst main-thread stall (a 2 ms ping) and the main thread's CPU time for
    /// each, ~300 ms apart (apple/TESTING.md "Timings").
    static func perf(_ model: AppModel) async {
        // As if a person were typing in the window in front: no App Nap, no slow cores for a window behind others.
        let activity = ProcessInfo.processInfo.beginActivity(options: [.userInitiated, .latencyCritical], reason: "PT_TIME")
        defer { ProcessInfo.processInfo.endActivity(activity) }
        try? await Task.sleep(for: .seconds(3))
        NSLog("PT_TIME items %d", model.items.count)
        final class Probe: @unchecked Sendable { var worst = 0.0; let lock = NSLock() }
        let probe = Probe()
        let timer = DispatchSource.makeTimerSource(queue: .global())
        timer.schedule(deadline: .now(), repeating: .milliseconds(2))
        timer.setEventHandler {
            let sent = CFAbsoluteTimeGetCurrent()
            DispatchQueue.main.async { let d = CFAbsoluteTimeGetCurrent() - sent; probe.lock.withLock { probe.worst = max(probe.worst, d) } }
        }
        timer.resume()
        defer { timer.cancel() }
        let main = mach_thread_self()
        func cpu() -> Double {
            var info = thread_basic_info()
            var n = mach_msg_type_number_t(MemoryLayout<thread_basic_info>.size / MemoryLayout<integer_t>.size)
            _ = withUnsafeMutablePointer(to: &info) { $0.withMemoryRebound(to: integer_t.self, capacity: Int(n)) { thread_info(main, thread_flavor_t(THREAD_BASIC_INFO), $0, &n) } }
            return Double(info.user_time.seconds + info.system_time.seconds) * 1000 + Double(info.user_time.microseconds + info.system_time.microseconds) / 1000
        }
        /// (stall, CPU) in ms, for `f` and what the window does after it.
        func measure(_ f: () -> Void) async -> (Int, Int) {
            probe.lock.withLock { probe.worst = 0 }
            let c0 = cpu()
            f()
            try? await Task.sleep(for: .milliseconds(300))
            return (probe.lock.withLock { Int(probe.worst * 1000) }, Int(cpu() - c0))
        }
        func log(_ name: String, _ r: [(Int, Int)]) {
            let s = r.map(\.0).sorted(), c = r.map(\.1).sorted()
            NSLog("PT_TIME %@: stall median %d max %d, over 30 ms %d of %d; cpu median %d max %d", name, s[s.count / 2], s.last ?? 0, s.filter { $0 > 30 }.count, s.count, c[c.count / 2], c.last ?? 0)
        }
        let searches = (ProcessInfo.processInfo.environment["PT_TIME"] ?? "").split(separator: ",").map(String.init)
        for word in searches.isEmpty ? ["a"] : searches {
            let typed = (1...word.count).map { String(word.prefix($0)) }
            var all: [(Int, Int)] = []
            for round in 0..<3 {
                var line: [String] = []
                for q in typed + typed.reversed().dropFirst() + [""] {
                    let r = await measure { model.query = q }
                    all.append(r)
                    line.append("\(q.isEmpty ? "∅" : q) \(model.items.count): \(r.0)/\(r.1)")
                }
                if round == 0 { NSLog("PT_TIME %@", line.joined(separator: ", ")) }
            }
            log("search \(word)", all)
        }
        var reloads: [(Int, Int)] = []
        for _ in 0..<4 { reloads.append(await measure { model.reload() }) }
        log("reload", reloads)
        var opens: [(Int, Int)] = []
        for k in model.items.prefix(8).map(\.key) { opens.append(await measure { model.selection = k }) }
        log("open an item", opens)
        NSLog("PT_TIME done")
    }

    static func run(_ model: AppModel) async {
        Self.model = model
        let env = ProcessInfo.processInfo.environment
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        UserDefaults.standard.set(false, forKey: Prefs.biometrics)
        let login = (env["PT_LOGIN"] ?? "").components(separatedBy: "\t")
        guard login.count == 3 else { return }
        let (server, sk, password) = (login[0], login[1], login[2])

        // First run, with a throwaway account for the Emergency Kit.
        let flow = Flow()
        flow.custom = server
        flow.server = server
        flow.info = try? serverInfo(server: server)
        flow.username = "carol"
        flow.password = "a long and lovely password"
        flow.invite = env["PT_INVITE2"] ?? ""
        flow.signup = try? model.core.signup(server: server, username: "carol", password: flow.password, invite: flow.invite)
        let first: [(String, [Flow.Step])] = [("welcome", []), ("server", [.server]), ("create-account", [.server, .create]), ("emergency-kit", [.server, .create, .kit]), ("biometrics", [.server, .create, .kit, .biometrics])]
        for (name, path) in first {
            flow.path = path
            await snap(name, size) { Onboarding(flow: flow) }
        }
        await snap("sign-in", sheet) { Onboarding(adding: true, signIn: true) }
        for scope in [GenScope.account, .item] { UserDefaults.standard.removeObject(forKey: "gen.\(scope.rawValue)") }
        await snap("generator-words", sheet) { GeneratorSheet(scope: .account) { _ in } }
        await snap("generator-characters", sheet) { GeneratorSheet(scope: .item) { _ in } }
        await snap("generator-username", sheet) { UsernameSheet(site: "") { _ in } }
        if let c = flow.signup { model.core.signOut(account: c.account.id, server: server, stored: nil, replaced: []) }

        // bob, signed in, with what alice shared.
        do {
            let r = try await model.call { try $0.login(server: server, secretKey: sk, password: password) }
            model.added(r.account, unlock: r.unlock, secretKey: sk)
        } catch {
            NSLog("PT_SHOTS login failed: %@", errorText(error))
            return
        }
        await model.syncAll()
        model.nav = .all
        model.selection = model.items.first { $0.hasTotp }?.key ?? model.items.first?.key
        await snap("home", size) { home }
        if let v = model.vaults.first(where: { $0.name == "Family" }) ?? model.vaults.first {
            model.nav = .vault(account: v.accountId, id: v.id)
            model.selection = model.items.first?.key
            await snap("shared-vault", size) { home }
        }
        model.nav = .all
        if let s = model.items.first(where: { $0.hasTotp }) ?? model.items.first {
            model.edit(s.ref)
            if let req = model.editor { await snap("edit-item", sheet) { ItemEditor(request: req) } }
        }
        model.newItem()
        if let req = model.editor { await snap("kind-picker", sheet) { ItemEditor(request: req) } }
        model.editor = nil
        for (nav, name) in [(Nav.watchtower, "watchtower"), (.inbox, "inbox"), (.vaults, "vaults"), (.agents, "agents")] {
            model.nav = nav
            await snap(name, size) { home }
        }
        await snap("settings", sheet) { NavigationStack { SettingsView() } }
        if let k = model.known.first {
            await snap("account", sheet) { NavigationStack { AccountSettings(known: k) } }
            await snap("share-links", sheet) { NavigationStack { LinksView(account: k.id) } }
            await snap("change-password", sheet) { ChangePassword(known: k) }
            await snap("delete-account", sheet) { DeleteAccount(known: k) }
        }
        model.lock()
        await snap("unlock", size) { UnlockView() }
        NSLog("PT_SHOTS done: %@", dir.path)
    }

    /// The three columns. AppKit doesn't draw the sidebar column off-screen, so
    /// it's drawn beside the other two.
    private static var home: some View {
        HStack(spacing: 0) {
            NavigationStack { Sidebar() }.frame(width: 230)
            Divider()
            SplitHome(columns: .doubleColumn)
        }
    }

    /// Draw `view` with the app's model in light and dark.
    private static func snap<V: View>(_ name: String, _ size: NSSize, @ViewBuilder _ view: () -> V) async {
        for (theme, look) in [("light", NSAppearance.Name.aqua), ("dark", .darkAqua)] {
            let appearance = NSAppearance(named: look)!
            let host = NSHostingView(rootView: view().environmentObject(model!).tint(Palette.accent).frame(width: size.width, height: size.height).background(Palette.bg))
            host.appearance = appearance
            let window = NSWindow(contentRect: NSRect(origin: .zero, size: size), styleMask: [.titled, .fullSizeContentView], backing: .buffered, defer: true)
            window.appearance = appearance
            window.contentView = host
            host.frame = NSRect(origin: .zero, size: size)
            try? await Task.sleep(for: .seconds(2.5))
            host.layoutSubtreeIfNeeded()
            appearance.performAsCurrentDrawingAppearance {
                guard let rep = host.bitmapImageRepForCachingDisplay(in: host.bounds) else { return }
                host.cacheDisplay(in: host.bounds, to: rep)
                try? rep.representation(using: .png, properties: [:])?.write(to: dir.appendingPathComponent("\(name)-mac-\(theme).png"))
            }
            window.contentView = nil
        }
    }

    private static var model: AppModel?
}
#endif
