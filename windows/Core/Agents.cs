using uniffi.plaintext_ffi;

namespace Plaintext;

/// <summary>
/// Agents' state: each account's sessions waiting at a vault set to Ask me first (the Inbox's approvals), read with
/// every sync and every 30 seconds while unlocked, and the agent page's work that isn't drawing (UI.md "Agents").
/// </summary>
internal sealed partial class Model
{
    readonly Dictionary<string, AgentApproval[]> approvals = [];
    DateTime approvalsRead;

    /// <summary>An unlocked account's agent sessions waiting for an answer, as last read.</summary>
    public AgentApproval[] Approvals(string account) => approvals.GetValueOrDefault(account) ?? [];

    /// <summary>A session not seen waiting before: the window shows a Windows notification that opens the Inbox.</summary>
    public event Action<AgentApproval>? NewApproval;

    /// <summary>
    /// An agent's session waits for its owner while the window may be closed to the notification area (the app syncs
    /// when it comes to the front): read the requests every 30 seconds while unlocked, one small request per account.
    /// </summary>
    async void PollApprovals()
    {
        if (Locked || Accounts.Length == 0 || DateTime.UtcNow - approvalsRead < TimeSpan.FromSeconds(29)) return;
        approvalsRead = DateTime.UtcNow;
        var e = epoch;
        var ids = Accounts.Select(a => a.Id).ToArray();
        var read = await Task.Run(() => ids.Select(id =>
        {
            try { return (id, (AgentApproval[]?)Core.Approvals(id)); }
            catch (Exception) { return (id, null); } // kept as it was until a read works
        }).ToArray());
        if (epoch != e || Locked) return;
        foreach (var (id, l) in read)
            if (l != null && Known.Any(k => k.Id == id)) SetApprovals(id, [.. l.Where(x => !droppedInbox.Contains(x.Id))]);
    }

    /// <summary>An account's waiting sessions as just read: a new one is also a Windows notification.</summary>
    internal void SetApprovals(string account, AgentApproval[] now)
    {
        var was = Approvals(account);
        approvals[account] = now;
        if (was.SequenceEqual(now)) return; // a vault name that arrived later redraws too
        foreach (var a in now.Where(a => was.All(w => w.Id != a.Id))) NewApproval?.Invoke(a);
        Notify();
    }

    /// <summary>
    /// Answered here (<paramref name="answered"/>), or found gone: off the Inbox now, not after the next read. One found
    /// gone may come back, as the same request, while the agent still asks.
    /// </summary>
    public void DropApproval(string account, string id, bool answered)
    {
        if (answered) droppedInbox.Add(id);
        SetApprovals(account, [.. Approvals(account).Where(x => x.Id != id)]);
    }

    /// <summary>
    /// Allow (for that session, up to 12 hours) or turn down a waiting session. False when it wasn't waiting any more
    /// (the session ended, or it asked again): read again, it isn't there.
    /// </summary>
    public async Task<bool> AnswerApproval(string account, string id, bool allow)
    {
        try { await Call(c => c.AnswerApproval(account, id, allow)); }
        catch (PlaintextException x) when (x is not PlaintextException.Network and not PlaintextException.Locked)
        {
            AgentApproval[]? now = null;
            try { now = await Call(c => c.Approvals(account)); } catch (Exception) { }
            if (now == null || now.Any(a => a.Id == id)) throw;
            DropApproval(account, id, answered: false);
            return false;
        }
        DropApproval(account, id, answered: true);
        return true;
    }

    /// <summary>Work a lock cut short whose result can't be shown now: warned at the next unlock of <paramref name="account"/>, or now if that came already.</summary>
    public void AfterUnlock(string account, string text)
    {
        if (Locked || Account(account) == null) heldWarning = (account, text);
        else Warn(text);
    }

    /// <summary>
    /// Remove agent: off first, so its key stops working at once whatever happens to the rest, then out of each of
    /// <paramref name="vaults"/> (the ones this account manages), each tried even if one fails. The names of those that
    /// failed, so Remove can simply be tried again.
    /// </summary>
    public async Task<string[]> RemoveAgent(string account, string name, bool off, (string Id, string Name)[] vaults)
    {
        if (!off) await Call(c => c.DisableUser(account, name));
        var failed = new List<string>();
        foreach (var (id, vault) in vaults)
        {
            try { await Call(c => c.Revoke(account, id, name)); }
            catch (Exception) { failed.Add(vault); }
        }
        return [.. failed];
    }

    /// <summary>Agents worth a row: one removed (turned off, with no vault left) is gone for good.</summary>
    public static AgentInfo[] Listed(AgentInfo[] agents) => [.. agents.Where(a => !(a.Disabled && a.Access.Length == 0))];

