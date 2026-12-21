package com.borodutch.plaintext

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Inbox
import androidx.compose.material.icons.rounded.Memory
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.Shield
import androidx.compose.material.icons.rounded.Verified
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.Hyphens
import androidx.compose.ui.text.style.LineBreak
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDirection
import androidx.compose.ui.unit.dp
import uniffi.plaintext_ffi.AgentAccess
import uniffi.plaintext_ffi.AgentChanges
import uniffi.plaintext_ffi.AgentContents
import uniffi.plaintext_ffi.AgentInfo
import uniffi.plaintext_ffi.AgentPolicy
import uniffi.plaintext_ffi.Finding
import uniffi.plaintext_ffi.InboxContent
import uniffi.plaintext_ffi.InboxEntry
import uniffi.plaintext_ffi.Recipe
import uniffi.plaintext_ffi.Role
import uniffi.plaintext_ffi.VaultGrant
import uniffi.plaintext_ffi.VaultInfo
import uniffi.plaintext_ffi.WatchItem
import uniffi.plaintext_ffi.generatePassword
import uniffi.plaintext_ffi.itemBrand
import uniffi.plaintext_ffi.validUsername

/** A tab's title bar. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TabTitle(title: String) {
    TopAppBar(title = { Text(title, fontWeight = FontWeight.SemiBold) }, colors = TopAppBarDefaults.topAppBarColors(containerColor = P.bg, titleContentColor = P.fg))
}

// ---------- Inbox ----------

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun InboxScreen() {
    val model = LocalContext.current.model
    Column(Modifier.fillMaxSize()) {
        TabTitle(t("Inbox"))
        PullToRefreshBox(isRefreshing = model.syncing, onRefresh = { model.syncAll(asked = true) }, modifier = Modifier.fillMaxSize()) {
            val empty = model.accounts.all { model.inbox[it.id].isNullOrEmpty() }
            if (empty) {
                Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.Center) {
                    EmptyState(Icons.Rounded.Inbox, t("Items people send you and your agents’ requests show up here."))
                }
            } else {
                LazyColumn(Modifier.fillMaxSize().padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    model.accounts.forEach { a ->
                        val entries = model.inbox[a.id].orEmpty()
                        if (entries.isEmpty()) return@forEach
                        if (model.accounts.size > 1) item { SectionTitle(accountLabel(a.server, a.username)) }
                        items(entries) { e -> InboxRow(a.id, e) }
                    }
                }
            }
        }
    }
}

@Composable
private fun InboxRow(account: String, e: InboxEntry) {
    val model = LocalContext.current.model
    var saveMenu by remember { mutableStateOf(false) }
    var grant by remember { mutableStateOf(false) }
    var picking by remember { mutableStateOf(false) }
    // "Your agent" only when the agent is also verified: the server alone could claim an agent is yours (audit finding 11).
    val myAgent = e.fromAgentOfMine && e.verified
    // One key for everything done to this entry: a second tap can't save it twice, or save what's being dismissed.
    val key = "inbox/$account/${e.id}"
    val busy = key in model.running
    // Gone from the server once saved or dismissed: off the list now, not after the sync.
    fun drop() = model.dropInbox(account, e.id)
    fun dismiss() = model.act(key) { model.call { it.dismissMessage(account, e.id) }; drop(); model.syncAll() }
    Card {
        Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Icon(if (myAgent) Icons.Rounded.Memory else Icons.Rounded.Person, null, tint = P.muted, modifier = Modifier.size(18.dp))
                Text(e.from, color = P.fg, fontWeight = FontWeight.SemiBold)
                if (e.verified) Icon(Icons.Rounded.Verified, t("Verified"), tint = P.accent, modifier = Modifier.size(16.dp))
                else Text(lower(t("Not verified")), color = P.warn, style = MaterialTheme.typography.bodySmall)
                if (myAgent) Text(t("your agent"), color = P.muted, style = MaterialTheme.typography.bodySmall)
                Spacer(Modifier.weight(1f))
                e.expires?.let { Text(t("until {date}", "date" to dayText(it.toLong())), color = P.muted, style = MaterialTheme.typography.bodySmall) }
            }
            when (val c = e.content) {
                is InboxContent.Item -> {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        ItemTile(c.item.title, itemBrand(c.item.title, c.item.urls), account, "", 36)
                        Column { Text(c.item.title.ifEmpty { t("Untitled") }, color = P.fg, style = MaterialTheme.typography.bodyLarge.copy(textDirection = TextDirection.Content)); Text(kindName(c.item.kind), color = P.muted, style = MaterialTheme.typography.bodySmall) }
                    }
                    Row {
                        Box {
                            TextButton(onClick = { saveMenu = true }, enabled = !busy) { Text(t("Save to vault")) }
                            DropdownMenu(saveMenu, { saveMenu = false }) {
                                model.vaults.filter { it.accountId == account && it.role != null && it.role != Role.READER }.forEach { v ->
                                    DropdownMenuItem({ Text(vaultName(v.name)) }, {
                                        saveMenu = false
                                        model.act(key) { model.call { it.saveFromInbox(account, e.id, v.id) }; drop(); model.syncAll(); model.flash(t("Saved")) }
                                    })
                                }
                            }
                        }
                        Spacer(Modifier.weight(1f))
                        TextButton(onClick = ::dismiss, enabled = !busy) { Text(t("Dismiss"), color = P.danger) }
                    }
                }
                is InboxContent.Request -> {
                    Text(c.text, color = P.fg)
                    // Only your own (verified) agents ask for access; from anyone else it's a lure.
                    if (!myAgent) Note(t("Only your own agents can ask for access, so this request can't be granted here."))
                    FlowRow {
                        if (myAgent) {
                            TextButton(onClick = { grant = true }, enabled = !busy) { Text(t("Give access to a vault…")) }
                            TextButton(onClick = { picking = true }) { Text(t("Send an item…")) }
                        }
                        TextButton(onClick = ::dismiss, enabled = !busy) { Text(t("Dismiss"), color = P.danger) }
                    }
                }
                is InboxContent.Unreadable -> Note(c.reason)
            }
        }
    }
    if (grant) AlertDialog(
        onDismissRequest = { grant = false },
        title = { Text(t("Give {name} access to", "name" to e.from)) },
        text = {
            Column {
                // Never Personal: it holds this account's own login.
                val shareable = model.vaults.filter { it.accountId == account && it.role == Role.OWNER && !it.isAccount }
                // Not the ones it's in already: giving it view access there would lower a writer and replace the vault key.
                val offered = shareable.filter { e.from !in it.withAccess }
                if (shareable.isEmpty()) Text(NO_SHAREABLE_VAULT, color = P.muted)
                else if (offered.isEmpty()) Text(alreadyInAll(e.from), color = P.muted)
                offered.forEach { v ->
                    Text(t("{name} (can view)", "name" to vaultName(v.name)), color = P.fg, modifier = Modifier.fillMaxWidth().clickable {
                        grant = false
                        model.act(key) {
                            // Only adds: refused when another device gave it access since this one synced, which then shows.
                            try { model.call { it.addMember(account, v.id, e.from, Role.READER) } } catch (x: Exception) { model.reload(); throw x }
                            model.call { it.dismissMessage(account, e.id) }
                            drop()
                            model.syncAll()
                            model.flash(t("{name} can view it now", "name" to e.from))
                        }
                    }.padding(vertical = 14.dp))
                }
            }
        },
        confirmButton = { TextButton(onClick = { grant = false }) { Text(t("Cancel")) } },
    )
    if (picking) PickItemSheet(account, e.from) { picking = false }
}

/** Pick one item of an account to send someone. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun PickItemSheet(account: String, to: String, onDismiss: () -> Unit) {
    val model = LocalContext.current.model
    var query by remember { mutableStateOf("") }
    // The top bar's progress is behind the sheet: it shows its own, and sends one item at a time.
    val key = "send/$account/$to"
    // Shown in the sheet: the banner is behind it.
    var error by remember { mutableStateOf<String?>(null) }
    ModalBottomSheet(onDismissRequest = { if (key !in model.running) onDismiss() }, containerColor = P.bg, sheetState = heldSheetState { key in model.running }) {
        Column(Modifier.navigationBarsPadding()) {
            Row(Modifier.padding(horizontal = 20.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(t("Send to {name}", "name" to to), style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold, color = P.fg, modifier = Modifier.weight(1f))
                if (key in model.running) CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
            }
            Field(t("Search"), query, { query = it }, modifier = Modifier.padding(16.dp))
            error?.let { Column(Modifier.padding(horizontal = 16.dp)) { ErrorNote(it) } }
            LazyColumn {
                items(model.core.items(account, null, query, false), key = { it.ref.key }) { s ->
                    ItemRow(s) {
                        error = null
                        model.track(key) {
                            try {
                                model.call { it.sendItem(account, s.vaultId, s.id, to, null) }
                                model.flash(t("Sent {title} to {name}", "title" to s.title, "name" to to))
                                onDismiss()
                            } catch (e: Exception) { error = errorText(e) }
                        }
                    }
                }
            }
        }
    }
}

// ---------- Agents ----------

@Composable
fun AgentsScreen() {
    val model = LocalContext.current.model
    var agents by remember { mutableStateOf(mapOf<String, List<AgentInfo>>()) }
    var creating by remember { mutableStateOf<String?>(null) }
    var disabling by remember { mutableStateOf<Pair<String, String>?>(null) }
    // (account, agent, vault) being changed, and (account, agent) getting more vaults: looked up in [agents] each time,
    // so a reload shows what's current (and a vault already given drops out of More vaults).
    var changing by remember { mutableStateOf<Triple<String, String, String>?>(null) }
    var giving by remember { mutableStateOf<Pair<String, String>?>(null) }
    var loaded by remember { mutableStateOf(false) }
    suspend fun load() {
        // One that fails keeps what it showed: an open Change or More vaults sheet looks its agent up here.
        agents = model.accounts.associate { a -> a.id to runCatching { model.call { it.agents(a.id) } }.getOrElse { model.show(it); agents[a.id].orEmpty() } }
        loaded = true
    }
    // Vaults and agents both change when access is given or taken.
    val reload: suspend () -> Unit = { model.reload(); load() }
    LaunchedEffect(Unit) { load() }
    Screen(t("Agents"), onBack = { model.pop() }) { m ->
        LazyColumn(m.padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            item { Text(t("An agent is an account for a script or an AI assistant.\n\nIt reaches only the vaults you give it, and asks you here when it needs more."), color = P.muted) }
            if (!loaded) item { Loading() }
            model.accounts.forEach { a ->
                val owned = shareable(model, a.id)
                item { SectionTitle(if (model.accounts.size > 1) accountLabel(a.server, a.username) else t("Your agents")) }
                items(agents[a.id].orEmpty(), key = { a.id + it.name }) { ag ->
                    Card {
                        Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                Icon(Icons.Rounded.Memory, null, tint = P.accent, modifier = Modifier.size(20.dp))
                                Spacer(Modifier.size(8.dp))
                                Text(ag.name, color = P.fg, fontWeight = FontWeight.Medium, modifier = Modifier.weight(1f))
                                Switch(!ag.disabled, { if (!it) disabling = a.id to ag.name }, enabled = !ag.disabled)
                            }
                            // Its access per vault; one this account owns opens Change.
                            ag.access.forEach { x ->
                                val mine = !ag.disabled && owned.any { it.id == x.vaultId }
                                Row(
                                    (if (mine) Modifier.clickable { changing = Triple(a.id, ag.name, x.vaultId) }.heightIn(min = 48.dp) else Modifier).fillMaxWidth(),
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    Text(vaultName(x.vaultName) + " · " + lower(levelText(x.policy.contents)) + rest(x.policy, x.expires), color = P.muted, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f))
                                    if (mine) Icon(Icons.AutoMirrored.Rounded.KeyboardArrowRight, null, tint = P.muted)
                                }
                            }
                            Text(ag.lastActive?.let { t("Last active {date}", "date" to dateText(it.toLong() * 1000)) } ?: t("Not used yet"), color = P.muted, style = MaterialTheme.typography.bodySmall)
                            if (!ag.disabled && owned.any { v -> ag.access.none { it.vaultId == v.id } }) {
                                TextButton(onClick = { giving = a.id to ag.name }) { Text(t("Give access to more vaults")) }
                            }
                        }
                    }
                }
                item { TextButton(onClick = { creating = a.id }) { Icon(Icons.Rounded.Add, null); Spacer(Modifier.size(6.dp)); Text(t("New agent")) } }
            }
        }
    }
    creating?.let { acct -> NewAgentSheet(acct) { creating = null; model.act { load() } } }
    changing?.let { (acct, name, vault) ->
        val ag = agents[acct]?.firstOrNull { it.name == name }
        val x = ag?.access?.firstOrNull { it.vaultId == vault }
        if (ag == null || x == null) changing = null
        else ChangeAccessSheet(acct, ag, x, reload) { changing = null }
    }
    giving?.let { (acct, name) ->
        val ag = agents[acct]?.firstOrNull { it.name == name }
        val more = shareable(model, acct).filter { v -> ag?.access?.none { it.vaultId == v.id } == true }
        if (ag == null || more.isEmpty()) giving = null
        else MoreVaultsSheet(acct, ag, more, reload) { giving = null }
    }
    disabling?.let { (acct, name) ->
        AlertDialog(
            onDismissRequest = { disabling = null },
            title = { Text(t("Turn off {name}?", "name" to name)) },
            text = { Text(t("Its key stops working everywhere. This can't be undone; make a new agent if you need one again.")) },
            confirmButton = { TextButton(onClick = { disabling = null; model.act("agent/$acct/$name") { model.call { it.disableUser(acct, name) }; load() } }) { Text(t("Turn off"), color = P.danger) } },
            dismissButton = { TextButton(onClick = { disabling = null }) { Text(t("Cancel")) } },
        )
    }
}

private val NO_SHAREABLE_VAULT get() = t("Make another vault to share first.\n\nYour Account vault can't be shared: it holds the login for your Plaintext account.")
private fun alreadyInAll(name: String) = t("{name} already has access to every vault you can share.\n\nTo change what it can do, share that vault with it again from the vault's Members.", "name" to name)

/** The vaults an agent can be given: never Account, which holds this account's own login. */
private fun shareable(model: Model, account: String) = model.vaults.filter { it.accountId == account && it.role == Role.OWNER && !it.isAccount }

