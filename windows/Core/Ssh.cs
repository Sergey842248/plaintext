using System.Text.Json;
using static Plaintext.L10n;
using uniffi.plaintext_ffi;

namespace Plaintext;

/// <summary>
/// The SSH agent's settings, kept as JSON in plaintext.json. <see cref="Approval"/> is "once", "never", or "" for every
/// time; <see cref="Off"/> holds the keys turned off, by fingerprint; <see cref="Sig"/> is what makes both count (<c>SshSettings.Sig</c>).
/// </summary>
internal sealed record SshChoices(bool On = false, string Approval = "", string[]? Off = null, string Sig = "")
{
    public static SshApproval Of(string approval) => approval == "once" ? SshApproval.Once : approval == "never" ? SshApproval.Never : SshApproval.Always;
    public SshSettings Signed => new(Of(Approval), Off ?? [], Sig);
}

/// <summary>
/// The SSH agent (DESIGN "The SSH agent"): <c>ssh</c>, <c>git</c> and other programs of this user get signatures from the
/// vaults' SSH keys over the pipe the app listens on (App/SshPipe.cs). Which keys there are, when to ask and every
/// signature are the shared Rust's (ffi/src/ssh_agent.rs), on the pipe's threads; here are its settings, and the unlock
/// and the questions it brings up, which <see cref="Clients"/> asks on the UI thread (<paramref name="onUi"/>).
/// </summary>
internal sealed class SshService(Model model, Clients clients, Func<Action, bool> onUi) : SshPrompts
{
    const string Key = "sshAgent";

    public SshChoices Choices
    {
        get
        {
            try { return model.Store.Raw(Key) is string s ? JsonSerializer.Deserialize<SshChoices>(s) ?? new() : new(); }
            catch (JsonException) { return new(); }
        }
    }

    /// <summary>What answers while it's on.</summary>
    public SshAgent? Agent { get; private set; }

    /// <summary>The agent as the settings have it: answering or not, with these keys and this approval.</summary>
    public void Apply()
    {
        var c = Choices;
        if (!c.On)
        {
            Agent?.Stop();
            Agent = null;
        }
        else if (Agent != null) Agent.SetSettings(c.Signed);
        else Agent = new SshAgent(model.Core, c.Signed, this);
    }

    void Save(SshChoices c) => model.Store.SetRaw(Key, JsonSerializer.Serialize(c));

    /// <summary>Either way back to asking every time: a "never" kept while it's off is one another program could turn on.</summary>
    public void Turn(bool on)
    {
        Save(new(On: on, Off: Choices.Off));
        Apply();
    }

    /// <summary>A change to what's signed: when to ask, or which keys.</summary>
    public async Task Choose(Func<SshChoices, SshChoices> change)
    {
        // Kept at once, so two quick changes don't lose one.
        var next = change(Choices);
        Save(next);
        // In force at once: until it's signed below, it asks every time.
        Apply();
        SshSettings signed;
        try { signed = await model.Call(c => c.SshSettings(SshChoices.Of(next.Approval), next.Off ?? [])); }
        catch (PlaintextException) { return; } // locked meanwhile
        var now = Choices;
        // Changed again meanwhile: that change signs its own.
        if (now.Approval == next.Approval && (now.Off ?? []).SequenceEqual(next.Off ?? [])) Save(now with { Off = signed.Off, Sig = signed.Sig });
        Apply();
    }

    // ----- The agent's side of the app, on the pipe's threads: each question goes to the UI thread, and waits -----

    public bool Unlock() => Wait(clients.SshUnlock);
    public bool Allow(SshAsk ask) => Wait(() => clients.SshAllow(ask));

    bool Wait(Func<Task<bool>> ask)
    {
        var done = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        var asked = onUi(async () =>
        {
            try { done.SetResult(await ask()); }
            catch (Exception) { done.SetResult(false); }
        });
        return asked && done.Task.GetAwaiter().GetResult();
    }

    public static string Question(SshAsk a)
    {
        (string, object?)[] vars = [("program", a.Program), ("key", a.Key), ("user", a.User)];
        // Windows doesn't always say which program it is.
        if (a.Program.Length == 0)
            return a.User != null ? Lf("Sign in as {user} with your SSH key “{key}”?", vars)
                : a.Namespace == "git" ? Lf("Sign a Git commit or tag with your SSH key “{key}”?", vars)
                : Lf("Use your SSH key “{key}”?", vars);
        return a.User != null ? Lf("Let {program} sign in as {user} with your SSH key “{key}”?", vars)
            : a.Namespace == "git" ? Lf("Let {program} sign a Git commit or tag with your SSH key “{key}”?", vars)
            : Lf("Let {program} use your SSH key “{key}”?", vars);
    }

    /// <summary>Under the question.</summary>
    public static string? Detail(SshAsk a) => a.Forwarded
        ? L("A server you're connected to is asking, through agent forwarding. Allow it only if you just started something there that needs this key.") : null;
}
