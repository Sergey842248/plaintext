import SwiftUI

struct HomeView: View {
    @EnvironmentObject var model: AppModel
    @Environment(\.horizontalSizeClass) private var width
    @Environment(\.verticalSizeClass) private var height
    // Above the switch, so a fold keeps them; a launch or an unlock starts on Items as ever.
    @State private var tab = PhoneTab.items
    @State private var watchPath: [ItemRef] = []

    /// Sidebar and columns wherever the window is regular both ways (iPad, iPhone Duo's inner display, the Mac),
    /// tabs otherwise: size classes, never the device, so folding a Duo or resizing an iPad window switches live.
    /// A phone turned sideways (regular width on the big ones, compact height) keeps its tabs.
    private var split: Bool { width != .compact && height != .compact }

    var body: some View {
        Group {
            if split {
                SplitHome()
            } else {
                PhoneHome(tab: $tab, watchPath: $watchPath)
            }
        }
        .environment(\.split, split)
        // Folding or unfolding keeps the place: the sidebar's Watchtower or Inbox is that tab and back, the open item
        // stays open (the phone's Items stack follows model.selection; one opened from Watchtower is selected under All
        // items, as the columns' Watchtower does), and the editor's sheet hangs above the switch.
        .onChange(of: split) { _, split in
            if split {
                switch tab {
                case .watchtower:
                    if let r = watchPath.last { model.nav = .all; model.selection = r.id } else { model.nav = .watchtower }
                case .inbox: model.nav = .inbox
                default: break
                }
                watchPath = []
            } else {
                switch model.nav {
                case .watchtower?: tab = .watchtower; model.nav = .all
                case .inbox?: tab = .inbox; model.nav = .all
                case .agents?, .vaults?: tab = .settings; model.nav = .all
                default: tab = .items
                }
            }
        }
        // An approval's notification was tapped (perhaps before the unlock that shows this).
        .onChange(of: model.showInbox, initial: true) { _, go in
            guard go else { return }
            model.showInbox = false
            if split { model.nav = .inbox } else { tab = .inbox }
        }
        .sheet(item: $model.editor) { req in
            ItemEditor(request: req)
                #if os(macOS)
                .frame(minWidth: 560, minHeight: 640)
                #endif
        }
    }
}

// MARK: Phone

enum PhoneTab: String { case items, watchtower, inbox, settings }

struct PhoneHome: View {
    @EnvironmentObject var model: AppModel
    @Binding var tab: PhoneTab
    @Binding var watchPath: [ItemRef]

    var body: some View {
        TabView(selection: $tab) {
            // The open item is the selection, as in the columns, so it stays open across a fold.
            NavigationStack(path: Binding(get: { model.summary(model.selection).map { [$0.ref] } ?? [] }, set: { model.selection = $0.last?.id })) {
                ItemList()
                    .navigationDestination(for: ItemRef.self) { ItemDetail(ref: $0) }
            }
            .tabItem { Label("Items", systemImage: "key.horizontal") }
            .tag(PhoneTab.items)
            NavigationStack(path: $watchPath) {
                WatchtowerView()
                    .navigationDestination(for: ItemRef.self) { ItemDetail(ref: $0) }
            }
            .tabItem { Label("Watchtower", systemImage: "binoculars") }
            .badge(model.watch.count)
            .tag(PhoneTab.watchtower)
            NavigationStack { InboxView() }
                .tabItem { Label("Inbox", systemImage: "tray") }
                .badge(model.inboxCount)
                .tag(PhoneTab.inbox)
            NavigationStack { SettingsView() }
                .tabItem { Label("Settings", systemImage: "gearshape") }
                .tag(PhoneTab.settings)
        }
    }
}

/// The phone's vault picker: All vaults, Favorites, then each account's vaults.
struct VaultMenu: View {
    @EnvironmentObject var model: AppModel

