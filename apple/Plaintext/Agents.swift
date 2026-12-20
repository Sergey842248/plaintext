import SwiftUI

struct AgentsView: View {
    @EnvironmentObject var model: AppModel
    @State private var agents: [String: [AgentInfo]] = [:]
    @State private var creating: String?
    @State private var disabling: (String, String)?
    @State private var changing: Changing?
    @State private var giving: Giving?
    @State private var loaded = false
    /// Turning an agent off.
    @State private var busy = false

    var body: some View {
        List {
            Section {
                Text("An agent is an account for a script or an AI assistant.\n\nIt reaches only the vaults you give it, and asks you here when it needs more.")
                    .font(.subheadline).foregroundStyle(Palette.muted)
            }
            .listRowBackground(Color.clear)
            ForEach(model.accounts, id: \.id) { a in
                Section(model.accounts.count > 1 ? accountLabel(a) : t("Your agents")) {
                    ForEach(agents[a.id] ?? [], id: \.name) { ag in
                        VStack(alignment: .leading, spacing: 6) {
                            HStack {
                                Label(ag.name, systemImage: "cpu").font(.body.weight(.medium)).foregroundStyle(Palette.fg)
                                Spacer()
                                Toggle("On", isOn: Binding(get: { !ag.disabled }, set: { if !$0 { disabling = (a.id, ag.name) } }))
                                    .labelsHidden()
                                    .disabled(ag.disabled || busy)
                                    .accessibilityLabel(ag.disabled ? t("{name} is off", ["name": ag.name]) : t("Turn off {name}", ["name": ag.name]))
                            }
                            ForEach(ag.access, id: \.vaultId) { x in
                                let line = Text(accessLine(x)).font(.subheadline).foregroundStyle(Palette.muted).multilineTextAlignment(.leading)
                                // One this account owns opens Change.
                                if !ag.disabled && model.shareable(a.id).contains(where: { $0.id == x.vaultId }) {
                                    Button { changing = Changing(account: a.id, agent: ag.name, organizer: ag.organizer, access: x) } label: {
                                        HStack(spacing: 4) { line; Image(systemName: "chevron.right").font(.caption2).foregroundStyle(Palette.muted) }
                                    }
                                    // Not the whole row: it also holds the switch.
                                    .buttonStyle(.borderless)
                                    .disabled(busy)
                                } else {
                                    line
                                }
                            }
                            let more = model.shareable(a.id).filter { v in !ag.access.contains { $0.vaultId == v.id } }
                            if !ag.disabled && !more.isEmpty {
                                Button { giving = Giving(account: a.id, agent: ag.name, organizer: ag.organizer, vaults: more) } label: {
                                    Label("Give access to more vaults", systemImage: "plus.circle").font(.subheadline)
                                }
                                .buttonStyle(.borderless)
                                .disabled(busy)
                            }
                            Text(ag.lastActive.map { t("Last active {date}", ["date": date(seconds: $0)]) } ?? t("Not used yet")).font(.caption).foregroundStyle(Palette.muted)
                        }
                        .padding(.vertical, 4)
                        .listRowBackground(Palette.surface)
                    }
                    Button { creating = a.id } label: { Label("New agent", systemImage: "plus") }.listRowBackground(Palette.surface)
                }
            }
        }
        .scrollContentBackground(.hidden)
        .background(Palette.bg)
        .navigationTitle("Agents")
        .overlay { if !loaded || busy { ProgressView() } }
        .task {
            await load()
            loaded = true
        }
        .refreshable { await load() }
        .sheet(item: Binding(get: { creating.map { IdBox(id: $0) } }, set: { creating = $0?.id }), onDismiss: { Task { await load() } }) { NewAgent(account: $0.id) }
        .sheet(item: $changing, onDismiss: { Task { await load() } }) { ChangeAccess(c: $0) }
        .sheet(item: $giving, onDismiss: { Task { await load() } }) { GiveAccess(g: $0) }
        .confirmationDialog(t("Turn off {name}?", ["name": disabling?.1 ?? ""]), isPresented: Binding(get: { disabling != nil }, set: { if !$0 { disabling = nil } }), titleVisibility: .visible) {
            Button("Turn off", role: .destructive) {
                guard let (a, name) = disabling, !busy else { return }
                busy = true
                Task {
                    defer { busy = false }
                    do { try await model.call { try $0.disableUser(account: a, username: name) }; await load() } catch { model.show(error) }
                }
            }
        } message: {
            Text("Its key stops working everywhere. This can't be undone; make a new agent if you need one again.")
        }
    }

