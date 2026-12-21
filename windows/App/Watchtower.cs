using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using uniffi.plaintext_ffi;
using static Plaintext.Ui;

namespace Plaintext;

/// <summary>
/// Watchtower: counts of weak, reused, breached, unsecured and missing-2FA items, the opt-in breach check, and a list
/// per finding. "Change" keeps a new password in the item's history, then opens the editor with it and the site.
/// Two-factor rows can be dismissed; those wait in a Dismissed group at the end, with Show again.
/// </summary>
static class WatchtowerPage
{
    public static UIElement Build(Model model, HomeScreen home)
    {
        List<WatchItem> With(Finding f) => [.. model.Watch.Where(w => w.Findings.Contains(f))];
        var breachOn = model.Store.BreachCheck;
        var breachKnown = breachOn && !model.BreachChecking && model.BreachError == null;
        var breached = model.Core.Items(null, null, "", false)
            .Where(s => model.Breached.ContainsKey(new ItemRef(s.AccountId, s.VaultId, s.Id).Key))
            .Select(s => new WatchItem(s.AccountId, s.VaultId, s.Id, s.Title, Lf("Seen in {n} breaches", ("n", model.Breached[new ItemRef(s.AccountId, s.VaultId, s.Id).Key])), [], 0))
            .ToList();

        var col = Col(12, Title(L("Watchtower"), 26));
        var counts = new (string, int?)[]
        {
            (L("Weak"), With(Finding.Weak).Count), (L("Reused"), With(Finding.Reused).Count), (L("Breached"), breachKnown ? breached.Count : null),
            (L("Unsecured"), With(Finding.Unsecured).Count), (L("No 2FA"), With(Finding.NoTwoFactor).Count),
        };
        // Tiles share one width: 120, or wider when a label ("Mehrfach verwendet") needs it, so none wraps out of its tile.
        var widest = counts.Max(c => Muted(c.Item1, 12).Also(t => t.Measure(new Windows.Foundation.Size(double.PositiveInfinity, double.PositiveInfinity))).DesiredSize.Width);
        var stats = new VariableSizedWrapGrid { Orientation = Orientation.Horizontal, ItemWidth = Math.Max(120, Math.Ceiling(widest) + 28), ItemHeight = 76 };
        foreach (var (label, n) in counts)
        {
            var stat = Card(Col(0, T(n?.ToString() ?? "–", 24, n > 0 ? P.Warn : P.Fg, semibold: true).Also(t => t.HorizontalAlignment = HorizontalAlignment.Center),
                Muted(label, 12).Also(t => t.HorizontalAlignment = HorizontalAlignment.Center)).Also(c => c.VerticalAlignment = VerticalAlignment.Center), 8);
            stat.Margin = new Thickness(0, 0, 8, 8);
            AutomationProperties.SetName(stat, n is int count ? Lf("{label}: {count}", ("label", label), ("count", count)) : Lf("{label}: not checked", ("label", label)));
            stats.Children.Add(stat);
        }
        col.Children.Add(stats);

        var toggle = new ToggleSwitch { IsOn = breachOn, OnContent = "", OffContent = "", MinWidth = 0 };
        AutomationProperties.SetName(toggle, L("Check for breached passwords"));
        toggle.Toggled += (_, _) => { if (toggle.IsOn != model.Store.BreachCheck) model.SetBreachCheck(toggle.IsOn); };
        var breachCard = Col(6, Spread(T(L("Check for breached passwords")).Also(t => t.VerticalAlignment = VerticalAlignment.Center), toggle));
        if (model.BreachChecking) breachCard.Children.Add(Row(8, new ProgressRing { IsActive = true, Width = 16, Height = 16 }, Muted(L("Checking…"))));
        if (breachOn && !model.BreachChecking && model.BreachError != null)
        {
            breachCard.Children.Add(ErrorNote(model.BreachError));
            breachCard.Children.Add(Link(L("Try again"), model.CheckBreaches).Also(l => l.HorizontalAlignment = HorizontalAlignment.Left));
        }
        breachCard.Children.Add(Muted(L("Plaintext asks Have I Been Pwned about each password. Only the first 5 characters of its hash leave this PC, never the password."), 12));
        col.Children.Add(Card(breachCard, 14));

        foreach (var (title, list, act) in new (string, List<WatchItem>, Act)[]
        {
            (L("Breached"), breached, Act.Change), (L("Weak passwords"), With(Finding.Weak), Act.Change), (L("Reused passwords"), With(Finding.Reused), Act.Change),
            (L("Unsecured websites"), With(Finding.Unsecured), Act.None), (L("Two-factor available"), With(Finding.NoTwoFactor), Act.Dismiss),
            (L("Dismissed"), [.. model.Dismissed.Where(w => w.Findings.Contains(Finding.NoTwoFactor))], Act.ShowAgain),
        })
        {
            if (list.Count == 0) continue;
            col.Children.Add(Label(title).Also(l => l.Margin = new Thickness(0, 8, 0, 0)));
            foreach (var w in list) col.Children.Add(ItemRow(model, home, w, act));
        }
        if (model.Watch.Length == 0 && breached.Count == 0 && (!breachOn || breachKnown))
            col.Children.Add(Row(8, Glyph("", 18, P.Accent), T(L("Nothing to fix. Nice."), 14, P.Accent)).Also(r => r.Margin = new Thickness(0, 16, 0, 0)));
        col.Children.Add(new Border { Height = 24 });
        AutomationProperties.SetName(col, L("Watchtower"));
        return Ui.Page(col, 760);
    }

