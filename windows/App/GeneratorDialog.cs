using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using uniffi.plaintext_ffi;
using static Plaintext.Ui;

namespace Plaintext;

/// <summary>The generator: a live preview with its strength, another one, copy, the options and Use; new usernames; and the
/// history of what was generated and used.</summary>
static class GeneratorDialog
{
    /// <summary>Another one and Copy, side by side.</summary>
    static Grid Buttons(Action another, Button copy)
    {
        var g = new Grid { ColumnSpacing = 8 };
        g.ColumnDefinitions.Add(new ColumnDefinition());
        g.ColumnDefinitions.Add(new ColumnDefinition());
        g.Children.Add(Secondary(L("Another one"), another, icon: Symbol.Refresh));
        Grid.SetColumn(copy, 1);
        g.Children.Add(copy);
        return g;
    }

    /// <summary>Show <paramref name="dialog"/>, whose Generator history link (added under <paramref name="body"/>) shows the history in
    /// its place, as only one dialog can be up, then brings it back. True once Use is picked.</summary>
    static async Task<bool> WithHistory(ContentDialog dialog, StackPanel body, XamlRoot root, Model model, bool link = true)
    {
        var history = false;
        if (link) body.Children.Add(Link(L("Generator history"), () => { history = true; dialog.Hide(); }));
        while (true)
        {
            history = false;
            var r = await dialog.ShowAsync();
            if (!history) return r == ContentDialogResult.Primary;
            await History(root, model);
            if (model.Locked) return false;
        }
    }

    /// <summary>A username for a new login: a made-up one, or one of the person's own from their Identity items; null when
    /// they cancel. <paramref name="site"/>: the website it's for, for the history.</summary>
    public static async Task<string?> Username(XamlRoot root, Model model, string site)
    {
        var name = Ffi.GeneratePassword(new Recipe.Username());
        string? own = null;
        var text = T(name, 18, mono: true);
        var preview = Card(text, 16);
        preview.Background = P.Code;
        var dialog = new ContentDialog
        {
            XamlRoot = root,
            Title = L("Generate a username"),
            PrimaryButtonText = L("Use"),
            CloseButtonText = L("Cancel"),
            DefaultButton = ContentDialogButton.Primary,
        }.Localized();
        Button copy = null!;
        copy = Secondary(L("Copy"), () =>
        {
            if (!model.Copy(name, L("Username"), sensitive: false)) return;
            model.Core.RecordGenerated(name, true, site);
            copy.Content = L("Copied");
        }, icon: Symbol.Copy);
        var body = Col(12, preview, Buttons(() => { text.Text = name = Ffi.GeneratePassword(new Recipe.Username()); copy.Content = L("Copy"); }, copy));
        var names = model.Core.OwnNames();
        if (names.Length > 0) body.Children.Add(Label(L("From your identities")));
        foreach (var n in names)
        {
            var b = new Button { Content = Col(2, T(n.Value), Muted(n.Title, 12)), HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Left, CornerRadius = new CornerRadius(8) };
            AutomationProperties.SetName(b, $"{n.Value}, {n.Title}");
            b.Click += (_, _) => { own = n.Value; dialog.Hide(); };
            body.Children.Add(b);
        }
        dialog.Content = new ScrollViewer { Content = body, MinWidth = 380 };
        if (!await WithHistory(dialog, body, root, model)) return own;
        model.Core.RecordGenerated(name, true, site);
        return name;
    }

    /// <summary>What was generated and used here in the last 30 days (UI.md "The generator"), passwords hidden until revealed.</summary>
    public static async Task History(XamlRoot root, Model model)
    {
        var all = model.Core.GeneratedHistory();
        var list = Col(8);
        foreach (var g in all)
        {
            var what = g.Username ? L("Username") : L("Password");
            var value = T(g.Username ? g.Value : "••••••••••••", mono: true);
            Button? eye = null;
            if (!g.Username)
            {
                var shown = false;
                eye = Icon(Symbol.View, L("Show password"), () =>
                {
                    shown = !shown;
                    value.Text = shown ? g.Value : "••••••••••••";
                    AutomationProperties.SetName(eye!, shown ? L("Hide password") : L("Show password"));
                    ToolTipService.SetToolTip(eye!, shown ? L("Hide password") : L("Show password"));
                });
            }
            var about = string.Join(" · ", new[] { g.Site, g.Username ? what : "", Text.Date(g.At * 1000) }.Where(x => x.Length > 0));
            list.Children.Add(Spread(Col(2, value, Muted(about, 12)), eye, Icon(Symbol.Copy, Lf("Copy {label}", ("label", what)), () => model.Copy(g.Value, what, sensitive: !g.Username), P.Accent)));
        }
        if (all.Length == 0) list.Children.Add(Muted(L("Nothing here yet. What you copy or use from the generator shows up here.")));
        var dialog = new ContentDialog
        {
            XamlRoot = root,
            Title = L("Generator history"),
            PrimaryButtonText = all.Length > 0 ? L("Clear history") : "",
            CloseButtonText = L("Done"),
            DefaultButton = ContentDialogButton.Close,
            Content = new ScrollViewer { Content = Col(12, Muted(L("Passwords and usernames you generated and used in the last 30 days. They stay on this device.")), list), MinWidth = 380 },
        }.Localized();
        // A second click, as no other dialog can ask over this one.
        var sure = false;
        dialog.PrimaryButtonClick += (_, e) =>
        {
            e.Cancel = !sure;
            if (!sure) { sure = true; dialog.PrimaryButtonText = L("Clear it for good?"); return; }
            try { model.Core.ClearGeneratedHistory(); }
            catch (PlaintextException x) { model.Show(x); }
        };
        await dialog.ShowAsync();
    }