// What an agent may see and change in a vault (DESIGN "Agents"), in linux/src/agents.rs's words.
private fun seeName(c: AgentContents) = when (c) {
    AgentContents.NAMES -> t("Names only")
    AgentContents.USE -> t("Use without seeing")
    AgentContents.SEE -> t("See")
}
private fun seeHelp(c: AgentContents) = when (c) {
    AgentContents.NAMES -> t("Titles, usernames, websites, tags and field names")
    AgentContents.USE -> t("Secrets go into commands, never shown to it")
    AgentContents.SEE -> t("Everything, as someone who can view")
}
private fun changeName(c: AgentChanges) = when (c) {
    AgentChanges.NONE -> t("Nothing")
    AgentChanges.ADD -> t("Add new items")
    AgentChanges.EDIT -> t("Edit")
    AgentChanges.DELETE -> t("Edit and delete")
}
private fun changeHelp(c: AgentChanges) = when (c) {
    AgentChanges.NONE -> t("It can't change the vault")
    AgentChanges.ADD -> t("Never changes or deletes an item")
    AgentChanges.EDIT -> t("Changes and merges items, deletes none (merged copies go to Archive)")
    AgentChanges.DELETE -> t("Deleted items go to Recently Deleted")
}
private fun levelText(c: AgentContents) = when (c) {
    AgentContents.NAMES -> t("Names only")
    AgentContents.USE -> t("Uses without seeing")
    AgentContents.SEE -> t("Sees contents")
}