    var body: some View {
        Menu {
            Picker("Show", selection: $model.nav) {
                Label("All items", systemImage: "square.stack").tag(Nav?.some(.all))
                Label("Favorites", systemImage: "star").tag(Nav?.some(.favorites))
            }
            ForEach(model.accounts, id: \.id) { a in
                Section(model.accounts.count > 1 ? "\(a.username)@\(a.server.components(separatedBy: "://").last ?? "")" : t("Vaults")) {
                    Picker("Vaults", selection: $model.nav) {
                        ForEach(model.vaults.filter { $0.accountId == a.id }, id: \.key) { v in
                            Label(vaultName(v.name), systemImage: v.members.count > 1 ? "person.2" : "lock").tag(Nav?.some(.vault(account: v.accountId, id: v.id)))
                        }
                    }
                }
            }
            Section {
                Picker("More", selection: $model.nav) {
                    Label("Archive", systemImage: "archivebox").tag(Nav?.some(.archive))
                    Label("Recently Deleted", systemImage: "trash").tag(Nav?.some(.trash))
                }
            }
        } label: {
            HStack(spacing: 4) {
                Text(title).font(.headline)
                Image(systemName: "chevron.down").font(.caption.weight(.semibold))
            }
            .foregroundStyle(Palette.fg)
        }
        .accessibilityLabel(t("Vault: {name}", ["name": title]))
    }

    var title: String { model.navTitle }
}

// MARK: Mac and iPad

struct SplitHome: View {
    @EnvironmentObject var model: AppModel
    @State var columns = NavigationSplitViewVisibility.all
    #if os(macOS)
    @AppStorage(DesktopPrefs.listWidth) private var savedWidth: Double = 0
    @State private var importing = false
    #endif

    var body: some View {
        #if os(macOS)
        GeometryReader { g in desktop(g.size.width) }
            .sheet(isPresented: $importing) { ImportView(shown: model.vaultInView) }
            // One item always selected while list and item show side by side (UI.md "Desktop selection").
            .onAppear { select(searched: false) }
            .onChange(of: model.items.map(\.key)) { _, _ in select(searched: false) }
            .onChange(of: model.query) { _, q in select(searched: !q.isEmpty) }
            .onChange(of: model.selection) { _, s in
                if let s { UserDefaults.standard.set(s, forKey: DesktopPrefs.lastSelection) }
                // Nothing, or an item this list doesn't show: one it shows instead.
                if s == nil || (listsItems && !model.items.contains { $0.key == s }) { select(searched: false) }
            }
            .onChange(of: model.focusSearch) { _, f in
                guard f else { return }
                // ⌘F over an empty list: the list and its search come back. Where there's no item search, it's spent.
                if spans { model.searchHeld = true } else if !listsItems { model.focusSearch = false }
            }
            // Only the list's own divider, dragged by hand (UI.md "List width"): not the sidebar's, nor a window
            // resized or laid out (AppKit names the divider for those too), so the mouse is down and it's no resize.
            .onReceive(NotificationCenter.default.publisher(for: NSSplitView.didResizeSubviewsNotification)) { n in
                guard let split = n.object as? NSSplitView, split.subviews.count == 3, n.userInfo?["NSSplitViewDividerIndex"] as? Int == 1,
                      NSApp.currentEvent?.type == .leftMouseDragged, let w = split.window, w === NSApp.keyWindow, !w.inLiveResize,
                      listsItems || model.nav == .watchtower else { return }
                savedWidth = split.subviews[1].frame.width.rounded()
            }
        #else
        NavigationSplitView(columnVisibility: $columns) {
            Sidebar()
                .navigationSplitViewColumnWidth(min: 200, ideal: 230)
        } content: {
            content
                .navigationSplitViewColumnWidth(min: 280, ideal: 340)
        } detail: {
            NavigationStack {
                if let s = model.summary(model.selection) {
                    ItemDetail(ref: s.ref).id(s.key)
                } else {
                    VStack(spacing: 12) {
                        Wordmark(size: 28).opacity(0.5)
                        Text(model.items.isEmpty ? " " : t("Select an item")).foregroundStyle(Palette.muted)
                    }
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background(Palette.bg)
                }
            }
        }
        // Unfolded with an item open: the list and the item, not the sidebar over them (it's a tap away).
        .onAppear { if model.selection != nil { columns = .doubleColumn } }
        #endif
    }

