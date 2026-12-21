using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Markup;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using uniffi.plaintext_ffi;
using Windows.UI;
using XamlPath = Microsoft.UI.Xaml.Shapes.Path;

namespace Plaintext;

/// <summary>
/// What an item's tile shows (UI.md "Icons"), first match wins: its built-in brand logo, its website's own icon while
/// Settings' "Website icons" is on, then the monogram. Icons are asked a few at a time, the open item's first, then in
/// the order rows are made (the top of the list first), and only while unlocked; the Rust side (<c>FetchSiteIcon</c>)
/// does the asking, the decoding and the sealed copy on disk. Only the PNG it made is drawn here, never the site's own
/// bytes. The copies kept are looked up in batches off the window's thread. A lock or the setting changing forgets
/// every icon here and drops what a fetch still running brings (<see cref="Sync"/>).
/// </summary>
static class Icons
{
    const int AtOnce = 4;

    /// <summary>By host: the icon, or null when the site had none (or couldn't be asked).</summary>
    static readonly Dictionary<string, ImageSource?> icons = [];
    /// <summary>Tiles to fill in when their host's icon comes, held until its fetch is over (a weak reference to a
    /// WinRT element's wrapper can go while the element is still on screen).</summary>
    static readonly Dictionary<string, List<Border>> tiles = [];
    static readonly List<(string Account, string Host)> queue = [];
    /// <summary>Hosts asked for since the last clear, and those whose fetch is over.</summary>
    static readonly HashSet<string> asked = [], fetched = [];
    /// <summary>Hosts whose kept copy is to be looked up, and whether a batch is on its way.</summary>
    static readonly List<(string Account, string Host)> lookups = [];
    static bool looking;
    static int running, unsaved;
    /// <summary>The lock and setting these icons are for (<see cref="Model.Epoch"/>, <see cref="Model.IconRun"/>).</summary>
    static (int, int) run = (-1, -1);
    /// <summary>Built-in logos by slug and theme: one crossing of the ffi each, not one per row.</summary>
    static readonly Dictionary<(string, bool), BrandTile?> brands = [];

    /// <summary>Forget every icon after a lock or a change of the setting (cheap when nothing changed).</summary>
    public static void Sync(Model model)
    {
        if (run == (model.Epoch, model.IconRun)) return;
        run = (model.Epoch, model.IconRun);
        icons.Clear(); tiles.Clear(); queue.Clear(); asked.Clear(); fetched.Clear(); lookups.Clear();
        looking = false;
        running = unsaved = 0;
    }

    /// <summary>Where an item with these websites in this vault gets its icon, or "" in a vault a stranger shared
    /// (<c>VaultInfo.Trusted</c>): their item could name a host of theirs, to learn this computer's address.</summary>
    public static string Host(Model model, string account, string vault, string[] urls) =>
        model.Vault(account, vault) is { Trusted: true } ? Ffi.SiteIconHost(urls) : "";

    public static Border Tile(Model model, ItemSummary s, double size = 40) => Tile(model, s.Title, s.Brand, s.AccountId, s.IconHost, size);

    /// <summary>The tile for an item, <paramref name="size"/> pixels on a side. <paramref name="first"/>: the item on
    /// screen in full (its detail), asked before the list's rows.</summary>
    public static Border Tile(Model model, string title, string brand, string account, string host, double size, bool first = false)
    {
        Sync(model);
        if (brand.Length > 0 && Brand(brand) is { } t) return BrandView(t, size);
        if (host.Length == 0 || !model.Store.SiteIcons) return Ui.Monogram(title, size);
        var tile = Ui.Monogram(title, size);
        if (icons.GetValueOrDefault(host) is { } icon) IconView(icon, tile);
        // A kept copy still gets the site's newer icon when its fetch is over.
        if (!fetched.Contains(host)) Want(model, account, host, tile, first);
        return tile;
    }

    static BrandTile? Brand(string slug)
    {
        var key = (slug, Ui.P.Dark);
        if (!brands.TryGetValue(key, out var t)) brands[key] = t = Ffi.BrandTile(slug, Ui.P.Dark);
        return t;
    }

    static SolidColorBrush Rgb(uint c) => new(Color.FromArgb(255, (byte)(c >> 16), (byte)(c >> 8), (byte)c));

    /// <summary>The brand's logo on a tile of its color (the colors come from the shared Rust, so every app draws it alike).</summary>
    static Border BrandView(BrandTile t, double size)
    {
        var box = new Grid { Width = t.W, Height = t.H };
        if (t.Layers.Length == 0) box.Children.Add(Shape(t.Path, t.Glyph));
        foreach (var l in t.Layers) box.Children.Add(Shape(l.Path, l.Color));
        return new Border
        {
            Width = size,
            Height = size,
            CornerRadius = new CornerRadius(size / 4),
            Background = Rgb(t.Fill),
            BorderBrush = t.Border is uint b ? Rgb(b) : null,
            BorderThickness = new Thickness(t.Border != null ? 1 : 0),
            Child = new Viewbox { Width = size * 0.56, Height = size * 0.56, Stretch = Stretch.Uniform, Child = box },
        };
    }