/** The summary after what it may see: " · adds items · tagged x · until …". */
private fun rest(p: AgentPolicy, expires: ULong?): String {
    var s = " · " + when (p.changes) {
        AgentChanges.NONE -> t("no changes")
        AgentChanges.ADD -> t("adds items")
        AgentChanges.EDIT -> t("edits")
        AgentChanges.DELETE -> t("edits and deletes")
    }
    if (p.tags.isNotEmpty()) s += " · " + t("tagged {tags}", "tags" to p.tags.joinToString(", "))
    if (p.ask) s += " · " + t("asks you first")
    if (p.compare && p.contents == AgentContents.NAMES) s += " · " + t("compares values")
    if (expires != null) {
        val d = "date" to dayText(expires.toLong())
        s += " · " + if (expires.toLong() * 1000 > System.currentTimeMillis()) t("until {date}", d) else t("expired {date}", d)
    }
    return s
}

/** What it may see and change in one vault, as it's being chosen: the tags as typed, split when used. */
private class Access(p: AgentPolicy) {
    var see by mutableStateOf(p.contents)
    var change by mutableStateOf(p.changes)
    var tags by mutableStateOf(p.tags.joinToString(", "))
    var ask by mutableStateOf(p.ask)
    var compare by mutableStateOf(p.compare && p.contents == AgentContents.NAMES)
    fun policy() = AgentPolicy(see, change, tags.split(',').map { it.trim() }.filter { it.isNotEmpty() }, ask, compare && see == AgentContents.NAMES)
}