    @ViewBuilder
    private var content: some View {
        switch model.nav ?? .all {
        case .watchtower: WatchtowerView()
        case .inbox: InboxView()
        case .agents: AgentsView()
        case .vaults: VaultsView()
        default: ItemList()
        }
    }

    #if os(macOS)
    /// An item list (not Watchtower, Inbox, Agents or Vaults and sharing).
    private var listsItems: Bool {
        switch model.nav ?? .all {
        case .watchtower, .inbox, .agents, .vaults: return false
        default: return true
        }
    }

    /// An empty list, with no search, takes the list's and the item's place (UI.md "No empty item pane"). Not while
    /// the search has the keyboard: that stays until Escape or another list.
    private var spans: Bool { listsItems && model.items.isEmpty && model.query.isEmpty && !model.searchHeld }

    private func select(searched: Bool) {
        guard listsItems, !model.locked else { return }
        let keys = model.shownKeys
        let pick = Desktop.pick(current: model.selection, last: UserDefaults.standard.string(forKey: DesktopPrefs.lastSelection), keys: keys, searched: searched)
        // Nothing selected only while the list shows nothing (a search that found nothing, an empty list).
        if pick != model.selection { model.selection = pick }
    }

    @ViewBuilder
    private func desktop(_ window: CGFloat) -> some View {
        if spans {
            NavigationSplitView(columnVisibility: $columns) {
                Sidebar().navigationSplitViewColumnWidth(min: 200, ideal: 230)
            } detail: {
                EmptyItems(importing: $importing, span: true)
                    .navigationTitle(model.navTitle)
                    .modifier(ListToolbar(importing: $importing))
            }
        } else {
            NavigationSplitView(columnVisibility: $columns) {
                Sidebar().navigationSplitViewColumnWidth(min: 200, ideal: 230)
            } content: {
                // Dragged wider or narrower, the width is kept on this computer (UI.md "List width"); never dragged, a
                // quarter of the panes. The item keeps 360 of them.
                content
                    .navigationSplitViewColumnWidth(min: Desktop.listMin, ideal: Desktop.listWidth(saved: savedWidth, total: window - 230))
            } detail: {
                NavigationStack { detail }
                    .navigationSplitViewColumnWidth(min: Desktop.itemMin, ideal: max(Desktop.itemMin, window - 230 - Desktop.listWidth(saved: savedWidth, total: window - 230)))
            }
        }
    }

    /// The item pane is never empty: the selected item, else what the list's emptiness means.
    @ViewBuilder
    private var detail: some View {
        // In an item list, only an item it shows; Watchtower, Inbox and the rest keep the one opened from them.
        if let s = listsItems ? model.items.first(where: { $0.key == model.selection }) : model.summary(model.selection) {
            ItemDetail(ref: s.ref).id(s.key)
        } else if listsItems && model.items.isEmpty && !model.query.isEmpty {
            NoMatch()
        } else if listsItems && model.items.isEmpty {
            EmptyItems(importing: $importing)
        } else if model.nav == .watchtower && model.watch.isEmpty
                    && !model.core.items(account: nil, vault: nil, query: "", archived: false).contains(where: { model.breached[$0.key] != nil }) {
            // Watchtower with nothing to fix says so beside it too.
            VStack(spacing: 14) {
                Image(systemName: "checkmark.shield").font(.system(size: 40, weight: .light)).foregroundStyle(Palette.accent)
                // With the breach check on, its answer may still be on its way (the list says so): nothing found so far.
                let breach = UserDefaults.standard.bool(forKey: Prefs.breachCheck)
                Text(breach ? t("Nothing found so far") : t("Nothing to fix")).font(.title3.weight(.semibold))
                Text(breach
                    ? t("Items show up here as Watchtower finds something to fix.")
                    : t("No weak or reused passwords, and no logins missing two-factor. Turn on the breach check to look for breached passwords too."))
                    .multilineTextAlignment(.center).foregroundStyle(Palette.muted).frame(maxWidth: 320)
            }
            .padding(24)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(Palette.bg)
        } else {
            // Inbox, Agents, Vaults and sharing, before anything was opened: the wordmark, quietly.
            Wordmark(size: 28).opacity(0.5)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(Palette.bg)
        }
    }
    #endif
}

