using System.Buffers.Binary;
using System.IO.Pipes;
using System.Runtime.InteropServices;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.Win32.SafeHandles;
using uniffi.plaintext_ffi;
using static Plaintext.Ui;

namespace Plaintext;

/// <summary>
/// The SSH agent's pipe (DESIGN "The SSH agent"), while it's on in Settings: the one Windows' own ssh looks for, made as
/// the browsers' and the CLI's is (<see cref="ClientPipe.Serve"/>). Each message is a big-endian u32 length and its
/// bytes, and the shared Rust answers it.
/// </summary>
sealed class SshPipe
{
    const string PipeName = "openssh-ssh-agent";
    /// <summary>As client/src/ssh.rs takes them.</summary>
    const int MaxMessage = 256 * 1024;

    readonly MainWindow window;
    public readonly SshService Service;
    CancellationTokenSource? listening;
    Task last = Task.CompletedTask;

    /// <summary>Another program has the pipe: usually Windows' OpenSSH Authentication Agent service.</summary>
    public bool Taken { get; private set; }

    public SshPipe(MainWindow window, Clients clients)
    {
        this.window = window;
        Service = new SshService(window.Model, clients, a => window.DispatcherQueue.TryEnqueue(() => a()));
        Service.Apply();
        Listen();
    }

    public void Turn(bool on)
    {
        Service.Turn(on);
        Listen();
    }

    void Listen()
    {
        if (Service.Agent == null)
        {
            listening?.Cancel();
            listening = null;
            Taken = false;
        }
        else if (listening == null)
        {
            var stop = (listening = new CancellationTokenSource()).Token;
            var agent = Service.Agent;
            // After the last one let the pipe go, when it's turned off and on again.
            last = last.ContinueWith(_ => ClientPipe.Serve(PipeName, p => Talk(p, agent, stop), held => window.DispatcherQueue.TryEnqueue(() =>
            {
                if (stop.IsCancellationRequested || Taken == !held) return;
                Taken = !held;
                // Settings show it, which the lock screen covers; and as the app starts, its window can't be drawn again yet.
                if (!window.Model.Locked) window.Model.Notify();
            }), stop), TaskScheduler.Default).Unwrap();
        }
    }

    /// <summary>Clients connected now: more than 64 are closed unanswered, as on the other systems.</summary>
    static int clients;

    static async Task Talk(NamedPipeServerStream pipe, SshAgent agent, CancellationToken stop)
    {
        using var _ = pipe;
        try
        {
            if (Interlocked.Increment(ref clients) > 64) return;
            using var client = agent.Client(Program(pipe.SafePipeHandle));
            var len = new byte[4];
            while (true)
            {
                // Open for as long as its program likes: a forwarded connection stays for its whole session.
                await pipe.ReadExactlyAsync(len, stop);
                var n = BinaryPrimitives.ReadInt32BigEndian(len);
                if (n < 0 || n > MaxMessage) return;
                var message = new byte[n];
                await pipe.ReadExactlyAsync(message, stop);
                // It waits for the person where it has to ask.
                var asked = Task.Factory.StartNew(() => client.Answer(message), stop, TaskCreationOptions.LongRunning, TaskScheduler.Default);
                while (await Task.WhenAny(asked, Task.Delay(500)) != asked)
                    if (!PeekNamedPipe(pipe.SafePipeHandle, 0, 0, 0, 0, 0)) client.Left();
                var answer = await asked;
                var size = new byte[4];
                BinaryPrimitives.WriteInt32BigEndian(size, answer.Length);
                await pipe.WriteAsync((byte[])[.. size, .. answer], stop);
                await pipe.FlushAsync(stop);
            }
        }
        catch (Exception) { /* the client went away, or the agent was turned off */ }
        finally { Interlocked.Decrement(ref clients); }
    }

    /// <summary>The program at the other end, by its file's name; empty when Windows doesn't say.</summary>
    static string Program(SafePipeHandle pipe)
    {
        try
        {
            if (!GetNamedPipeClientProcessId(pipe, out var pid)) return "";
            using var p = System.Diagnostics.Process.GetProcessById((int)pid);
            return p.ProcessName;
        }
        catch (Exception) { return ""; }
    }

    [DllImport("kernel32.dll")] static extern bool GetNamedPipeClientProcessId(SafePipeHandle pipe, out uint pid);
    [DllImport("kernel32.dll")] static extern bool PeekNamedPipe(SafePipeHandle pipe, nint buffer, uint size, nint read, nint available, nint left);

    // ----- Settings -----

    static readonly string[] Approvals = ["", "once", "never"];