/** A new grant's starting point: secrets used, never shown, nothing changed. An organizer sees names only. */
private fun start(organizer: Boolean) = Access(AgentPolicy(if (organizer) AgentContents.NAMES else AgentContents.USE, AgentChanges.NONE, emptyList(), false, false))

@Composable
private fun Help(text: String) = Text(text, color = P.muted, style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(horizontal = 12.dp))

@Composable
private fun AccessControls(a: Access, organizer: Boolean) {
    Column(Modifier.padding(bottom = 8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        // An organizer (#1551) sees names only whatever this says, so it can't be changed here.
        ChoiceRow(t("Can see"), a.see.ordinal, AgentContents.entries.map { it.ordinal to seeName(it) }, enabled = !organizer) {
            a.see = AgentContents.entries[it]
            // Only with names only: where it may use secrets, it could compare a value it chose with the others'.
            if (a.see != AgentContents.NAMES) a.compare = false
        }
        Help(seeHelp(a.see))
        ChoiceRow(t("Can change"), a.change.ordinal, AgentChanges.entries.map { it.ordinal to changeName(it) }) { a.change = AgentChanges.entries[it] }
        Help(changeHelp(a.change))
        Field(t("Only items tagged (optional)"), a.tags, { a.tags = it }, modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp))
        SwitchRow(t("Ask me first"), a.ask) { a.ask = it }
        Help(t("Each time it starts, it waits for you to allow it in your Inbox"))
        SwitchRow(t("Let it compare values"), a.compare, enabled = a.see == AgentContents.NAMES) { a.compare = it }
        Help(t("With names only, it sees fingerprints instead of values. It can tell which items share a password, never what it is."))
    }
}