#if os(macOS)
/// A search that found nothing, beside the list: says so, and in All items or a vault you can add to, offers a new
/// item with the search as its title.
struct NoMatch: View {
    @EnvironmentObject var model: AppModel

    private var offers: Bool {
        switch model.nav ?? .all {
        case .all: return true
        case .vault(let a, let v): return model.vault(account: a, id: v).flatMap(\.role).map { $0 != .reader } ?? false
        default: return false
        }
    }

    var body: some View {
        let q = model.query.trimmingCharacters(in: .whitespaces)
        VStack(spacing: 14) {
            Image(systemName: "magnifyingglass").font(.system(size: 40, weight: .light)).foregroundStyle(Palette.accent)
            Text("No matches").font(.title3.weight(.semibold))
            Text(offers ? t("Nothing in this list matches “{query}”. New item starts one with that title.", ["query": q]) : t("Nothing in this list matches “{query}”.", ["query": q]))
                .multilineTextAlignment(.center)
                .foregroundStyle(Palette.muted)
                .frame(maxWidth: 320)
            if offers {
                Button(t("New item")) { model.newItem(title: q) }.buttonStyle(.borderedProminent)
            }
        }
        .padding(24)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Palette.bg)
    }
}
#endif

/// The list's header: *Import* and *New item* (UI.md "Keyboard-first"); on the Mac no Sync button, since sync runs by
/// itself and *Sync Now* (⌘R) is in the menu.
struct ListToolbar: ViewModifier {
    @EnvironmentObject var model: AppModel
    @Binding var importing: Bool
    @Environment(\.split) private var split

    func body(content: Content) -> some View {
        content.toolbar {
            #if os(iOS)
            if !split { ToolbarItem(placement: .principal) { VaultMenu() } }
            ToolbarItem(placement: .topBarLeading) { FeedbackButton() }
            #else
            ToolbarItem(placement: .automatic) { FeedbackButton() }
            ToolbarItem(placement: .primaryAction) {
                Button { importing = true } label: { Image(systemName: "square.and.arrow.down") }
                    .help(importHelp)
                    .accessibilityLabel(importHelp)
                    .disabled(model.accounts.isEmpty)
            }
            #endif
            ToolbarItem(placement: .primaryAction) {
                Button { model.newItem() } label: { Image(systemName: "plus") }
                    .accessibilityLabel("New item")
                    #if os(macOS)
                    .help(t("New item"))
                    #endif
                    .disabled(model.accounts.isEmpty)
            }
            #if os(iOS)
            if model.syncing || model.saving > 0 {
                ToolbarItem(placement: .status) { ProgressView().controlSize(.small) }
            }
            #endif
        }
    }

    /// *Import into Work…* in a vault you can write to.
    private var importHelp: String {
        if case .vault(let a, let v)? = model.nav, let vi = model.vault(account: a, id: v), let r = vi.role, r != .reader {
            return t("Import into {name}…", ["name": vaultName(vi.name)])
        }
        return t("Import…")
    }
}

struct Sidebar: View {
    @EnvironmentObject var model: AppModel