    /// <summary>A path in the ffi's plain form (absolute M, L, Q, C and Z; nothing to escape), filled nonzero (F1). A
    /// geometry can't be shared between shapes, so each tile parses its own.</summary>
    static XamlPath Shape(string path, uint color)
    {
        var p = (XamlPath)XamlReader.Load($"<Path xmlns=\"http://schemas.microsoft.com/winfx/2006/xaml/presentation\" Data=\"F1 {path}\"/>");
        p.Fill = Rgb(color);
        return p;
    }

    /// <summary>A site's icon on a white tile, which most are made for, with a border in light mode.</summary>
    static Border IconView(ImageSource icon, Border tile)
    {
        tile.Background = Rgb(0xffffff);
        tile.BorderBrush = Ui.P.Dark ? null : Rgb(0xe4e3dc);
        tile.BorderThickness = new Thickness(Ui.P.Dark ? 0 : 1);
        tile.Child = new Image { Source = icon, Width = tile.Width * 0.66, Height = tile.Height * 0.66, Stretch = Stretch.Uniform };
        return tile;
    }

    /// <summary>A PNG the Rust side made (never a site's own bytes); WinUI decodes it off the window's thread.</summary>
    static ImageSource? Decode(byte[]? png)
    {
        if (png == null) return null;
        var bmp = new BitmapImage();
        bmp.SetSource(new MemoryStream(png).AsRandomAccessStream());
        return bmp;
    }

    /// <summary>Puts the icon into the tiles still on screen that wait for it.</summary>
    static void Fill(string host)
    {
        if (icons.GetValueOrDefault(host) is not { } icon || !tiles.TryGetValue(host, out var waiting)) return;
        foreach (var tile in waiting) IconView(icon, tile);
    }

    static void Want(Model model, string account, string host, Border tile, bool first)
    {
        if (model.Locked) return;
        // Only tiles on screen wait: every refresh makes the list's rows anew, and the list puts only those near
        // the view on screen. One that comes (back) gets the icon here so far, and waits while the fetch runs.
        // (An Unloaded can come after the Loaded of the same tile put back at once.)
        tile.Unloaded += (_, _) => { if (!tile.IsLoaded && tiles.TryGetValue(host, out var w)) w.Remove(tile); };
        tile.Loaded += (_, _) =>
        {
            if (icons.GetValueOrDefault(host) is { } icon && (tile.Child as Image)?.Source != icon) IconView(icon, tile);
            // Over, or not asked in this run (a lock or the setting changed since this tile was made).
            if (fetched.Contains(host) || !asked.Contains(host)) return;
            if (!tiles.TryGetValue(host, out var w)) tiles[host] = w = [];
            if (!w.Contains(tile)) w.Add(tile);
        };
        if (asked.Add(host))
        {
            // The copy kept here, however old, while the site is asked again (when it's due).
            lookups.Add((account, host));
            queue.Insert(first ? 0 : queue.Count, (account, host));
            LookUp(model);
            Pump(model);
        }
        else if (first && queue.FindIndex(j => j.Host == host) is var i && i > 0)
        {
            // Still waiting behind the list's rows: the open item goes first.
            var job = queue[i];
            queue.RemoveAt(i);
            queue.Insert(0, job);
        }
    }

    /// <summary>The kept copies of the hosts waiting in <see cref="lookups"/>, in one call off the window's thread.</summary>
    static async void LookUp(Model model)
    {
        if (looking) return;
        looking = true;
        // Once this redraw is over, so the rows made in it are all in the batch.
        await Task.Yield();
        var r = run;
        var jobs = lookups.ToArray();
        lookups.Clear();
        (string Host, byte[]? Png)[] found = [];
        try { found = await model.Call(c => jobs.Select(j => (j.Host, Png: c.SiteIcon(j.Account, j.Host))).Where(f => f.Png != null).ToArray()); }
        catch (Exception) { /* none kept: the fetches still come */ }
        if (run != r) return;
        looking = false;
        foreach (var (host, png) in found)
        {
            // Not over what the site sent meanwhile.
            if (icons.ContainsKey(host)) continue;
            try { icons[host] = Decode(png); } catch (Exception) { continue; }
            Fill(host);
        }
        // More asked for while that ran.
        if (lookups.Count > 0) LookUp(model);
    }

    static void Pump(Model model)
    {
        while (running < AtOnce && queue.Count > 0)
        {
            var (account, host) = queue[0];
            queue.RemoveAt(0);
            running++;
            _ = Fetch(model, account, host);
        }
    }

    static async Task Fetch(Model model, string account, string host)
    {
        var r = run;
        ImageSource? icon = null;
        try { icon = Decode(await model.Call(c => c.FetchSiteIcon(account, host))); }
        catch (Exception) { /* none, as for a site that had none */ }
        if (run != r) return;
        running--;
        unsaved++;
        fetched.Add(host);
        if (icon != null) icons[host] = icon;
        else icons.TryAdd(host, null);
        Fill(host);
        tiles.Remove(host);
        // Saved every few, so a lock or a quit before a long list is done loses little (a lock saves too).
        var save = (running == 0 && queue.Count == 0) || unsaved >= 16;
        if (save) unsaved = 0;
        Pump(model);
        if (save) try { await model.Call(c => c.SaveSiteIcons()); } catch (Exception) { /* the next save, or the lock's, writes them */ }
    }
}