/** [vaults], each with a switch: a ticked one is in [ticked] and shows what the agent may do there. */
@Composable
private fun VaultChecklist(vaults: List<VaultInfo>, ticked: MutableMap<String, Access>, organizer: Boolean) {
    Text(t("Vaults"), color = P.muted, style = MaterialTheme.typography.labelLarge)
    Text(t("Tick the vaults it may use, then choose what it may do in each."), color = P.muted, style = MaterialTheme.typography.bodySmall)
    vaults.forEach { v ->
        key(v.id) {
            Card {
                Column(Modifier.padding(vertical = 4.dp)) {
                    SwitchRow(vaultName(v.name), v.id in ticked) { if (it) ticked[v.id] = start(organizer) else ticked.remove(v.id) }
                    ticked[v.id]?.let { AccessControls(it, organizer) }
                }
            }
        }
    }
}

/** The ticked vaults of [vaults] and their access. */
private fun grants(vaults: List<VaultInfo>, ticked: Map<String, Access>) = vaults.mapNotNull { v -> ticked[v.id]?.let { VaultGrant(v.id, it.policy()) } }

/** An agent sheet: its title, then [content], scrolling; it stays up while [held]. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun AgentSheet(title: String, held: () -> Boolean, onDismiss: () -> Unit, content: @Composable () -> Unit) {
    ModalBottomSheet(onDismissRequest = { if (!held()) onDismiss() }, containerColor = P.bg, sheetState = heldSheetState(held)) {
        Column(Modifier.navigationBarsPadding().padding(horizontal = 20.dp).padding(bottom = 20.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(14.dp)) {
            Text(title, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold, color = P.fg)
            content()
        }
    }
}

/** Name → the vaults it may use, each with its access → expiry → the key, shown once. */
@Composable
private fun NewAgentSheet(account: String, onDismiss: () -> Unit) {
    val model = LocalContext.current.model
    val owned = shareable(model, account)
    var name by remember { mutableStateOf("") }
    val ticked = remember { mutableStateMapOf<String, Access>() }
    var expiry by remember { mutableStateOf(0L) }
    var key by remember { mutableStateOf<String?>(null) }
    var keyWarning by remember { mutableStateOf<String?>(null) }
    // Names only in every vault: it gets the locked-down way to run it.
    var blind by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val server = model.account(account)?.server ?: ""
    // Not while creating: the key it makes is shown only once.
    AgentSheet(t("New agent"), { key != null || busy }, onDismiss) {
        val k = key
        if (k != null) {
            Text(t("Agent key"), color = P.muted, style = MaterialTheme.typography.labelLarge)
            CodeBlock(k, style = MaterialTheme.typography.bodyMedium.copy(textDirection = TextDirection.ContentOrLtr))
            SecondaryButton(t("Copy"), { model.copy(k, t("Agent key")) })
            keyWarning?.let { Note(it) }
            Text(t("This is the only time it's shown. Store it where the agent runs; anyone with it acts as {name}.", "name" to name.lowercase()), color = P.muted, style = MaterialTheme.typography.bodySmall)
            Text(t("Use it"), color = P.muted, style = MaterialTheme.typography.labelLarge)
            val code = if (blind) "export PLAINTEXT_SERVER=$server\nexport PLAINTEXT_AGENT_KEY=…\nclaude -p \"Tidy up my vaults\" --tools \"\" \\\n  --strict-mcp-config --allowedTools mcp__plaintext \\\n  --mcp-config '{\"mcpServers\":{\"plaintext\":{\"command\":\"plaintext\",\"args\":[\"mcp\"]}}}'"
                else "PLAINTEXT_SERVER=$server PLAINTEXT_AGENT_KEY=… API_TOKEN=\"pt://Vault/Item/password\" plaintext run -- ./deploy.sh"
            CodeBlock(code, style = MaterialTheme.typography.bodySmall.copy(textDirection = TextDirection.ContentOrLtr))
            Text(
                if (blind) t("It sees names only, so give the assistant only the Plaintext MCP server (command plaintext, argument mcp, with the first two variables), as above.\n\nGive it no shell or file access: with a shell it could use the key to read contents.")
                else t("For an AI assistant, add the MCP server: command plaintext, argument mcp, with the first two variables."),
                color = P.muted, style = MaterialTheme.typography.bodySmall,
            )
            PrimaryButton(t("Done"), onDismiss)
        } else {
            Field(t("Name"), name, { name = it.lowercase() }, kind = Input.Username, placeholder = "deploy-bot")
            if (owned.isEmpty()) Text(NO_SHAREABLE_VAULT, color = P.muted) else VaultChecklist(owned, ticked, false)
            Text(t("Expires"), color = P.muted, style = MaterialTheme.typography.labelLarge)
            ExpiryPicker(expiry) { expiry = it }
            Enforced()
            ErrorNote(error)
            PrimaryButton(t("Create"), {
                busy = true
                error = null
                val (n, g) = name to grants(owned, ticked)
                model.act {
                    try {
                        val made = model.call { it.createAgentWith(account, n, g, expiresAt(expiry)) }
                        keyWarning = made.warning?.let { t(it) }
                        blind = g.all { it.policy.contents == AgentContents.NAMES }
                        key = made.key
                        model.reload()
                    } catch (e: Exception) { error = errorText(e) } finally { busy = false }
                }
            }, enabled = validUsername(name) && owned.any { it.id in ticked }, busy = busy)
        }
    }
}