    /// <summary>
    /// The agent page's activity: the first page (read again with the agents) and then what Load more brought, older
    /// than its last event, without repeats; and whether still more waits.
    /// </summary>
    public static (AgentEvent[] Events, bool More) Activity(AgentInfo a, AgentEvent[] older, bool olderMore)
    {
        var end = a.Activity.Length > 0 ? a.Activity[^1].Seq : ulong.MaxValue;
        return ([.. a.Activity, .. older.Where(e => e.Seq < end)], older.Length == 0 ? a.MoreActivity : olderMore);
    }

    /// <summary>A new vault's access for an agent: secrets used, never shown, nothing changed.</summary>
    public static AgentPolicy StartPolicy => new(AgentContents.Use, AgentChanges.None, [], false, false);

    /// <summary>Tags as typed ("ci, prod"): trimmed, without empty ones.</summary>
    public static string[] TypedTags(string typed) => [.. typed.Split(',').Select(t => t.Trim()).Where(t => t.Length > 0)];

    /// <summary>Two policies the same (a record's tag array compares by reference).</summary>
    public static bool Same(AgentPolicy a, AgentPolicy b) => a with { Tags = [] } == b with { Tags = [] } && a.Tags.SequenceEqual(b.Tags);
}

internal static partial class Text
{
    /// <summary>Can see's choices, and a line on each.</summary>
    public static readonly string[] See = [/* i18n */ "Names only", /* i18n */ "Use without seeing", /* i18n */ "See"];
    public static readonly string[] SeeHelp = [/* i18n */ "Titles, usernames, websites, tags and field names", /* i18n */ "Secrets go into commands, never shown to it", /* i18n */ "Everything, as someone who can view"];
    /// <summary>Can change's choices, and a line on each.</summary>
    public static readonly string[] Changes = [/* i18n */ "Nothing", /* i18n */ "Add new items", /* i18n */ "Edit", /* i18n */ "Edit and delete"];
    public static readonly string[] ChangesHelp =
    [
        /* i18n */ "It can't change the vault",
        /* i18n */ "Never changes or deletes an item",
        /* i18n */ "Changes and merges items, deletes none (merged copies go to Archive)",
        /* i18n */ "Deleted items go to Recently Deleted",
    ];

    /// <summary>What enforces what (DESIGN "Agents"), in short paragraphs, where an agent is made and on its page.</summary>
    public static readonly string[] Enforced =
    [
        /* i18n */ "Keys and the server enforce which vaults it's in, what it may change, Add new items only, and Ask me first.",
        /* i18n */ "What it may see, comparing values and tag limits hold only in Plaintext's own tools. Its key opens each whole vault, so code of its own could read everything there.",
        /* i18n */ "With code of its own, an agent that may change a vault could also make items vanish from it, as anyone who may change it can.",
    ];

    /// <summary>What an agent (or a child agent) sees, in the agent page's words.</summary>
    public static string Level(AgentContents c) => c switch
    {
        AgentContents.Names => L("Names only"),
        AgentContents.Use => L("Uses without seeing"),
        _ => L("Sees contents"),
    };

    /// <summary>
    /// "Names only · adds items", with the expiry; on the agent's page (<paramref name="tagLine"/>) its tags on a line
    /// of their own. As the core's agent_policy_summary says it, which is English only, in the app's language.
    /// </summary>
    public static string Policy(AgentPolicy p, ulong? expires, bool tagLine) => Level(p.Contents) + PolicyRest(p, expires, tagLine);

    /// <summary>The summary after what it may see: " · adds items · tagged x".</summary>
    public static string PolicyRest(AgentPolicy p, ulong? expires, bool tagLine)
    {
        var s = " · " + p.Changes switch
        {
            AgentChanges.None => L("no changes"),
            AgentChanges.Add => L("adds items"),
            AgentChanges.Edit => L("edits"),
            _ => L("edits and deletes"),
        };
        if (p.Tags.Length > 0)
        {
            var tags = string.Join(", ", p.Tags);
            s += tagLine ? "\n" + Lf("Only items tagged {tags}", ("tags", tags)) : " · " + Lf("tagged {tags}", ("tags", tags));
        }
        if (p.Ask) s += " · " + L("asks you first");
        if (p.Compare && p.Contents == AgentContents.Names) s += " · " + L("compares values");
        if (expires is ulong e) s += " · " + Lf("until {date}", ("date", Day(e)));
        return s;
    }

    /// <summary>"Last used …", or "Not used yet".</summary>
    public static string LastUsed(ulong? seconds) => seconds is ulong s ? Lf("Last used {date}", ("date", When(s))) : L("Not used yet");
}