    var body: some View {
        List(selection: $model.nav) {
            Section {
                Label("All items", systemImage: "square.stack").tag(Nav.all)
                Label("Favorites", systemImage: "star").tag(Nav.favorites)
            }
            ForEach(model.accounts, id: \.id) { a in
                Section(model.accounts.count > 1 ? "\(a.username)@\(a.server.components(separatedBy: "://").last ?? "")" : t("Vaults")) {
                    ForEach(model.vaults.filter { $0.accountId == a.id }, id: \.key) { v in
                        Label {
                            HStack {
                                Text(vaultName(v.name))
                                Spacer()
                                Text(verbatim: "\(v.itemCount)").foregroundStyle(Palette.muted).font(.caption)
                            }
                        } icon: {
                            Image(systemName: v.members.count > 1 ? "person.2" : "lock")
                        }
                        .tag(Nav.vault(account: v.accountId, id: v.id))
                    }
                }
            }
            if !model.tags.isEmpty {
                Section("Tags") {
                    ForEach(model.tags, id: \.self) { t in Label(t, systemImage: "tag").tag(Nav.tag(t)) }
                }
            }
            Section {
                Label("Watchtower", systemImage: "binoculars").badge(model.watch.count).tag(Nav.watchtower)
                Label("Inbox", systemImage: "tray").badge(model.inboxCount).tag(Nav.inbox)
                Label("Vaults and sharing", systemImage: "person.2").tag(Nav.vaults)
                Label("Agents", systemImage: "cpu").tag(Nav.agents)
                #if !os(macOS)
                Label("Archive", systemImage: "archivebox").tag(Nav.archive)
                Label("Recently Deleted", systemImage: "trash").tag(Nav.trash)
                #endif
            }
            #if os(macOS)
            // Last, as on the other desktops (UI.md "Desktop sidebar").
            Section {
                Label("Archive", systemImage: "archivebox").tag(Nav.archive)
                Label("Recently Deleted", systemImage: "trash").tag(Nav.trash)
            }
            #endif
        }
        .listStyle(.sidebar)
        .scrollContentBackground(.hidden)
        .background(Palette.surface)
        #if os(iOS)
        // iPad: *Send feedback* at the sidebar's foot too (UI.md "Feedback").
        .safeAreaInset(edge: .bottom, spacing: 0) {
            Button { Feedback.send(model) } label: { Label("Send Feedback", systemImage: "bubble.left").frame(maxWidth: .infinity, alignment: .leading) }
                .buttonStyle(.plain)
                .foregroundStyle(Palette.accent)
                .padding(.horizontal, 20)
                .padding(.vertical, 12)
                .background(Palette.surface)
        }
        #endif
        .navigationTitle("Plaintext")
        .toolbar {
            #if os(iOS)
            ToolbarItem(placement: .topBarLeading) {
                NavigationLink { SettingsView() } label: { Image(systemName: "gearshape") }.accessibilityLabel("Settings").accessibilityIdentifier("settings")
            }
            #endif
        }
    }
}

// MARK: Items

struct ItemList: View {
    @EnvironmentObject var model: AppModel
    @FocusState private var searchFocused: Bool
    @State private var importing = false
    /// A letter typed in the list moved the keyboard to the search: its caret goes after the text once it's there.
    @State private var caretPending = false
    @Environment(\.split) private var split

    var body: some View {
        let favorites = model.nav == .all && model.query.isEmpty ? model.items.filter(\.favorite) : []
        let rest = favorites.isEmpty ? model.items : model.items.filter { !$0.favorite }
        Group {
            if emptyHere {
                EmptyItems(importing: $importing)
            } else {
                List(selection: split ? $model.selection : .constant(nil)) {
                    if !favorites.isEmpty {
                        Section("Favorites") { ForEach(favorites, id: \.key) { row($0) } }
                    }
                    Section(favorites.isEmpty ? "" : t("All items")) { ForEach(rest, id: \.key) { row($0) } }
                    if model.nav == .trash {
                        #if os(macOS)
                        // A Mac List draws a section footer like a header: one bold line, cut with "…". A row wraps.
                        Section { Text(EmptyItems.trashNote).font(.footnote).foregroundStyle(Palette.muted) }
                        #else
                        Section {} footer: { Text(EmptyItems.trashNote) }
                        #endif
                    }
                }
                #if os(iOS)
                .listStyle(.insetGrouped)
                #else
                // Typing in the list goes to the search; Escape clears it (UI.md "Keyboard-first").
                .onKeyPress(phases: .down) { press in typed(press) }
                .onExitCommand(perform: clearSearch)
                #endif
                .scrollContentBackground(.hidden)
                .background(Palette.bg)
            }
        }
        .safeAreaInset(edge: .top, spacing: 0) {
            if split {
                VStack(spacing: 0) {
                    searchField
                    #if os(macOS)
                    // Over the lists a new person starts in, not over a search (UI.md "Getting started").
                    if everyday && model.query.isEmpty { GettingStarted { importing = true } }
                    // A sync asked for by hand (⌘R); the automatic ones say nothing, and problems go on the banner.
                    if model.syncing && model.syncByHand { Working(text: t("Syncing…")).padding(.horizontal, 12).padding(.bottom, 8) }
                    #endif
                }
                .background(Palette.bg)
            }
        }
        .modifier(PhoneSearch(enabled: !split, query: $model.query))
        .refreshable { await model.syncAll(quiet: false) }
        .navigationTitle(split ? model.navTitle : "")
        .modifier(ListToolbar(importing: $importing))
        .onChange(of: model.focusSearch) { _, f in
            if f { searchFocused = true; model.focusSearch = false }
        }
        .onChange(of: searchFocused) { _, f in
            model.searching = f
            #if os(macOS)
            if f && caretPending { caretPending = false; Desktop.caretToEnd() }
            #endif
        }
        // Into starts on the vault in view.
        .sheet(isPresented: $importing) { ImportView(shown: model.vaultInView) }
    }