/** What's enforced and what's only kept by Plaintext's tools, in short paragraphs. */
@Composable
private fun Enforced() {
    listOf(
        t("Keys and the server enforce which vaults it's in, what it may change, Add new items only, and Ask me first."),
        t("What it may see, comparing values and tag limits hold only in Plaintext's own tools. Its key opens each whole vault, so code of its own could read everything there."),
        t("With code of its own, an agent that may change a vault could also make items vanish from it, as anyone who may change it can."),
    ).forEach { Text(it, color = P.muted, style = MaterialTheme.typography.bodySmall) }
}

/** Change what an agent may do in one vault, or take the vault away. */
@Composable
private fun ChangeAccessSheet(account: String, ag: AgentInfo, x: AgentAccess, reload: suspend () -> Unit, onDismiss: () -> Unit) {
    val model = LocalContext.current.model
    val a = remember { Access(if (ag.organizer) x.policy.copy(contents = AgentContents.NAMES) else x.policy) }
    val was = remember { a.policy() }
    // Its expiry first ("Until …") when it has one, kept as it is (-1), then the usual choices.
    val options = x.expires?.let { listOf(-1L to t("Until {date}", "date" to dayText(it.toLong()))) }.orEmpty() + expiries()
    val first = if (x.expires != null) -1L else 0L
    var expiry by remember { mutableStateOf(first) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var taking by remember { mutableStateOf(false) }
    val vault = vaultName(x.vaultName)
    AgentSheet(t("{name} in {vault}", "name" to ag.name, "vault" to vault), { busy }, onDismiss) {
        Card { Column(Modifier.padding(vertical = 4.dp)) { AccessControls(a, ag.organizer) } }
        Text(t("Expires"), color = P.muted, style = MaterialTheme.typography.labelLarge)
        ExpiryPicker(expiry, options) { expiry = it }
        Text(t("Taking away all its changes gives the vault a new key, as when someone is removed."), color = P.muted, style = MaterialTheme.typography.bodySmall)
        ErrorNote(error)
        PrimaryButton(t("Save"), {
            busy = true
            error = null
            val (p, until) = a.policy() to (if (expiry == -1L) x.expires else expiresAt(expiry))
            model.act {
                try {
                    model.call { it.setAgentAccess(account, x.vaultId, ag.name, p, until) }
                    model.flash(t("Changed what {name} may do", "name" to ag.name))
                    onDismiss()
                } catch (e: Exception) { error = errorText(e) } finally { busy = false }
                reload()
            }
        }, enabled = a.policy() != was || expiry != first, busy = busy)
        TextButton(onClick = { taking = true }, enabled = !busy, modifier = Modifier.fillMaxWidth()) { Text(t("Take {vault} away", "vault" to vault), color = P.danger) }
    }
    if (taking) AlertDialog(
        onDismissRequest = { taking = false },
        title = { Text(t("Take {vault} away from {name}?", "vault" to vault, "name" to ag.name)) },
        text = { Text(t("The vault gets a new key, so its key can't open anything added from now on.")) },
        confirmButton = {
            TextButton(onClick = {
                taking = false
                onDismiss()
                model.act("agent/$account/${ag.name}") {
                    model.call { it.revoke(account, x.vaultId, ag.name) }
                    model.flash(t("Took {vault} away from {name}", "vault" to vault, "name" to ag.name))
                    reload()
                }
            }) { Text(t("Take away"), color = P.danger) }
        },
        dismissButton = { TextButton(onClick = { taking = false }) { Text(t("Cancel")) } },
    )
}

/** More vaults for an agent: the same checklist as New agent's. */
@Composable
private fun MoreVaultsSheet(account: String, ag: AgentInfo, vaults: List<VaultInfo>, reload: suspend () -> Unit, onDismiss: () -> Unit) {
    val model = LocalContext.current.model
    val ticked = remember { mutableStateMapOf<String, Access>() }
    var expiry by remember { mutableStateOf(0L) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    AgentSheet(t("More vaults for {name}", "name" to ag.name), { busy }, onDismiss) {
        VaultChecklist(vaults, ticked, ag.organizer)
        Text(t("Expires"), color = P.muted, style = MaterialTheme.typography.labelLarge)
        ExpiryPicker(expiry) { expiry = it }
        ErrorNote(error)
        PrimaryButton(t("Give access"), {
            busy = true
            error = null
            val (g, until) = grants(vaults, ticked) to expiresAt(expiry)
            model.act {
                try {
                    g.forEach { v -> model.call { it.setAgentAccess(account, v.vaultId, ag.name, v.policy, until) } }
                    model.flash(t("Gave {name} more vaults", "name" to ag.name))
                    onDismiss()
                } catch (e: Exception) { error = errorText(e) } finally { busy = false }
                // Also after a failure: the vaults given before it drop out of the list.
                reload()
            }
        }, enabled = vaults.any { it.id in ticked }, busy = busy)
    }
}

// ---------- Watchtower ----------

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun WatchtowerScreen() {
    val context = LocalContext.current
    val model = context.model
    var breachCheck by remember { mutableStateOf(model.vault.breachCheck) }
    var checking by remember { mutableStateOf(false) }
    // A check that didn't finish: its count would be wrong, so the card says so instead.
    var breachError by remember { mutableStateOf<String?>(null) }
    fun items(f: Finding) = model.watch.filter { f in it.findings }
    val breached = model.core.items(null, null, "", false).filter { model.breached[it.ref.key] != null }
    val breachKnown = breachCheck && !checking && breachError == null
    fun check() {
        if (checking) return
        checking = true
        breachError = null
        model.act {
            try { model.runBreachCheck() } catch (e: Exception) { breachError = errorText(e) } finally { checking = false }
            // Turned off while it ran.
            if (!model.vault.breachCheck) model.breached = emptyMap()
        }
    }
    LaunchedEffect(Unit) { if (breachCheck && model.breached.isEmpty()) check() }
    // Leaving for the site can lock the app, so the new password goes into the item's history first (the current
    // one stays as it is): a lock can't lose it.
    fun fix(w: WatchItem) {
        if ("fix" in model.running) return
        val ref = ItemRef(w.accountId, w.vaultId, w.id)
        val data = runCatching { model.core.item(ref.account, ref.vault, ref.item) }.getOrNull() ?: return
        data.password = generatePassword(Recipe.Random(20u, true, true))
        model.act("fix") {
            model.call { it.keepPassword(ref.account, ref.vault, ref.item, data.password) }
            if (model.locked) return@act
            model.reload()
            model.push(Route.Edit(ref.account, ref.vault, ref.item, data))
            data.urls.firstOrNull()?.let { openUrl(context, it) }
        }
    }
    fun canEdit(w: WatchItem) = model.vault(w.accountId, w.vaultId)?.role.let { it != null && it != Role.READER }
    Column(Modifier.fillMaxSize()) {
        TabTitle(t("Watchtower"))
        LazyColumn(Modifier.fillMaxSize().padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            item {
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp), maxItemsInEachRow = 3) {
                    Stat(t("Weak"), items(Finding.WEAK).size, Modifier.weight(1f))
                    Stat(t("Reused"), items(Finding.REUSED).size, Modifier.weight(1f))
                    Stat(t("Breached"), if (breachKnown) breached.size else null, Modifier.weight(1f))
                    Stat(t("Unsecured"), items(Finding.UNSECURED).size, Modifier.weight(1f))
                    Stat(t("No 2FA"), items(Finding.NO_TWO_FACTOR).size, Modifier.weight(1f))
                }
            }
            item {
                Card {
                    Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text(t("Check for breached passwords"), color = P.fg, modifier = Modifier.weight(1f))
                            // An app-wide setting: see [Model.restricted].
                            Switch(breachCheck, enabled = !model.restricted, onCheckedChange = { on -> breachCheck = on; model.vault.breachCheck = on; if (on) check() else { breachError = null; model.breached = emptyMap() } })
                        }
                        if (checking) Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp); Text(t("Checking…"), color = P.muted)
                        }
                        breachError?.takeIf { breachCheck && !checking }?.let {
                            ErrorNote(it)
                            TextButton(onClick = ::check) { Text(t("Try again")) }
                        }
                        Text(t("Plaintext asks Have I Been Pwned about each password. Only the first 5 characters of its hash leave this device, never the password."), color = P.muted, style = MaterialTheme.typography.bodySmall)
                    }
                }
            }
            if (model.watch.isEmpty() && breached.isEmpty() && (!breachCheck || breachKnown)) item {
                Row(Modifier.padding(vertical = 16.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Icon(Icons.Rounded.Shield, null, tint = P.accent); Text(t("Nothing to fix. Nice."), color = P.accent)
                }
            }
            // Title, items, and each one's button.
            val groups = listOf(
                Triple(t("Breached"), breached.map { s -> WatchItem(s.accountId, s.vaultId, s.id, s.title, t("Seen in {n} breaches", "n" to (model.breached[s.ref.key] ?: 0uL).toLong()), emptyList(), 0u) }, WatchAct.Change),
                Triple(t("Weak passwords"), items(Finding.WEAK), WatchAct.Change),
                Triple(t("Reused passwords"), items(Finding.REUSED), WatchAct.Change),
                Triple(t("Unsecured websites"), items(Finding.UNSECURED), WatchAct.None),
                Triple(t("Two-factor available"), items(Finding.NO_TWO_FACTOR), WatchAct.Dismiss),
                Triple(t("Dismissed"), model.dismissed, WatchAct.ShowAgain),
            )
            groups.forEach { (title, list, act) ->
                if (list.isEmpty()) return@forEach
                item { SectionTitle(title) }
                items(list, key = { title + it.accountId + it.vaultId + it.id }) { w ->
                    Row(
                        Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(P.surface)
                            .clickable { model.open(Route.Item(ItemRef(w.accountId, w.vaultId, w.id))) }.heightIn(min = 60.dp).padding(horizontal = 12.dp),
                        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        Monogram(w.title, 34)
                        Column(Modifier.weight(1f)) {
                            Text(w.title.ifEmpty { t("Untitled") }, color = P.fg, style = MaterialTheme.typography.bodyLarge.copy(textDirection = TextDirection.Content))
                            Text(if (w.reusedWith > 0u && act == WatchAct.Change) t("Used in {n} other items", "n" to w.reusedWith.toLong()) else w.subtitle, color = P.muted, style = MaterialTheme.typography.bodySmall.copy(textDirection = TextDirection.ContentOrLtr))
                        }
                        if (canEdit(w)) when (act) {
                            WatchAct.Change -> TextButton(onClick = { fix(w) }) { Text(t("Change")) }
                            WatchAct.Dismiss, WatchAct.ShowAgain -> {
                                val off = act == WatchAct.Dismiss
                                val name = w.title.ifEmpty { t("Untitled") }
                                // The visible text stays the button's name; the action says which item it's for.
                                val label = if (off) t("Stop suggesting two-factor for {title}", "title" to name) else t("Suggest two-factor for {title} again", "title" to name)
                                TextButton(
                                    onClick = { model.dismissTwoFactor(ItemRef(w.accountId, w.vaultId, w.id), w.title, off) },
                                    enabled = "dismiss/${w.accountId}/${w.vaultId}/${w.id}" !in model.running,
                                    modifier = Modifier.semantics { onClick(label = label, action = null) },
                                ) { Text(if (off) t("Dismiss") else t("Show again")) }
                            }
                            WatchAct.None -> {}
                        }
                    }
                }
            }
        }
    }
}

/** What a Watchtower row's button does: a new password, or two-factor no longer (or again) suggested. */
private enum class WatchAct { None, Change, Dismiss, ShowAgain }

@Composable
private fun Stat(label: String, n: Int?, modifier: Modifier) {
    Column(
        modifier.widthIn(min = 96.dp).clip(RoundedCornerShape(12.dp)).background(P.surface).heightIn(min = 64.dp).padding(8.dp),
        horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center,
    ) {
        Text(n?.toString() ?: "–", style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold, color = if ((n ?: 0) > 0) P.warn else P.fg)
        // Hyphenated: a long word ("Скомпрометированные") would otherwise break anywhere in a narrow tile.
        Text(label, style = MaterialTheme.typography.labelMedium.copy(hyphens = Hyphens.Auto, lineBreak = LineBreak.Paragraph), color = P.muted, textAlign = TextAlign.Center)
    }
}
