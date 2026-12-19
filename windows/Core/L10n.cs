global using static Plaintext.L10n;
using System.Globalization;
using System.Text.Json;

namespace Plaintext;

/// <summary>
/// The language the app speaks (UI.md "Languages"): the one chosen in Settings → Language, else the first of Windows'
/// languages Plaintext has, else English. It's picked once, before any window opens, so a new choice applies the next
/// time Plaintext starts. The strings are Core/i18n/&lt;lang&gt;.json, embedded in the app, which tools/i18n.py writes
/// from the shared translation memory (only the strings this app uses), keyed by the English text, so a string without
/// a translation, or an error that carries a value, shows in English.
/// </summary>
static class L10n
{
    /// <summary>Every language, in its own words, in the order Settings lists them.</summary>
    public static readonly (string Code, string Name)[] Languages =
    [
        ("en", "English"), ("ar", "العربية"), ("de", "Deutsch"), ("es", "Español"), ("fr", "Français"), ("hi", "हिन्दी"),
        ("id", "Bahasa Indonesia"), ("it", "Italiano"), ("ja", "日本語"), ("ko", "한국어"), ("nl", "Nederlands"), ("pl", "Polski"),
        ("pt-BR", "Português (Brasil)"), ("pt-PT", "Português (Portugal)"), ("ru", "Русский"), ("sv", "Svenska"), ("th", "ไทย"),
        ("tr", "Türkçe"), ("uk", "Українська"), ("vi", "Tiếng Việt"), ("zh-Hans", "简体中文"), ("zh-Hant", "繁體中文"),
    ];

    /// <summary>The language the app speaks, as i18n/ names it (<c>de</c>, <c>pt-BR</c>, <c>zh-Hant</c>).</summary>
    public static string Language { get; private set; } = "en";

    /// <summary>Whether the language reads right to left (Arabic).</summary>
    public static bool Rtl => Language == "ar";

    static Dictionary<string, JsonElement>? strings;

    /// <summary>Pick the language: <paramref name="chosen"/> (Settings' code, "" to follow Windows), else the first of
    /// <paramref name="system"/> (Windows' languages, most preferred first) Plaintext has.</summary>
    public static void Init(string chosen, IEnumerable<string> system)
    {
        Language = Languages.Any(l => l.Code == chosen) ? chosen : system.Select(Matched).FirstOrDefault(l => l != null) ?? "en";
        strings = null;
    }

    /// <summary>One of Languages for a Windows or BCP 47 language name (<c>de-AT</c>, <c>zh-Hant-TW</c>, <c>zh-HK</c>,
    /// <c>pt</c>, <c>sr-Latn</c>), as extension/lib/i18n.js matches a browser's.</summary>
    public static string? Matched(string name)
    {
        var t = name.Split('.', '@')[0].ToLowerInvariant().Replace('_', '-');
        if (t == "zh" || t.StartsWith("zh-", StringComparison.Ordinal))
        {
            var hant = t.Contains("-hant") || (!t.Contains("-hans") && new[] { "-tw", "-hk", "-mo" }.Any(t.Contains));
            return hant ? "zh-Hant" : "zh-Hans";
        }
        if (t == "pt" || t.StartsWith("pt-", StringComparison.Ordinal))
            return new[] { "pt", "ao", "mz", "cv", "gw", "st", "tl" }.Any(c => t.StartsWith("pt-" + c, StringComparison.Ordinal)) ? "pt-PT" : "pt-BR";
        var b = t.Split('-')[0];
        if (b == "in") b = "id";
        return Languages.Select(l => l.Code).FirstOrDefault(l => l == b);
    }

    /// <summary>The strings of the language the app speaks (English: only its plural forms).</summary>
    static Dictionary<string, JsonElement> Strings()
    {
        if (strings != null) return strings;
        var d = new Dictionary<string, JsonElement>();
        using var s = typeof(L10n).Assembly.GetManifestResourceStream($"i18n.{Language}.json");
        if (s != null)
        {
            using var doc = JsonDocument.Parse(s);
            foreach (var p in doc.RootElement.EnumerateObject()) d[p.Name] = p.Value.Clone();
        }
        return strings = d;
    }

    /// <summary><paramref name="s"/> in the app's language. Only literals (and <c>/* i18n */</c> ones kept in tables):
    /// text with a value in it goes through <see cref="Lf"/>, so the whole sentence is translated.</summary>
    public static string L(string s) => Lookup(s);

    /// <summary>A text the app didn't write, looked up by its English: an error from the core, which says the same in
    /// every app, or a label from a table.</summary>
    public static string Lookup(string s) => Strings().TryGetValue(s, out var v) && v.ValueKind == JsonValueKind.String ? Mark + v.GetString() : s;

    /// <summary>In Arabic a translation starts with a right-to-left mark: XAML takes a paragraph's direction from its first
    /// letter, which in "{name} على {host}" or "Plaintext …" is Latin. Text a person typed isn't marked.</summary>
    static string Mark => Rtl ? "\u200F" : "";