    private func load() async {
        for a in model.accounts {
            do { agents[a.id] = try await model.call { try $0.agents(account: a.id) } } catch { model.show(error) }
        }
    }
}

struct IdBox: Identifiable { let id: String }

/// Shown where a vault to share is picked and there is none but Personal.
let noShareableVault = t("Make another vault to share first.\n\nYour Account vault can't be shared: it holds the login for your Plaintext account.")
func alreadyInAll(_ name: String) -> String { t("{name} already has access to every vault you can share.\n\nTo change what it can do, share that vault with it again from the vault's Members.", ["name": name]) }

extension AppModel {
    /// The vaults of `account` that can be given to an agent: never Personal, which holds this account's own login.
    func shareable(_ account: String) -> [VaultInfo] { vaults.filter { $0.accountId == account && $0.role == .owner && !$0.isAccount } }
}

/// "Names only", as an agent's access says it.
func levelText(_ c: AgentContents) -> String {
    switch c {
    case .names: return t("Names only")
    case .use: return t("Uses without seeing")
    case .see: return t("Sees contents")
    }
}

/// "Vault · names only · adds items · tagged x · until …", as the Linux app's agent row says it.
func accessLine(_ x: AgentAccess) -> String {
    let p = x.policy
    var s = vaultName(x.vaultName) + " · " + lower(levelText(p.contents)) + " · "
    switch p.changes {
    case .none: s += t("no changes")
    case .add: s += t("adds items")
    case .edit: s += t("edits")
    case .delete: s += t("edits and deletes")
    }
    if !p.tags.isEmpty { s += " · " + t("tagged {tags}", ["tags": p.tags.joined(separator: ", ")]) }
    if p.ask { s += " · " + t("asks you first") }
    if p.compare && p.contents == .names { s += " · " + t("compares values") }
    if let e = x.expires {
        let d = ["date": date(seconds: e)]
        s += " · " + (Double(e) > Date().timeIntervalSince1970 ? t("until {date}", d) : t("expired {date}", d))
    }
    return s
}

/// What an agent may do in one vault, as it's being chosen: the tags as typed.
struct Draft {
    /// Comparing values goes with names only: where it may use secrets, it could compare a value it chose.
    var see: AgentContents { didSet { if see != .names { compare = false } } }
    var change: AgentChanges
    var tags: String
    var ask: Bool
    var compare: Bool

    /// An organizer sees names only whatever this says, so that's what it shows.
    init(_ p: AgentPolicy, organizer: Bool) {
        see = organizer ? .names : p.contents
        change = p.changes
        tags = p.tags.joined(separator: ", ")
        ask = p.ask
        compare = p.compare && see == .names
    }

    /// A new grant's starting point: secrets used, never shown, nothing changed.
    static func start(organizer: Bool) -> Draft {
        Draft(AgentPolicy(contents: .use, changes: .none, tags: [], ask: false, compare: false), organizer: organizer)
    }

    var policy: AgentPolicy {
        AgentPolicy(contents: see, changes: change, tags: tags.split(separator: ",").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty },
                    ask: ask, compare: compare && see == .names)
    }
}

/// Can see, Can change, tags, Ask me first and Let it compare values: rows of a form section.
struct AccessFields: View {
    @Binding var d: Draft
    let organizer: Bool

    var body: some View {
        Picker(selection: $d.see) {
            Text("Names only").tag(AgentContents.names)
            Text("Use without seeing").tag(AgentContents.use)
            Text("See").tag(AgentContents.see)
        } label: {
            Text("Can see")
            Text(seeHelp)
        }
        .disabled(organizer)
        Picker(selection: $d.change) {
            Text("Nothing").tag(AgentChanges.none)
            Text("Add new items").tag(AgentChanges.add)
            Text("Edit").tag(AgentChanges.edit)
            Text("Edit and delete").tag(AgentChanges.delete)
        } label: {
            Text("Can change")
            Text(changeHelp)
        }
        #if os(iOS)
        // iOS shows a form's text field without its title: it goes above once something's typed.
        VStack(alignment: .leading, spacing: 2) {
            if !d.tags.isEmpty { Text("Only items tagged (optional)").font(.caption).foregroundStyle(Palette.muted) }
            TextField("Only items tagged (optional)", text: $d.tags).plainInput()
        }
        #else
        TextField("Only items tagged (optional)", text: $d.tags).plainInput()
        #endif
        Toggle(isOn: $d.ask) {
            Text("Ask me first")
            Text("Each time it starts, it waits for you to allow it in your Inbox")
        }
        Toggle(isOn: $d.compare) {
            Text("Let it compare values")
            Text("With names only, it sees fingerprints instead of values. It can tell which items share a password, never what it is.")
        }
        .disabled(d.see != .names)
    }