    /// <summary>The password the person picked with Use, or null. <paramref name="site"/>: the website it's for, for the history.</summary>
    public static async Task<string?> Show(XamlRoot root, Model model, GenScope scope, string site = "")
    {
        // Never an account's own password: it opens the history.
        void Used(string value) { if (scope == GenScope.Item) model.Core.RecordGenerated(value, false, site); }
        var opts = GenOptions.Load(model.Store, scope);
        var password = Ffi.GeneratePassword(opts.Recipe());
        var preview = Card(T(password, 18, mono: true), 16);
        preview.Background = P.Code;
        var meter = new ContentControl { HorizontalContentAlignment = HorizontalAlignment.Stretch };
        var note = new ContentControl();
        var options = Col(8);
        var dialog = new ContentDialog
        {
            XamlRoot = root,
            Title = L("Generate a password"),
            PrimaryButtonText = L("Use"),
            CloseButtonText = L("Cancel"),
            DefaultButton = ContentDialogButton.Primary,
        }.Localized();
        Button copy = null!;

        void Set(GenOptions o, bool rebuild = false)
        {
            opts = o;
            o.Save(model.Store, scope);
            password = Ffi.GeneratePassword(o.Recipe());
            ((TextBlock)preview.Child).Text = password;
            meter.Content = Strength(password);
            copy.Content = L("Copy");
            // An account password must be at least fair (what signup and change password ask for).
            var tooWeak = scope == GenScope.Account && Ffi.PasswordStrength(password).Level < 1;
            note.Content = tooWeak ? Note(L("Too weak for your account password. Make it longer or add digits or symbols.")) : null;
            dialog.IsPrimaryButtonEnabled = !tooWeak;
            if (rebuild) Options();
        }

        Slider Number(string label, int value, int min, int max, Func<int, GenOptions> with)
        {
            var s = new Slider { Header = $"{label} {value}", Minimum = min, Maximum = max, Value = value, StepFrequency = 1, SnapsTo = Microsoft.UI.Xaml.Controls.Primitives.SliderSnapsTo.StepValues };
            AutomationProperties.SetName(s, label);
            s.ValueChanged += (_, e) =>
            {
                var v = (int)e.NewValue;
                s.Header = $"{label} {v}";
                Set(with(v));
            };
            return s;
        }

        ToggleSwitch Switch(string label, bool on, Func<bool, GenOptions> with) =>
            new ToggleSwitch { Header = null, OnContent = label, OffContent = label, IsOn = on }.Also(t =>
            {
                AutomationProperties.SetName(t, label);
                t.Toggled += (_, _) => Set(with(t.IsOn));
            });

        void Options()
        {
            options.Children.Clear();
            var kinds = GenOptions.Kinds(scope);
            var seg = new RadioButtons { MaxColumns = kinds.Length };
            foreach (var k in kinds) seg.Items.Add(k switch { GenKind.Random => L("Characters"), GenKind.Words => L("Words"), _ => L("PIN") });
            seg.SelectedIndex = Array.IndexOf(kinds, opts.Kind);
            AutomationProperties.SetName(seg, L("Kind of password"));
            seg.SelectionChanged += (_, _) => { if (seg.SelectedIndex >= 0 && kinds[seg.SelectedIndex] != opts.Kind) Set(opts with { Kind = kinds[seg.SelectedIndex] }, rebuild: true); };
            options.Children.Add(seg);
            switch (opts.Kind)
            {
                case GenKind.Random:
                    options.Children.Add(Number(L("Length"), opts.Length, 8, 64, v => opts with { Length = v }));
                    options.Children.Add(Switch(L("Digits"), opts.Digits, v => opts with { Digits = v }));
                    options.Children.Add(Switch(L("Symbols"), opts.Symbols, v => opts with { Symbols = v }));
                    break;
                case GenKind.Words:
                    options.Children.Add(Number(L("Words"), opts.Words, 3, 10, v => opts with { Words = v }));
                    var sep = new ComboBox { Header = L("Separator"), ItemsSource = GenOptions.Separators.Select(x => x.Name).ToList() };
                    sep.SelectedIndex = Array.FindIndex(GenOptions.Separators, x => x.Value == opts.Separator);
                    sep.SelectionChanged += (_, _) => Set(opts with { Separator = GenOptions.Separators[sep.SelectedIndex].Value });
                    options.Children.Add(sep);
                    options.Children.Add(Switch(L("Capitalize"), opts.Capitalize, v => opts with { Capitalize = v }));
                    options.Children.Add(Switch(L("Add a number"), opts.Number, v => opts with { Number = v }));
                    break;
                default:
                    options.Children.Add(Number(L("Length"), opts.PinLength, 4, 12, v => opts with { PinLength = v }));
                    break;
            }
        }

        copy = Secondary(L("Copy"), () =>
        {
            if (!model.Copy(password, L("Password"))) return;
            Used(password);
            copy.Content = L("Copied");
        }, icon: Symbol.Copy);
        var buttons = Buttons(() => Set(opts), copy);
        Set(opts, rebuild: true);
        var body = Col(12, preview, meter, buttons, options, note);
        dialog.Content = new ScrollViewer { Content = body, MinWidth = 380 };
        if (!await WithHistory(dialog, body, root, model, link: scope == GenScope.Item)) return null;
        Used(password);
        return password;
    }
}
