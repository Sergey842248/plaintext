#!/usr/bin/env python3
"""Release gate for PARITY.md's "Feature parity across the apps" (UI.md: a release waits until each app
has every feature it ships). Run it before tagging a release; it needs `kb` for ticket columns.

It fails when a cell is neither ✓, — nor ticket numbers (a gap nobody filed), when a cell names a ticket
that's done (the cell needs ✓, or a new ticket), when a row added since the last release still has an open
ticket (a new feature some app lacks), or when a cell that was ✓ at the last release now has an open ticket or —.
Open tickets in older rows don't block: it lists them, for the release notes."""
import json, os, re, subprocess, sys

HEADING = "## Feature parity across the apps"


def git(*args):
    return subprocess.run(["git", *args], capture_output=True, text=True).stdout


def table(text, where="PARITY.md"):
    """(apps, {feature: [cells..., notes]}) of the section in a PARITY.md text, or None when it has no such section."""
    if HEADING not in text:
        return None
    section = text.split(HEADING, 1)[1]
    end = re.search(r"^## ", section, re.M)
    apps, rows = None, {}
    for line in section[: end.start() if end else None].splitlines():
        line = line.strip()
        if not line.startswith("|"):
            if apps is not None and line:  # every line after the header is a row: a stray one would be skipped
                sys.exit("%s: a line in the table doesn't start with '|': %r" % (where, line))
            continue
        if re.fullmatch(r"\|[-:| ]+\|", line):
            continue
        cells = [c.strip() for c in line.strip("|").split("|")]
        if apps is None:
            if cells[0] != "Feature" or cells[-1] != "Notes":
                sys.exit("%s: the table's header should run from Feature to Notes" % where)
            apps = cells[1:-1]
            continue
        if len(cells) != len(apps) + 2:
            sys.exit("%s: %r has %d cells, not %d" % (where, cells[0], len(cells) - 2, len(apps)))
        if cells[0].startswith("**") and not any(cells[1:]):  # a group's heading
            continue
        if cells[0] in rows:
            sys.exit("%s: two rows are called %r" % (where, cells[0]))
        rows[cells[0]] = cells[1:]  # the apps' cells, then Notes
    return apps, rows


def baseline():
    """The rows as of the last release, or as the section first appeared if that release predates it."""
    tag = git("describe", "--tags", "--abbrev=0", "--match", "v[0-9]*").strip()
    if not tag:
        sys.exit("No release tag (v*) is reachable from here: fetch the tags (and enough history) first.")
    old = table(git("show", tag + ":PARITY.md"), tag + ":PARITY.md")
    if old is not None:
        return "the last release (%s)" % tag, old
    first = git("log", "--format=%H", "-S", HEADING, "--", "PARITY.md").split()
    old = table(git("show", first[-1] + ":PARITY.md"), first[-1][:8] + ":PARITY.md") if first else None
    return "the section's first commit", old or ([], {})


def main():
    os.chdir(os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
    now = table(open("PARITY.md").read())
    if not now or not now[0] or not now[1]:
        sys.exit("PARITY.md has no '%s' section with a table" % HEADING)
    apps, rows = now
    since, (old_apps, old) = baseline()
    columns, problems, older = {}, [], set()
    for feature in old:
        if feature not in rows:
            problems.append("Gone since %s: the row %r; keep a row's name when you change it, and a feature's row while any app has it." % (since, feature))
    for app in old_apps or []:
        if app not in apps:
            problems.append("Gone since %s: the column %r." % (since, app))

    def column(n):
        if n not in columns:
            try:
                out = subprocess.run(["kb", "show", n], capture_output=True, text=True, check=True).stdout
                columns[n] = json.loads(out)["column"]
            except (OSError, subprocess.CalledProcessError, ValueError, KeyError) as e:
                sys.exit("Couldn't read #%s from the board (%s): the gate can't pass without it." % (n, e))
        return columns[n]

    for feature, cells in rows.items():
        if "—" in cells[:-1] and not cells[-1]:
            problems.append("No reason: %r has a — and nothing in Notes." % feature)
        for app, cell in zip(apps, cells):
            where = "%r (%s)" % (feature, app)
            was = old[feature][old_apps.index(app)] if feature in old and app in old_apps else None
            if cell == "—" and was == "✓":
                problems.append("Regression since %s: %s was ✓ and is now —; a feature an app had can't become not applicable." % (since, where))
            if cell == "—" and was and was not in ("✓", "—"):
                for n in re.findall(r"\d+", was):  # its ticket may find the platform can't do it, once that ticket is done
                    if column(n) != "done":
                        problems.append("Dropped since %s: %s waited on #%s (%s) and is now —; a gap is closed by its ticket." % (since, where, n, column(n)))
            if cell in ("✓", "—"):
                continue
            if not re.fullmatch(r"#\d+(, ?#\d+)*", cell):
                problems.append("Not filed: %s has %r; file its ticket first." % (where, cell))
                continue
            for n in re.findall(r"\d+", cell):
                state = column(n)
                if state == "done":
                    problems.append("Stale: %s still names #%s, which is done; mark it ✓ if the app has it, or file a new ticket." % (where, n))
                elif feature not in old:
                    problems.append("New since %s: %s is missing (#%s is %s)." % (since, where, n, state))
                elif was == "✓":
                    problems.append("Regression since %s: %s was ✓ and now waits on #%s (%s)." % (since, where, n, state))
                else:
                    older.add(n)
    for p in problems:
        print(p)
    if older:
        print("Older gaps, still open (they don't block): " + ", ".join("#" + n for n in sorted(older, key=int)))
    print("Parity gate failed." if problems else "Parity gate passed.")
    sys.exit(1 if problems else 0)


if __name__ == "__main__":
    main()