    /// <summary>A row's button: Change the password, Dismiss the two-factor note or Show it again, or none.</summary>
    enum Act { None, Change, Dismiss, ShowAgain }

    static UIElement ItemRow(Model model, HomeScreen home, WatchItem w, Act act)
    {
        var r = new ItemRef(w.AccountId, w.VaultId, w.Id);
        var sub = w.ReusedWith > 0 ? Lf("Used in {n} other items", ("n", w.ReusedWith)) : w.Subtitle;
        var open = new Button
        {
            Content = Row(12, Monogram(w.Title, 34), Col(0, T(Text.Untitled(w.Title), 14, wrap: false), sub.Length > 0 ? Muted(sub, 12).Also(t => t.TextWrapping = TextWrapping.NoWrap) : null).Also(c => c.VerticalAlignment = VerticalAlignment.Center)),
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Left,
            Background = new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.Colors.Transparent),
            BorderThickness = new Thickness(0),
            Padding = new Thickness(4, 6, 4, 6),
        };
        AutomationProperties.SetName(open, Text.Untitled(w.Title) + (sub.Length > 0 ? ", " + sub : ""));
        open.Click += (_, _) => home.Open(r);
        var title = Text.Untitled(w.Title);
        var dismiss = act is Act.Dismiss or Act.ShowAgain && model.CanWrite(w.AccountId, w.VaultId)
            ? Secondary(act == Act.Dismiss ? L("Dismiss") : L("Show again"), () => model.DismissTwoFactor(r, w.Title, act == Act.Dismiss), enabled: !model.Running.Contains("dismiss/" + r.Key))
                .Also(b =>
                {
                    b.HorizontalAlignment = HorizontalAlignment.Right;
                    b.MinWidth = 88;
                    b.VerticalAlignment = VerticalAlignment.Center;
                    var name = act == Act.Dismiss ? Lf("Stop suggesting two-factor for {title}", ("title", title)) : Lf("Suggest two-factor for {title} again", ("title", title));
                    AutomationProperties.SetName(b, name);
                    ToolTipService.SetToolTip(b, name);
                })
            : null;
        var change = act == Act.Change && model.CanWrite(w.AccountId, w.VaultId)
            ? Secondary(L("Change"), () => model.ChangePassword(r, data =>
            {
                home.Edit(r, data);
                if (data.Urls.FirstOrDefault() is string url) _ = ItemDetail.OpenUrl(url);
            })).Also(b => { b.HorizontalAlignment = HorizontalAlignment.Right; b.MinWidth = 88; b.VerticalAlignment = VerticalAlignment.Center; AutomationProperties.SetName(b, Lf("Change the password of {title}", ("title", Text.Untitled(w.Title)))); })
            : null;
        return Card(Spread(open, change ?? dismiss), 4);
    }
}