    /// The empty state in the list's place. On the Mac it shows in the item pane instead (`SplitHome.detail`), or in
    /// both panes' place.
    private var emptyHere: Bool {
        #if os(macOS)
        return false
        #else
        return model.items.isEmpty
        #endif
    }

    /// The lists a new person starts in, where Getting started shows (not Favorites, Archive or Recently Deleted).
    private var everyday: Bool {
        switch model.nav ?? .all {
        case .all, .vault, .tag: return true
        default: return false
        }
    }

    #if os(macOS)
    private func clearSearch() {
        model.query = ""
        model.searchHeld = false
    }

    /// A letter typed with the list focused starts (or goes on with) the search.
    private func typed(_ press: KeyPress) -> KeyPress.Result {
        guard press.modifiers.isDisjoint(with: [.command, .control]), let text = Desktop.searchText(press.characters) else { return .ignored }
        model.query += text
        if searchFocused { Desktop.caretToEnd() } else { caretPending = true; searchFocused = true }
        return .handled
    }
    #endif

    private var searchField: some View {
        HStack(spacing: 8) {
            Image(systemName: "magnifyingglass").foregroundStyle(Palette.muted)
            TextField("Search", text: $model.query)
                .textFieldStyle(.plain)
                .plainInput()
                .focused($searchFocused)
            if !model.query.isEmpty {
                Button { model.query = "" } label: { Image(systemName: "xmark.circle.fill") }
                    .buttonStyle(.plain)
                    .foregroundStyle(Palette.muted)
                    .accessibilityLabel("Clear search")
            }
        }
        .padding(.horizontal, 10)
        .frame(height: 34)
        .background(Palette.surface, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background(Palette.bg)
        #if os(macOS)
        // Type to search on the Mac. Not on a touch screen, where it would put the keyboard over the list at each
        // launch and each unfold of an iPhone Duo (⌘F still finds on an iPad's keyboard).
        .onAppear {
            searchFocused = true
            model.focusSearch = false
            // Typed over an empty list's place: the search goes on from the end of what's there.
            if !model.query.isEmpty { Desktop.caretToEnd() }
        }
        .onExitCommand(perform: clearSearch)
        // ↑↓ from the search move through the list, as they do in it.
        .onKeyPress(keys: [.upArrow, .downArrow]) { press in
            let keys = model.shownKeys
            guard !keys.isEmpty else { return .ignored }
            let i = model.selection.flatMap { keys.firstIndex(of: $0) } ?? -1
            model.selection = keys[min(max(i + (press.key == .upArrow ? -1 : 1), 0), keys.count - 1)]
            return .handled
        }
        #endif
    }

    @ViewBuilder
    private func row(_ s: ItemSummary) -> some View {
        Group {
            if split {
                ItemRow(item: s)
            } else {
                NavigationLink(value: s.ref) { ItemRow(item: s) }
            }
        }
        .tag(s.key)
        .listRowBackground(Palette.surface)
        .contextMenu { QuickActions(item: s) }
        .swipeActions(edge: .leading) {
            if s.hasPassword {
                Button { model.copyField(s.ref, "password") } label: { Label("Copy password", systemImage: "key") }.tint(Palette.accent)
            }
        }
        .swipeActions(edge: .trailing) {
            if model.canEdit(s.ref) && s.trashed > 0 {
                Button { model.restore(s.ref) } label: { Label("Restore", systemImage: "arrow.uturn.backward") }.tint(Palette.accent)
            } else if model.canEdit(s.ref) {
            Button { model.setFlags(s.ref, favorite: !s.favorite, archived: s.archived) } label: {
                Label(s.favorite ? t("Unfavorite") : t("Favorite"), systemImage: s.favorite ? "star.slash" : "star")
            }
            .tint(.yellow)
            Button { model.setFlags(s.ref, favorite: s.favorite, archived: !s.archived) } label: {
                Label(s.archived ? t("Unarchive") : t("Archive"), systemImage: "archivebox")
            }
            .tint(Palette.muted)
            }
        }
    }
}

private struct PhoneSearch: ViewModifier {
    let enabled: Bool
    @Binding var query: String
    func body(content: Content) -> some View {
        if enabled { content.searchable(text: $query, prompt: t("Search")) } else { content }
    }
}

struct QuickActions: View {
    @EnvironmentObject var model: AppModel
    let item: ItemSummary

