using uniffi.plaintext_ffi;

namespace Plaintext;

/// <summary>
/// An import's latest step, set on the import's thread for the Import dialog to show, and whether to stop it. It
/// never calls back into the core (which waits for the import) and never throws.
/// </summary>
internal sealed class ImportWatch : ImportListener
{
    volatile ImportStep? step;
    volatile bool stop;
    public ImportStep? Step => step;
    public bool Stopping => stop;
    /// <summary>Stop after the item it's on; what it saved still syncs.</summary>
    public void Stop() => stop = true;
    public bool Progress(ImportStep s) { step = s; return !stop; }
}

/// <summary>Where a part of the file goes: a vault we have, one the import makes, or the default vault when this PC can't name it.</summary>
internal enum ImportTo { Have, New, Default }

/// <summary>Where an import puts things, for its last step.</summary>
internal sealed record ImportDestination(string Name, ulong Items, ulong Attachments, ulong Bytes, ImportTo To);

/// <summary>The Import dialog's words and bar, as the Linux app has them (UI.md "Import on Linux").</summary>
internal static class Imports
{
    /// <summary>Bigger isn't an export (the Linux app's limit too).</summary>
    public const long Max = 1L << 30;

    /// <summary>A source vault that gets a vault of its own name: not "Personal" or unnamed ones, which go to the default vault.</summary>
    public static bool Named(ImportPart p) => p.Name.Length > 0 && !Same(p.Name, "personal");

    /// <summary>The same name but for ASCII case, as the import matches vault names (so "Ärzte" and "ärzte" are two).</summary>
    public static bool Same(string a, string b) => a.Length == b.Length && a.Zip(b).All(c => c.First == c.Second || (char.IsAsciiLetter(c.First) && (c.First | 0x20) == (c.Second | 0x20)));

    /// <summary>"300 items, 4 attachments (24 MB)".</summary>
    public static string Counts(ulong items, ulong attachments, ulong bytes)
    {
        var i = Lf("{n} items", ("n", items));
        return attachments == 0 ? i : Lf("{items}, {n} attachments ({size})", ("items", i), ("n", attachments), ("size", Text.Size(bytes)));
    }

    /// <summary>The vaults an import into vaults of the same names makes, each once (as the import does).</summary>
    public static string[] NewVaults(IEnumerable<ImportPart> parts)
    {
        var names = new List<string>();
        foreach (var p in parts.Where(p => p.Vault == null && Named(p)))
            if (!names.Any(n => Same(n, p.Name))) names.Add(p.Name);
        return names.ToArray();
    }

    /// <summary>"Work", "Work and Family", "Work, Family and Shared".</summary>
    public static string AndList(IReadOnlyList<string> names) => names.Count switch
    {
        0 => "",
        1 => names[0],
        _ => Lf("{names} and {last}", ("names", string.Join(", ", names.Take(names.Count - 1))), ("last", names[^1])),
    };

    /// <summary>The Import button's words: what pressing it does.</summary>
    public static string Button(int newVaults, string? into) => into != null ? Lf("Import into {name}", ("name", into))
        : newVaults == 0 ? L("Import") : Lf("Create {n} vaults and import", ("n", newVaults));

    /// <summary>A part's line: its counts and where it goes.</summary>
    public static string Goes(ImportPart p, string name, ImportTo to)
    {
        var counts = Counts(p.Items, p.Attachments, p.Bytes);
        return to switch
        {
            ImportTo.New => Lf("{counts} → new vault {name}", ("counts", counts), ("name", name)),
            ImportTo.Default => Lf("{counts} → your default vault", ("counts", counts)),
            _ => Lf("{counts} → your vault {name}", ("counts", counts), ("name", name)),
        };
    }

    /// <summary>The parts gathered by where they go, as the end lists them.</summary>
    public static List<ImportDestination> Gather(IEnumerable<ImportPart> parts, Func<ImportPart, (string Name, ImportTo To)> dest)
    {
        var o = new List<ImportDestination>();
        foreach (var p in parts)
        {
            var (name, to) = dest(p);
            var i = o.FindIndex(x => x.To == to && Same(x.Name, name));
            if (i < 0) o.Add(new(name, p.Items, p.Attachments, p.Bytes, to));
            else o[i] = o[i] with { Items = o[i].Items + p.Items, Attachments = o[i].Attachments + p.Attachments, Bytes = o[i].Bytes + p.Bytes };
        }
        return o;
    }

    /// <summary>
    /// How far an import is, 0 to 1. Each stage with anything to do gets a share of the bar (the uploads and the pushes,
    /// the slow parts, the most), filled as its count goes. <paramref name="vaults"/>, <paramref name="attachments"/>:
    /// whether it makes any, has any.
    /// </summary>
    public static double Fraction(ImportStep s, bool vaults, bool attachments)
    {
        double[] weights = [vaults ? 1 : 0, 1, attachments ? 6 : 0, 3];
        var i = (int)s.Stage;
        var part = s.Stage == ImportStage.Attachments && s.BytesTotal > 0 ? (double)s.Bytes / s.BytesTotal : s.Total == 0 ? 1 : (double)s.Done / s.Total;
        return (weights.Take(i).Sum() + weights[i] * Math.Min(part, 1)) / weights.Sum();
    }

    /// <summary>"Saving items 412 of 1,252", "Uploading attachments 3 of 17 (24 MB of 130 MB)", "Syncing Work…".</summary>
    public static string Status(ImportStep s) => s.Stage switch
    {
        ImportStage.Vaults => L("Making vaults…"),
        ImportStage.Items => Lf("Saving items {done} of {total}", ("done", Grouped(s.Done)), ("total", Grouped(s.Total))),
        ImportStage.Attachments => Lf("Uploading attachments {done} of {total} ({size} of {total_size})",
            ("done", Grouped(s.Done)), ("total", Grouped(s.Total)), ("size", Text.Size(s.Bytes)), ("total_size", Text.Size(s.BytesTotal))),
        _ when s.Vault.Length == 0 => L("Syncing…"),
        _ => Lf("Syncing {name}…", ("name", Text.VaultName(s.Vault))),
    };

    /// <summary>What a stopped import says: what it made, and whether importing the file again is safe.</summary>
    public static string Stopped(ulong items, IReadOnlyList<string> made)
    {
        var text = new List<string> { items == 0 ? L("Nothing was imported.") : L("They're in your vaults.") };
        if (made.Count == 1) text.Add(Lf("It made the vault {name}.", ("name", made[0])));
        else if (made.Count > 1) text.Add(Lf("It made the vaults {names}.", ("names", AndList(made))));
        text.Add(items == 0 ? L("You can import this file again.")
            : L("Importing this file again would add them twice: add what's missing by hand, or delete what was imported and import it again."));
        return string.Join(" ", text);
    }
}