    private var seeHelp: String {
        switch d.see {
        case .names: return t("Titles, usernames, websites, tags and field names")
        case .use: return t("Secrets go into commands, never shown to it")
        case .see: return t("Everything, as someone who can view")
        }
    }

    private var changeHelp: String {
        switch d.change {
        case .none: return t("It can't change the vault")
        case .add: return t("Never changes or deletes an item")
        case .edit: return t("Changes and merges items, deletes none (merged copies go to Archive)")
        case .delete: return t("Deleted items go to Recently Deleted")
        }
    }
}

/// When it expires: `current` first ("Until …", tag -1) when it has one, then the usual, in seconds from now.
struct ExpiryPicker: View {
    @Binding var expiry: Int
    var current: UInt64?

    var body: some View {
        Picker("Expires", selection: $expiry) {
            if let current { Text(t("Until {date}", ["date": date(seconds: current)])).tag(-1) }
            Text("Never").tag(0)
            Text("In a day").tag(86_400)
            Text("In a week").tag(604_800)
            Text("In 30 days").tag(2_592_000)
        }
    }
}

/// An `ExpiryPicker`'s choice as Unix seconds.
func expiresAt(_ expiry: Int, current: UInt64? = nil) -> UInt64? {
    expiry < 0 ? current : expiry == 0 ? nil : UInt64(Date().timeIntervalSince1970) + UInt64(expiry)
}

/// Each vault with a switch (on: given), then each one given with what it may do there.
struct VaultChecklist: View {
    let vaults: [VaultInfo]
    @Binding var grants: [String: Draft]
    let organizer: Bool

    var body: some View {
        Section {
            ForEach(vaults, id: \.id) { v in
                Toggle(vaultName(v.name), isOn: Binding(get: { grants[v.id] != nil }, set: { grants[v.id] = $0 ? .start(organizer: organizer) : nil }))
            }
        } header: {
            Text("Vaults")
        } footer: {
            Text("Tick the vaults it may use, then choose what it may do in each.")
        }
        ForEach(vaults.filter { grants[$0.id] != nil }, id: \.id) { v in
            Section(vaultName(v.name)) {
                AccessFields(d: Binding(get: { grants[v.id] ?? .start(organizer: organizer) }, set: { grants[v.id] = $0 }), organizer: organizer)
            }
        }
    }
}

/// The ticked vaults, in the list's order.
func granted(_ vaults: [VaultInfo], _ grants: [String: Draft]) -> [VaultGrant] {
    vaults.compactMap { v in grants[v.id].map { VaultGrant(vaultId: v.id, policy: $0.policy) } }
}

/// What enforces what (DESIGN "Agents"), in short paragraphs.
struct Enforced: View {
    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Keys and the server enforce which vaults it's in, what it may change, Add new items only, and Ask me first.")
            Text("What it may see, comparing values and tag limits hold only in Plaintext's own tools. Its key opens each whole vault, so code of its own could read everything there.")
            Text("With code of its own, an agent that may change a vault could also make items vanish from it, as anyone who may change it can.")
        }
    }
}

/// Name → the vaults it may use, each with its access → expiry → the key, shown once.
struct NewAgent: View {
    @EnvironmentObject var model: AppModel
    @Environment(\.dismiss) private var dismiss
    let account: String
    @State private var name = ""
    @State private var grants: [String: Draft] = [:]
    @State private var expiry = 0
    @State private var key: String?
    /// Every vault it was given is names only: it's shown how to run it with nothing but the MCP server.
    @State private var blind = false
    /// The agent was made, but giving it a vault failed.
    @State private var warning: String?
    @State private var busy = false
    @State private var error: String?

    private var server: String { model.account(account)?.server ?? "" }
    private var shareable: [VaultInfo] { model.shareable(account) }

