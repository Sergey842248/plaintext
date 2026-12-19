#!/usr/bin/env python3
"""Builds the Microsoft Store listings in every language as a folder for Partner Center's Import listings:

    python3 tools/store/msstore.py <folder>

writes <folder>/listing.csv from windows/store/listing/<language>.md and copies the screenshots next to it. In Partner
Center, open the app's submission, choose Import listings → Import folder and pick <folder>. Each column is a language
of the MSIX manifest (windows/App/AppxManifest.xml) with that language's screenshots (windows/store/shots/<language>/);
the English ones (windows/store/*.png) sit in the default column. The rows keep the Field, ID and Type of Partner
Center's own export, and rows the import doesn't name stay as they are in Partner Center, except trailers: if the
listing ever gets one, add its rows here, or the import removes it. Features and search terms past a language's own are
written empty, which clears any typed in Partner Center by hand, so edit them here. The folder must be new, since
Partner Center takes a folder with exactly one .csv."""
import csv, glob, os, re, shutil, sys

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..")
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from listings import sections

TEXT, IMAGE = "Text", "Relative path (or URL to file in Partner Center)"


def manifest_languages():
    """i18n/ code -> the MSIX manifest's language code, lowercased as Partner Center's export writes it"""
    xml = open(os.path.join(ROOT, "windows/App/AppxManifest.xml"), encoding="utf-8").read()
    codes = re.findall(r'<Resource Language="([^"]+)"', xml)
    return {("en" if c.lower() == "en-us" else c): c.lower() for c in codes}


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    out = os.path.abspath(sys.argv[1])
    if os.path.exists(out):
        sys.exit(f"{out} exists: give a new folder")
    languages = manifest_languages()
    missing = [lang for lang in languages if lang != "en" and not os.path.isdir(os.path.join(ROOT, "windows/store/shots", lang))]
    if missing:
        sys.exit(f"No screenshots in windows/store/shots/ for {missing}")
    os.makedirs(os.path.join(out, "screenshots"))
    listings = {code: sections(os.path.join(ROOT, f"windows/store/listing/{lang}.md")) for lang, code in languages.items()}
    shots = sorted(os.path.basename(f) for f in glob.glob(os.path.join(ROOT, "windows/store/*.png")))
    for shot in shots:
        shutil.copy(os.path.join(ROOT, "windows/store", shot), os.path.join(out, "screenshots"))
    for lang in languages:
        if lang != "en":
            shutil.copytree(os.path.join(ROOT, "windows/store/shots", lang), os.path.join(out, "screenshots", lang))
    path = lambda lang, shot: f"{os.path.basename(out)}/screenshots/{'' if lang == 'en' else lang + '/'}{shot}"
    # (Field, ID, Type, default, {code: value}); IDs from Partner Center's export
    rows = [("Description", 2, TEXT, "", {c: t["Description"] for c, t in listings.items()}),
            ("Title", 4, TEXT, "Plaintext Passwords", {}),
            ("ShortDescription", 8, TEXT, "", {c: t["Short description"] for c, t in listings.items()})]
    rows += [(f"DesktopScreenshot{i + 1}", 100 + i, IMAGE, path("en", s), {code: path(lang, s) for lang, code in languages.items()})
             for i, s in enumerate(shots)]
    for name, field, first, most in (("Features", "Feature", 700, 20), ("Search terms", "SearchTerm", 900, 7)):
        lines = {c: t[name].splitlines() for c, t in listings.items()}
        rows += [(f"{field}{i + 1}", first + i, TEXT, "", {c: v[i] if i < len(v) else "" for c, v in lines.items()})
                 for i in range(most)]
    with open(os.path.join(out, "listing.csv"), "w", encoding="utf-8-sig", newline="") as f:
        w = csv.writer(f, quoting=csv.QUOTE_ALL)
        w.writerow(["Field", "ID", "Type (Type)", "default", *listings])
        for field, id_, type_, default, values in rows:
            w.writerow([field, id_, type_, default, *(values.get(c, "") for c in listings)])
    print(f"{out}/listing.csv: {len(listings)} languages, {len(shots)} screenshots each")


if __name__ == "__main__":
    main()