    var body: some View {
        if item.hasUsername { Button { model.copyField(item.ref, "username") } label: { Label("Copy username", systemImage: "person") } }
        if item.hasPassword { Button { model.copyField(item.ref, "password") } label: { Label("Copy password", systemImage: "key") } }
        if item.hasTotp { Button { model.copyField(item.ref, "totp") } label: { Label("Copy one-time code", systemImage: "clock") } }
        if model.canEdit(item.ref) && item.trashed > 0 {
            Divider()
            Button { model.restore(item.ref) } label: { Label("Restore", systemImage: "arrow.uturn.backward") }
            Button(role: .destructive) { model.purging = item } label: { Label("Delete for good", systemImage: "trash") }
        } else if model.canEdit(item.ref) {
            Divider()
            Button { model.setFlags(item.ref, favorite: !item.favorite, archived: item.archived) } label: {
                Label(item.favorite ? t("Remove from Favorites") : t("Add to Favorites"), systemImage: "star")
            }
            Button { model.edit(item.ref) } label: { Label("Edit", systemImage: "pencil") }
            Button(role: .destructive) { model.delete(item.ref, title: item.title) } label: { Label("Delete", systemImage: "trash") }
        }
    }
}

struct ItemRow: View {
    @EnvironmentObject var model: AppModel
    let item: ItemSummary

    var body: some View {
        HStack(spacing: 12) {
            SiteTile(icons: model.icons, title: item.title, brand: item.brand, account: item.accountId, host: item.iconHost)
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 4) {
                    Text(itemTitle: item.title).font(.body.weight(.medium)).foregroundStyle(Palette.fg).lineLimit(1)
                        #if os(macOS)
                        .help(item.title.isEmpty ? t("Untitled") : item.title) // a title cut short, in full (UI.md "List width")
                        #endif
                    if item.favorite { Image(systemName: "star.fill").font(.caption2).foregroundStyle(.yellow).accessibilityLabel("Favorite") }
                }
                Text(secondary).font(.subheadline).foregroundStyle(Palette.muted).lineLimit(1)
            }
            Spacer(minLength: 0)
        }
        .frame(minHeight: 52)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }

    private var secondary: String {
        if case .vault = model.nav ?? .all { return item.subtitle }
        let multi = model.accounts.count > 1 || model.vaults.count > 1
        guard multi else { return item.subtitle }
        return [item.subtitle, item.vaultName.isEmpty ? "" : vaultName(item.vaultName)].filter { !$0.isEmpty }.joined(separator: " · ")
    }
}

struct EmptyItems: View {
    static var trashNote: String { t("Deleted items stay here for 30 days, then they're deleted for good.") }
    @EnvironmentObject var model: AppModel
    @Binding var importing: Bool
    /// In the list's and the item's place (the Mac's empty list, no search).
    var span = false
    #if os(macOS)
    @FocusState private var focused: Bool
    #endif

