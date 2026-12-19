package com.borodutch.plaintext

import android.app.Activity
import android.app.LocaleManager
import android.content.Context
import android.content.res.Configuration
import android.content.res.Resources
import android.os.Build
import android.os.LocaleList

// The language the app speaks (UI.md "Languages"): the one chosen in Settings → Language (on Android 13 and later,
// the same as the system's per-app language setting), else the system's, else English. The strings are
// res/values*/i18n.xml, which tools/i18n.py writes from i18n/<lang>.json, keyed by the English text through
// Strings.kt, so an error that carries a value shows in English.

object L10n {
    /** The app's resources in its language. Null in unit tests, where t() gives the English. */
    @Volatile var res: Resources? = null
        private set

    /** The language the app speaks, as i18n/ names it (`de`, `pt-BR`, `zh-Hant`). */
    val language: String get() = res?.getString(R.string.i18n_language) ?: "en"

    /** Every language, in its own words, in the order Settings lists them. */
    val languages = listOf(
        "en" to "English", "ar" to "العربية", "de" to "Deutsch", "es" to "Español", "fr" to "Français", "hi" to "हिन्दी",
        "id" to "Bahasa Indonesia", "it" to "Italiano", "ja" to "日本語", "ko" to "한국어", "nl" to "Nederlands", "pl" to "Polski",
        "pt-BR" to "Português (Brasil)", "pt-PT" to "Português (Portugal)", "ru" to "Русский", "sv" to "Svenska", "th" to "ไทย",
        "tr" to "Türkçe", "uk" to "Українська", "vi" to "Tiếng Việt", "zh-Hans" to "简体中文", "zh-Hant" to "繁體中文",
    )

    private fun prefs(c: Context) = c.getSharedPreferences("language", Context.MODE_PRIVATE)

    /** Whether a language was chosen for the app, rather than following the system's. */
    fun chosen(c: Context): Boolean =
        if (Build.VERSION.SDK_INT >= 33) !c.getSystemService(LocaleManager::class.java).applicationLocales.isEmpty
        else !prefs(c).getString("language", null).isNullOrEmpty()

    /** Speak [code] ("" for the system's language). Below Android 13 the activity is recreated to pick it up; from 13 on
     *  the system recreates it (see [MainActivity.onConfigurationChanged]). */
    fun choose(a: Activity, code: String) {
        if (Build.VERSION.SDK_INT >= 33) {
            a.getSystemService(LocaleManager::class.java).applicationLocales = if (code.isEmpty()) LocaleList.getEmptyLocaleList() else LocaleList.forLanguageTags(code)
        } else {
            prefs(a).edit().putString("language", code).commit()
            update(a)
            a.recreate()
        }
    }

    /** [base] in the chosen language, for attachBaseContext below Android 13 (from 13 on the system does it). */
    fun wrap(base: Context): Context {
        val code = if (Build.VERSION.SDK_INT >= 33) "" else prefs(base).getString("language", null).orEmpty()
        if (code.isEmpty()) return base
        // Only the languages (and the direction they imply): a full copy would pin dark mode, orientation and size too.
        return base.createConfigurationContext(Configuration().apply { setLocales(LocaleList.forLanguageTags(code)) })
    }

    /** Point t() at the app's resources in its language: at launch, after a choice and on every configuration change
     *  (App.onConfigurationChanged), since the system resets the default locale then. */
    fun update(c: Context) {
        val app = c.applicationContext
        // A choice made below Android 13 carries over once the phone updates: from then on it's the system's per-app one.
        // One set in the system's per-app setting already wins.
        if (Build.VERSION.SDK_INT >= 33 && prefs(app).contains("language")) {
            val lm = app.getSystemService(LocaleManager::class.java)
            val old = prefs(app).getString("language", null).orEmpty()
            if (old.isNotEmpty() && lm.applicationLocales.isEmpty) lm.applicationLocales = LocaleList.forLanguageTags(old)
            prefs(app).edit().remove("language").apply()
        }
        res = wrap(app).resources.also {
            // Below 13 the system doesn't know the choice: text shaping (Han glyph forms) and formats use the default.
            if (Build.VERSION.SDK_INT < 33) LocaleList.setDefault(it.configuration.locales)
        }
        // The vault activity lines the core writes.
        uniffi.plaintext_ffi.setLanguage(language)
    }
}

private val PLACEHOLDER = Regex("""\{(\w+)\}""") // Android's ICU regex needs the closing brace escaped

/** [s] in the app's language, its `{name}`s filled from [vars]; `"n" to count` also picks the plural form. */
fun t(s: String, vararg vars: Pair<String, Any?>): String {
    val r = L10n.res
    val n = vars.firstOrNull { it.first == "n" }?.second as? Number
    val v = when {
        r == null -> s
        n != null && s in PLURALS -> r.getQuantityString(PLURALS.getValue(s), n.toInt())
        else -> STRINGS[s]?.let(r::getString) ?: s
    }
    if (vars.isEmpty()) return v
    // One pass, so a value with braces in it (a device named "{name}") stays as it is.
    return PLACEHOLDER.replace(v) { m -> vars.firstOrNull { it.first == m.groupValues[1] }?.second?.toString() ?: m.value }
}

/** A vault's name as shown: the two the app makes, stored as "Personal" and "Account", in the app's language. */
fun vaultName(name: String): String = if (name == "Personal" || name == "Account") t(name) else name.ifEmpty { t("Unnamed vault") }

/** A label inside a sentence ("Copy password"): lowercase, but not German (nouns are capitalized), an all-capitals
 *  word (PIN, URL), which lowercasing in Turkish would also misspell, or the English name some languages add in
 *  parentheses ("Секретный ключ (Secret Key)"). */
fun lower(s: String): String {
    if (L10n.language == "de") return s
    val locale = L10n.res?.configuration?.locales?.get(0) ?: java.util.Locale.ROOT
    val open = s.indexOfFirst { it == '(' || it == '（' }.let { if (it < 0) s.length else it }
    return s.substring(0, open).split(" ").joinToString(" ") { w -> if (w.length > 1 && w == w.uppercase(locale)) w else w.lowercase(locale) } + s.substring(open)
}

/** Settings → Language: the system's language, or one of [L10n.languages] in its own words. */
@androidx.compose.runtime.Composable
fun LanguageRow() {
    val activity = androidx.compose.ui.platform.LocalContext.current as Activity
    val options = listOf("" to t("Same as this device")) + L10n.languages
    val picked = if (L10n.chosen(activity)) L10n.language else ""
    ChoiceRow(t("Language"), options.indexOfFirst { it.first == picked }, options.mapIndexed { i, o -> i to o.second }) { L10n.choose(activity, options[it].first) }
}