    /// <summary>Settings → SSH agent: on or off, when it asks, the keys, and how to point ssh and Git at it.</summary>
    public void Settings(StackPanel col, Action build)
    {
        var model = window.Model;
        var on = Service.Choices.On;
        col.Children.Add(Label(L("SSH agent")).Also(l => l.Margin = new Thickness(0, 16, 0, 0)));
        col.Children.Add(Muted(L("ssh, git and other programs can sign in with the SSH keys in your vaults. The private keys never leave Plaintext."), 12));
        var use = new ToggleSwitch { Header = L("Use Plaintext as the SSH agent"), IsOn = on, OnContent = L("On"), OffContent = L("Off") };
        use.Toggled += (_, _) => { Turn(use.IsOn); build(); };
        col.Children.Add(use);
        if (!on) return;
        if (Taken) col.Children.Add(ErrorNote(L("Another SSH agent is running, usually Windows' OpenSSH Authentication Agent service. In Windows' Services, stop it and set its Startup type to Disabled. Plaintext takes over by itself.")));
        var ask = new ComboBox { Header = L("Ask before a key is used"), ItemsSource = new[] { L("Every time"), L("Once per key, until Plaintext locks"), L("Never ask") }, MinWidth = 220 };
        ask.SelectedIndex = Math.Max(0, Array.IndexOf(Approvals, Service.Choices.Approval));
        ask.SelectionChanged += (_, _) => { if (ask.SelectedIndex >= 0) { var a = Approvals[ask.SelectedIndex]; _ = Service.Choose(c => c with { Approval = a }); } };
        col.Children.Add(ask);
        col.Children.Add(Muted(L("What a server you're connected to asks for, through agent forwarding, always asks."), 12));

        var count = Muted("", 12);
        var keys = Col(12);
        col.Children.Add(Section(Col(0, T(L("Keys")), count), keys));
        _ = Fill(model, keys, count);
        col.Children.Add(Section(T(L("Set up ssh and git")), Col(12,
            Muted(L("Windows' own ssh uses Plaintext by itself."), 12),
            Line(model, L("For Git, so it uses Windows' own ssh:"), "git config --global core.sshCommand C:/Windows/System32/OpenSSH/ssh.exe"),
            Line(model, L("For signing Git commits:"), "git config --global gpg.ssh.program C:/Windows/System32/OpenSSH/ssh-keygen.exe"),
            Line(model, L("For Git in WSL:"), "git config --global core.sshCommand /mnt/c/Windows/System32/OpenSSH/ssh.exe"))));
    }

    static Expander Section(UIElement header, UIElement content) => new()
    {
        Header = header, Content = content, HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Stretch,
    };

    /// <summary>A key per row: on or off, what it is, and its public half to copy.</summary>
    async Task Fill(Model model, StackPanel list, TextBlock count)
    {
        var keys = await model.Call(c => c.SshKeys());
        var usable = keys.Where(k => k.Problem == null).ToArray();
        void Count()
        {
            var off = Service.Choices.Off ?? [];
            var on = usable.Count(k => !off.Contains(k.Fingerprint));
            count.Text = usable.Length == 0 ? L("No SSH keys yet. Save one in an SSH Key item.")
                : on > 5 ? L("Servers often stop after about 6 keys. Turn off the ones you don't use on this computer.")
                : Lf("{on} of {all} on", ("on", on), ("all", usable.Length));
        }
        Count();
        foreach (var k in keys)
        {
            var name = Col(0, T(k.Title), Muted(k.Problem is string p ? Lookup(p) : $"{k.Algorithm}\n{k.Fingerprint}", 12));
            if (k.Problem != null) { list.Children.Add(name); continue; }
            var on = new ToggleSwitch { IsOn = !(Service.Choices.Off ?? []).Contains(k.Fingerprint), OnContent = "", OffContent = "", MinWidth = 0, VerticalAlignment = VerticalAlignment.Center };
            AutomationProperties.SetName(on, k.Title);
            on.Toggled += (_, _) =>
            {
                var use = on.IsOn;
                _ = Service.Choose(c => c with { Off = [.. (c.Off ?? []).Where(o => o != k.Fingerprint), .. use ? (string[])[] : [k.Fingerprint]] });
                Count();
            };
            list.Children.Add(Spread(name, Icon(Symbol.Copy, L("Copy public key"), () => model.Copy(k.PublicKey, L("Public key"), sensitive: false)), on));
        }
    }

    /// <summary>What to run, with a button that copies it.</summary>
    static Grid Line(Model model, string what, string text) =>
        Spread(Col(4, T(what, 13), T(text, 12, mono: true).Also(t => t.IsTextSelectionEnabled = true)),
            Icon(Symbol.Copy, L("Copy"), () => model.Copy(text, L("Text"), sensitive: false)));
}