    /// <summary><paramref name="s"/> in the app's language, its <c>{name}</c>s filled from <paramref name="vars"/>; a
    /// whole number <c>("n", count)</c> also picks the plural form and is written with the language's digit grouping.</summary>
    public static string Lf(string s, params (string Key, object? Value)[] vars)
    {
        ulong? n = null;
        var filled = vars.Select(v =>
        {
            if (v.Key == "n" && v.Value is sbyte or byte or short or ushort or int or uint or long or ulong)
            {
                var c = v.Value is ulong u ? u : (ulong)Math.Max(0, Convert.ToInt64(v.Value, CultureInfo.InvariantCulture));
                n = c;
                return (v.Key, Grouped(c));
            }
            return (v.Key, Convert.ToString(v.Value, CultureInfo.InvariantCulture) ?? "");
        }).Select(v => Rtl ? (v.Key, Isolate(v.Item2)) : v).ToArray();
        var text = s;
        if (Strings().TryGetValue(s, out var t))
        {
            if (t.ValueKind == JsonValueKind.String) text = Mark + t.GetString();
            else if (t.ValueKind == JsonValueKind.Object)
                text = (t.TryGetProperty(n is ulong c ? Plural(Language, c) : "other", out var f) || t.TryGetProperty("other", out f)) && f.ValueKind == JsonValueKind.String ? Mark + f.GetString() : s;
        }
        return Fill(text, filled);
    }

    /// <summary>In Arabic each value is isolated (FSI…PDI), so a name or address keeps its own direction. XAML's TextBlock
    /// lays the isolate out as if it weren't there, so a value that doesn't start Arabic also gets left-to-right marks
    /// inside it: without them a date ("12/19/2026 12:13 PM") or "Disney+" comes apart in an Arabic sentence.</summary>
    internal static string Isolate(string value)
    {
        var arabic = value.FirstOrDefault(char.IsLetter) is >= '\u0590' and <= '\u08FF' or >= '\uFB1D' and <= '\uFDFF' or >= '\uFE70' and <= '\uFEFF';
        return "\u2068" + (arabic ? value : "\u200E" + value + "\u200E") + "\u2069";
    }

    /// <summary>One pass, so a value with braces in it (a device named "{name}") stays as it is.</summary>
    internal static string Fill(string text, (string Key, string Value)[] vars)
    {
        var o = new System.Text.StringBuilder(text.Length);
        var i = 0;
        while (i < text.Length)
        {
            var open = text.IndexOf('{', i);
            if (open < 0) break;
            o.Append(text, i, open - i);
            var close = text.IndexOf('}', open + 1);
            var name = close > open + 1 ? text[(open + 1)..close] : null;
            var hit = name != null && name.All(ch => char.IsLetterOrDigit(ch) || ch == '_') ? vars.FirstOrDefault(v => v.Key == name) : default;
            if (hit.Key != null) { o.Append(hit.Value); i = close + 1; }
            else { o.Append('{'); i = open + 1; }
        }
        return o.Append(text, i, text.Length - i).ToString();
    }

    /// <summary>"9,644,130" as the language writes it: "9.644.130" in German, "9 644 130" in French.</summary>
    public static string Grouped(ulong n)
    {
        var sep = Language switch
        {
            "de" or "es" or "it" or "nl" or "pt-BR" or "id" or "tr" or "vi" => ".",
            "fr" or "ru" or "uk" or "pl" or "sv" or "pt-PT" => "\u00a0",
            _ => ",",
        };
        var digits = n.ToString(CultureInfo.InvariantCulture);
        var o = new System.Text.StringBuilder();
        for (var i = 0; i < digits.Length; i++)
        {
            if (i > 0 && (digits.Length - i) % 3 == 0) o.Append(sep);
            o.Append(digits[i]);
        }
        return o.ToString();
    }

    /// <summary>The CLDR plural category of a whole number in <paramref name="lang"/> (tools/i18n.py PLURALS says which
    /// each language gives).</summary>
    internal static string Plural(string lang, ulong n)
    {
        var (n10, n100) = (n % 10, n % 100);
        return lang switch
        {
            "ar" => n switch
            {
                0 => "zero",
                1 => "one",
                2 => "two",
                _ when n100 is >= 3 and <= 10 => "few",
                _ when n100 is >= 11 and <= 99 => "many",
                _ => "other",
            },
            "ru" or "uk" => n10 == 1 && n100 != 11 ? "one" : n10 is >= 2 and <= 4 && n100 is not (>= 12 and <= 14) ? "few" : "many",
            "pl" => n == 1 ? "one" : n10 is >= 2 and <= 4 && n100 is not (>= 12 and <= 14) ? "few" : "many",
            "fr" or "pt-BR" or "hi" => n <= 1 ? "one" : "other",
            "ja" or "ko" or "th" or "vi" or "id" or "zh-Hans" or "zh-Hant" => "other",
            _ => n == 1 ? "one" : "other",
        };
    }

    /// <summary>A label inside a sentence ("Copy password"): lowercase, but not German (nouns are capitalized), an
    /// all-capitals word (PIN, URL), which lowercasing in Turkish would also misspell, or the English name some languages
    /// add in parentheses ("Секретный ключ (Secret Key)").</summary>
    public static string Lower(string s)
    {
        if (Language == "de") return s;
        var open = s.IndexOfAny(['(', '（']);
        if (open < 0) open = s.Length;
        var words = s[..open].Split(' ').Select(w => w.Length > 1 && w == w.ToUpperInvariant() ? w : w.ToLower(CultureInfo.GetCultureInfo(Language)));
        return string.Join(' ', words) + s[open..];
    }
}