    var body: some View {
        NavigationStack {
            Form {
                if let key {
                    Section {
                        Text(key).font(.callout.monospaced())
                        Button { model.copy(key, what: t("Agent key")) } label: { Label("Copy", systemImage: "doc.on.doc") }
                        if let warning { Note(text: warning) }
                    } header: {
                        Text("Agent key")
                    } footer: {
                        Text(t("This is the only time it's shown. Store it where the agent runs; anyone with it acts as {name}.", ["name": name.lowercased()]))
                    }
                    Section("Use it") {
                        if blind {
                            Text(verbatim: "export PLAINTEXT_SERVER=\(server)\nexport PLAINTEXT_AGENT_KEY=…\nclaude -p \"Tidy up my vaults\" --tools \"\" \\\n  --strict-mcp-config --allowedTools mcp__plaintext \\\n  --mcp-config '{\"mcpServers\":{\"plaintext\":{\"command\":\"plaintext\",\"args\":[\"mcp\"]}}}'")
                                .font(.caption.monospaced()).textSelection(.enabled)
                            Text("It sees names only, so give the assistant only the Plaintext MCP server (command plaintext, argument mcp, with the first two variables), as above.\n\nGive it no shell or file access: with a shell it could use the key to read contents.")
                                .font(.caption).foregroundStyle(Palette.muted)
                        } else {
                            Text(verbatim: "PLAINTEXT_SERVER=\(server) PLAINTEXT_AGENT_KEY=… API_TOKEN=\"pt://Vault/Item/password\" plaintext run -- ./deploy.sh")
                                .font(.caption.monospaced()).textSelection(.enabled)
                            Text("For an AI assistant, add the MCP server: command plaintext, argument mcp, with the first two variables.")
                                .font(.caption).foregroundStyle(Palette.muted)
                        }
                    }
                } else {
                    Section("Name") {
                        TextField("deploy-bot", text: $name).plainInput()
                    }
                    if shareable.isEmpty {
                        Section("Vaults") { Text(noShareableVault).foregroundStyle(Palette.muted) }
                    } else {
                        VaultChecklist(vaults: shareable, grants: $grants, organizer: false)
                    }
                    Section {
                        ExpiryPicker(expiry: $expiry)
                    } footer: {
                        Enforced()
                    }
                    if let error { Note(text: error, icon: "exclamationmark.circle", color: Palette.danger) }
                }
            }
            .formStyle(.grouped)
            .navigationTitle("New agent")
            .inlineTitle()
            .toolbar {
                // Not while creating: the agent's key shows only once, here.
                ToolbarItem(placement: .cancellationAction) { Button(key == nil ? t("Cancel") : t("Done")) { dismiss() }.disabled(busy) }
                if key == nil {
                    ToolbarItem(placement: .confirmationAction) {
                        if busy { ProgressView().controlSize(.small) } else { Button("Create", action: create).disabled(!validUsername(username: name.lowercased()) || granted(shareable, grants).isEmpty) }
                    }
                }
            }
        }
        .interactiveDismissDisabled(key != nil || busy)
        #if os(macOS)
        .frame(width: 540, height: 680)
        #endif
    }

    private func create() {
        let (n, vaults) = (name, granted(shareable, grants))
        let exp = expiresAt(expiry)
        busy = true
        error = nil
        Task {
            defer { busy = false }
            do {
                let made = try await model.call { try $0.createAgentWith(account: account, name: n, vaults: vaults, expires: exp) }
                blind = vaults.allSatisfy { $0.policy.contents == .names }
                key = made.key
                // In this sheet: the banner behind it would be gone before the key is put away.
                warning = made.warning.map { t($0) }
                model.reload()
            } catch { self.error = errorText(error) }
        }
    }
}

/// An agent's access to a vault, to change.
struct Changing: Identifiable {
    let account: String
    let agent: String
    let organizer: Bool
    let access: AgentAccess
    var id: String { "\(account)/\(agent)/\(access.vaultId)" }
}

/// Change what an agent may do in one vault, or take the vault away.
struct ChangeAccess: View {
    @EnvironmentObject var model: AppModel
    @Environment(\.dismiss) private var dismiss
    let c: Changing
    @State private var d: Draft
    @State private var expiry: Int
    @State private var taking = false
    @State private var busy = false
    @State private var error: String?