    var body: some View {
        #if os(macOS)
        desktop
        #else
        phone
        #endif
    }

    #if os(macOS)
    /// An empty list's title and what to do about it, as the other desktop apps say it.
    private var text: (String, String) {
        switch model.nav ?? .all {
        case .favorites: return (t("No favorites yet"), t("Star an item to keep it here."))
        case .archive: return (t("Nothing archived"), t("Archived items stay out of the way, but they're still here and in search."))
        case .trash: return (t("Nothing deleted"), t("Deleted items stay here for 30 days."))
        default: return (t("No items yet"), t("Add your first login, or import from 1Password or Bitwarden."))
        }
    }

    /// All items, or a vault you can add to.
    private var offers: Bool {
        switch model.nav ?? .all {
        case .all: return true
        case .vault: return model.importTarget != nil
        default: return false
        }
    }

    private var desktop: some View {
        VStack(spacing: 0) {
            // Over the empty state, without the import step it offers already.
            if span && offers { GettingStarted(withImport: false) { importing = true }.padding(.top, 12) }
            VStack(spacing: 14) {
                Image(systemName: model.nav == .trash ? "trash" : model.nav == .favorites ? "star" : model.nav == .archive ? "archivebox" : "key.horizontal")
                    .font(.system(size: 40, weight: .light))
                    .foregroundStyle(Palette.accent)
                Text(text.0).font(.title3.weight(.semibold))
                Text(text.1).multilineTextAlignment(.center).foregroundStyle(Palette.muted).frame(maxWidth: 320)
                if offers {
                    HStack(spacing: 10) {
                        Button(t("New item")) { model.newItem() }.buttonStyle(.borderedProminent)
                        Button(t("Import…")) { importing = true }
                    }
                    .disabled(model.accounts.isEmpty)
                }
            }
            .padding(24)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .background(Palette.bg)
        // Typing here starts a search, which brings the list back (UI.md "Keyboard-first").
        .focusable(span)
        .focusEffectDisabled()
        .focused($focused)
        .onAppear { if span { focused = true } }
        .onKeyPress(phases: .down) { press in
            guard span, press.modifiers.isDisjoint(with: [.command, .control]), let text = Desktop.searchText(press.characters) else { return .ignored }
            model.searchHeld = true
            model.query += text
            return .handled
        }
    }
    #endif

    private var phone: some View {
        VStack(spacing: 16) {
            Image(systemName: !model.query.isEmpty ? "magnifyingglass" : model.nav == .trash ? "trash" : "key.horizontal").font(.system(size: 40, weight: .light)).foregroundStyle(Palette.accent)
            if model.query.isEmpty && model.nav == .trash {
                Text(Self.trashNote).multilineTextAlignment(.center).foregroundStyle(Palette.muted).frame(maxWidth: 300)
            } else if model.query.isEmpty {
                Text("Add your first login, or import from 1Password or Bitwarden.")
                    .multilineTextAlignment(.center)
                    .foregroundStyle(Palette.muted)
                    .frame(maxWidth: 300)
                VStack(spacing: 10) {
                    Button("Add a login") { model.newItem() }.buttonStyle(PrimaryButtonStyle())
                    Button("Import") { importing = true }.buttonStyle(SecondaryButtonStyle())
                }
                .frame(maxWidth: 280)
            } else {
                Text(t("Nothing matches “{query}”.", ["query": model.query])).foregroundStyle(Palette.muted)
            }
        }
        .padding(24)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Palette.bg)
    }
}

extension Text {
    /// An item's title: isolated, so a Latin one keeps its order in a right-to-left line ("Disney+", not "+Disney" in
    /// Arabic), with the title itself as what VoiceOver (and the UI tests) read.
    init(itemTitle s: String) {
        self = Text(verbatim: s.isEmpty ? t("Untitled") : "\u{2068}\(s)\u{2069}").accessibilityLabel(s.isEmpty ? t("Untitled") : s)
    }
}
