import ImageIO
import SwiftUI

/// The website icons fetched since the last unlock, by host (nil: the site had none), for `SiteTile`. The shared Rust
/// (`fetch_site_icon`) does the asking, the decoding and the sealed copy on disk (DESIGN.md "Website icons"); only the
/// small PNG it made is decoded here, never the site's own bytes. As linux/src/icons.rs and Android's Icons.kt: each
/// host once since the last `clear`, four at a time, the open item's first, then the list's rows as they're drawn.
@MainActor
final class SiteIcons: ObservableObject {
    @Published private(set) var icons: [String: CGImage?] = [:]
    /// Moved by `clear`, so the tiles on screen ask again and a fetch begun before keeps nothing.
    @Published private(set) var generation = 0
    private let core: PlaintextApp
    private var asked = Set<String>()
    private var waiting: [(account: String, host: String)] = []
    private var running = 0
    /// Fetched since the last save.
    private var unsaved = 0
    /// Each fetch blocks for up to a few seconds: off Swift's shared threads, so syncs and opening items don't wait.
    private static let work = DispatchQueue(label: "com.borodutch.plaintext.site-icons", attributes: .concurrent)

    /// Nothing is asked while the app is locked (a tile still on screen would cache "no icon" for a closed account).
    var locked: () -> Bool = { true }

    init(core: PlaintextApp) { self.core = core }

    /// Forget every icon and stop asking: a lock, or the setting changed.
    func clear() {
        generation += 1
        asked = []
        waiting = []
        running = 0
        unsaved = 0
        icons = [:]
    }

    /// `first`: the item open in full, asked before the list's rows.
    func want(account: String, host: String, first: Bool) {
        guard !locked(), !host.isEmpty, UserDefaults.standard.bool(forKey: Prefs.siteIcons) else { return }
        if asked.insert(host).inserted {
            if first { waiting.insert((account, host), at: 0) } else { waiting.append((account, host)) }
            let gen = generation
            Task {
                // The copy kept here, however old, while the site is asked again (when it's due).
                let kept = await run { $0.siteIcon(account: account, host: host) }.flatMap(Self.image)
                // Not over what the site sent meanwhile.
                if gen == generation, let kept, icons.index(forKey: host) == nil { icons[host] = kept }
            }
        } else if first, let i = waiting.firstIndex(where: { $0.host == host }), i > 0 {
            // Still waiting behind the list's rows: the open item goes first.
            waiting.insert(waiting.remove(at: i), at: 0)
        }
        pump()
    }

    private func pump() {
        while running < 4, !waiting.isEmpty {
            let (account, host) = waiting.removeFirst()
            running += 1
            let gen = generation
            Task {
                let icon = await run { $0.fetchSiteIcon(account: account, host: host) }.flatMap(Self.image)
                guard gen == generation else { return }
                running -= 1
                unsaved += 1
                if let icon { icons[host] = icon } else if icons.index(forKey: host) == nil { icons[host] = .some(nil) }
                // Every 16, so an app quit before a long list is done loses little, and once nothing is left.
                let save = (running == 0 && waiting.isEmpty) || unsaved >= 16
                if save { unsaved = 0 }
                pump()
                if save { await run { $0.saveSiteIcons() } }
            }
        }
    }

    private func run<T>(_ f: @escaping (PlaintextApp) -> T) async -> T {
        let core = self.core
        return await withCheckedContinuation { c in Self.work.async { c.resume(returning: f(core)) } }
    }

    private static func image(_ png: Data) -> CGImage? {
        CGImageSourceCreateWithData(png as CFData, nil).flatMap { CGImageSourceCreateImageAtIndex($0, 0, nil) }
    }
}

/// `ItemTile` with the website's own icon: asked for `host` (an `ItemSummary.iconHost`, or "" for an item in a
/// stranger's vault) while Settings' *Website icons* is on and the item has no built-in logo.
struct SiteTile: View {
    @ObservedObject var icons: SiteIcons
    let title: String
    let brand: String
    var account = ""
    var host = ""
    var size: CGFloat = 40
    var first = false
    @AppStorage(Prefs.siteIcons) private var on = true
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let ask = on && !host.isEmpty && Brands.tile(brand, dark: scheme == .dark) == nil
        ItemTile(title: title, brand: brand, site: ask ? icons.icons[host] ?? nil : nil, size: size)
            .task(id: ask ? "\(account) \(host) \(icons.generation)" : "") {
                if ask { icons.want(account: account, host: host, first: first) }
            }
    }
}