    init(c: Changing) {
        self.c = c
        _d = State(initialValue: Draft(c.access.policy, organizer: c.organizer))
        _expiry = State(initialValue: c.access.expires == nil ? 0 : -1)
    }

    private var vault: String { vaultName(c.access.vaultName) }
    private var changed: Bool { d.policy != Draft(c.access.policy, organizer: c.organizer).policy || expiry != (c.access.expires == nil ? 0 : -1) }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    AccessFields(d: $d, organizer: c.organizer)
                    ExpiryPicker(expiry: $expiry, current: c.access.expires)
                } footer: {
                    Text("Taking away all its changes gives the vault a new key, as when someone is removed.")
                }
                Section {
                    Button(t("Take {vault} away", ["vault": vault]), role: .destructive) { taking = true }
                        .disabled(busy)
                        .confirmationDialog(t("Take {vault} away from {name}?", ["vault": vault, "name": c.agent]), isPresented: $taking, titleVisibility: .visible) {
                            Button("Take away", role: .destructive) { run { [c] in try $0.revoke(account: c.account, vault: c.access.vaultId, username: c.agent) } }
                        } message: {
                            Text("The vault gets a new key, so its key can't open anything added from now on.")
                        }
                }
                if let error { Note(text: error, icon: "exclamationmark.circle", color: Palette.danger) }
            }
            .formStyle(.grouped)
            .navigationTitle(t("{name} in {vault}", ["name": c.agent, "vault": vault]))
            .inlineTitle()
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() }.disabled(busy) }
                ToolbarItem(placement: .confirmationAction) {
                    if busy {
                        ProgressView().controlSize(.small)
                    } else {
                        Button("Save") {
                            let (p, exp) = (d.policy, expiresAt(expiry, current: c.access.expires))
                            run { [c] in try $0.setAgentAccess(account: c.account, vault: c.access.vaultId, name: c.agent, policy: p, expires: exp) }
                        }
                        .disabled(!changed)
                    }
                }
            }
        }
        .interactiveDismissDisabled(busy)
        #if os(macOS)
        .frame(width: 500, height: 560)
        #endif
    }

    private func run(_ work: @escaping (PlaintextApp) throws -> Void) {
        busy = true
        error = nil
        Task {
            defer { busy = false }
            do {
                try await model.call(work)
                model.reload()
                dismiss()
            } catch { self.error = errorText(error) }
        }
    }
}

/// An agent and the vaults it could be given.
struct Giving: Identifiable {
    let account: String
    let agent: String
    let organizer: Bool
    let vaults: [VaultInfo]
    var id: String { "\(account)/\(agent)" }
}

/// More vaults for an agent: the same checklist as New agent's.
struct GiveAccess: View {
    @EnvironmentObject var model: AppModel
    @Environment(\.dismiss) private var dismiss
    let g: Giving
    @State private var grants: [String: Draft] = [:]
    @State private var expiry = 0
    @State private var busy = false
    @State private var error: String?

    var body: some View {
        NavigationStack {
            Form {
                VaultChecklist(vaults: g.vaults, grants: $grants, organizer: g.organizer)
                Section { ExpiryPicker(expiry: $expiry) }
                if let error { Note(text: error, icon: "exclamationmark.circle", color: Palette.danger) }
            }
            .formStyle(.grouped)
            .navigationTitle(t("More vaults for {name}", ["name": g.agent]))
            .inlineTitle()
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() }.disabled(busy) }
                ToolbarItem(placement: .confirmationAction) {
                    if busy { ProgressView().controlSize(.small) } else { Button("Give access", action: give).disabled(granted(g.vaults, grants).isEmpty) }
                }
            }
        }
        .interactiveDismissDisabled(busy)
        #if os(macOS)
        .frame(width: 520, height: 640)
        #endif
    }

    private func give() {
        let (list, exp, g) = (granted(g.vaults, grants), expiresAt(expiry), g)
        busy = true
        error = nil
        Task {
            defer { busy = false }
            do {
                try await model.call { app in
                    for x in list { try app.setAgentAccess(account: g.account, vault: x.vaultId, name: g.agent, policy: x.policy, expires: exp) }
                }
                model.reload()
                dismiss()
            } catch {
                // The vaults before the one that failed were given.
                model.reload()
                self.error = errorText(error)
            }
        }
    }
}
