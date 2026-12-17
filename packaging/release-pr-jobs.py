#!/usr/bin/env python3
"""Which of release.yml's jobs a pull request runs: the ones that check what it changes since BASE (its merge base).
Prints GITHUB_OUTPUT lines: targets=<JSON matrix of the build job's legs> and <group>=true|false for each group below.
Releases and pushes to main don't use this: they run every job.
  python3 packaging/release-pr-jobs.py BASE          (in a checkout of the pull request, with BASE fetched)
  python3 packaging/release-pr-jobs.py --self-test
"""
import json
import re
import subprocess
import sys

# the build job's legs, as release.yml's matrix lists them for releases
LEGS = {
    "aarch64-apple-darwin": {"os": "macos-latest", "target": "aarch64-apple-darwin", "server": True},
    "x86_64-apple-darwin": {"os": "macos-latest", "target": "x86_64-apple-darwin", "server": True},
    "x86_64-unknown-linux-musl": {"os": "ubuntu-24.04", "target": "x86_64-unknown-linux-musl", "server": True},
    "aarch64-unknown-linux-musl": {"os": "ubuntu-24.04", "target": "aarch64-unknown-linux-musl", "server": True},
    "x86_64-pc-windows-gnu": {"os": "ubuntu-24.04", "target": "x86_64-pc-windows-gnu", "server": False},
}
ALL = set(LEGS)
LINUX = {"x86_64-unknown-linux-musl", "aarch64-unknown-linux-musl"}
# group: (the jobs it runs, the other groups and build legs those need). A pull request doesn't upload the Mac builds,
# so nothing after the build job needs them.
GROUPS = {
    "desktop": ({"desktop"}, set(), set()),
    "packages": ({"packages", "packages-check"}, {"desktop"}, LINUX),
    "appimage": ({"appimage-check"}, {"desktop"}, set()),
    "snap": ({"snap"}, {"desktop"}, {"x86_64-unknown-linux-musl"}),
    "ppa": ({"ppa", "ppa-check"}, set(), set()),
    "mcpb": ({"mcpb"}, set(), LINUX | {"x86_64-pc-windows-gnu"}),
    "extension": ({"extension"}, set(), set()),
    "chocolatey": ({"chocolatey-pack"}, set(), set()),
}
EVERYTHING = "*"
# path patterns (re.fullmatch) and what they need: groups, build legs ("build:all"), EVERYTHING, or nothing
PATHS = [
    (r"packaging/rustup-init\.sh", {"build:all", "desktop", "ppa", "extension"}),
    (r"packaging/(check-build-dir|libudev-pkg-config|release-tools|release-build)\.sh", {"build:all"}),
    (r"packaging/(linux-packages\.sh|nfpm/.*)", {"packages"}),
    (r"packaging/snap/.*", {"snap"}),
    (r"packaging/ppa/.*", {"ppa"}),
    (r"packaging/mcp/.*", {"mcpb"}),
    # windows-packages.sh checks the release's SHA256SUMS with verify.sh, which takes the key from docs/install
    (r"docs/install|packaging/(windows-packages\.sh|verify\.sh|chocolatey/.*|scoop/.*|winget/.*)", {"chocolatey"}),
    # the AUR packages are test-builds.yml's, the Flatpak isn't built in CI
    (r"linux/packaging/(aur/.*|aur-cli/.*|aur-push\.sh|flatpak/.*|screenshots/.*)", set()),
    # smoke.sh starts the app in packages-check, appimage-check and ppa-check; the PPA installs the desktop file, icons
    # and metainfo from here too
    (r"linux/packaging/.*", {"desktop", "packages", "appimage", "snap", "ppa"}),
    # only release-only jobs use these, so a pull request checks nothing of them
    (r"packaging/(README\.md|upstream\.md|image\.sh|selfhost\.sh|forgejo-packages\.sh)", set()),
    (r"packaging/(alpine|apps-repo|casaos|cloudron|fedora|homebrew|nixpkgs|npm|truenas|umbrel|unraid|yunohost)/.*", set()),
    (r"packaging/release-pr-jobs\.py", {EVERYTHING}),
    (r"\.forgejo/workflows/release\.yml", set()),  # job by job, below
    (r"packaging/.*", {EVERYTHING}),  # anything new under packaging/ runs it all until it has a line above
]


def jobs_of(text):
    """release.yml's top level without comments, and each job's lines without comments, and each job's needs."""
    top, blocks, job = [], {}, None
    after_jobs = False
    for line in text.splitlines():
        if not line.strip() or (line.strip().startswith("#") and not line.strip().startswith("#!")):
            continue
        if line == "jobs:":
            after_jobs = True
            continue
        m = re.fullmatch(r"  ([A-Za-z0-9_-]+):\s*(#.*)?", line) if after_jobs else None
        if m:
            job = m.group(1)
            blocks[job] = []
        elif after_jobs and job:
            blocks[job].append(line)
        else:
            top.append(line)
    needs = {}
    for name, lines in blocks.items():
        needs[name] = set()
        listed = False  # needs: as a list on the lines below
        for line in lines:
            m = re.fullmatch(r"    needs: *\[?([^\]#]*)\]?.*", line)
            if m:
                needs[name] = {n.strip() for n in m.group(1).split(",") if n.strip()}
                listed = not needs[name]
            elif listed and (m := re.fullmatch(r"      - *([A-Za-z0-9_-]+).*", line)):
                needs[name].add(m.group(1))
            else:
                listed = False
    return top, blocks, needs


def select(files, old_yml, new_yml):
    want = set()
    for f in files:
        for pattern, groups in PATHS:
            if re.fullmatch(pattern, f):
                want |= groups
                break
    if ".forgejo/workflows/release.yml" in files:
        old_top, old_blocks, _ = jobs_of(old_yml)
        new_top, new_blocks, needs = jobs_of(new_yml)
        if old_top != new_top:
            want.add(EVERYTHING)  # on, env, concurrency: every job sees them
        changed = {j for j in set(old_blocks) | set(new_blocks) if old_blocks.get(j) != new_blocks.get(j)}
        # and the jobs that use a changed job's output, which may have changed with it
        grew = True
        while grew:
            more = {j for j, n in needs.items() if n & changed} - changed
            changed |= more
            grew = bool(more)
        if "build" in changed:
            want.add("build:all")
        for group, (jobs, _, _) in GROUPS.items():
            if jobs & changed:
                want.add(group)
    if EVERYTHING in want:
        want = set(GROUPS) | {"build:all"}
    downloaded = set()  # the builds a later job downloads, which are the only ones a pull request uploads
    grew = True
    while grew:  # what the wanted groups need
        more = set()
        for group in want & set(GROUPS):
            more |= GROUPS[group][1]
            downloaded |= GROUPS[group][2]
        grew = bool(more - want)
        want |= more
    legs = ALL if "build:all" in want else downloaded
    return {g: g in want for g in GROUPS}, [{**LEGS[t], "upload": t in downloaded} for t in LEGS if t in legs]


def main():
    if sys.argv[1:] == ["--self-test"]:
        return self_test()
    base = sys.argv[1]
    git = lambda *a: subprocess.run(["git", *a], check=True, capture_output=True, text=True).stdout
    files = git("diff", "-z", "--name-only", "--no-renames", base, "HEAD").split("\0")[:-1]
    old = git("show", f"{base}:.forgejo/workflows/release.yml")
    new = open(".forgejo/workflows/release.yml").read()
    groups, legs = select(files, old, new)
    print(f"targets={json.dumps(legs, separators=(',', ':'))}")
    for g, on in groups.items():
        print(f"{g}={'true' if on else 'false'}")
    print("\n".join(files), file=sys.stderr)


def self_test():
    yml = open(".forgejo/workflows/release.yml").read()
    run = lambda files, new=yml: select(files, yml, new)
    on = lambda groups: sorted(g for g, v in groups.items() if v)
    targets = lambda legs: sorted(l["target"] for l in legs)
    g, l = run(["packaging/chocolatey/plaintext/plaintext.nuspec"])
    assert on(g) == ["chocolatey"] and l == [], (g, l)
    g, l = run(["packaging/snap/snapcraft.yaml"])
    assert on(g) == ["desktop", "snap"] and targets(l) == ["x86_64-unknown-linux-musl"], (g, l)
    g, l = run(["packaging/mcp/manifest.json"])
    assert on(g) == ["mcpb"] and targets(l) == sorted(LINUX | {"x86_64-pc-windows-gnu"}), (g, l)
    g, l = run(["packaging/homebrew/plaintext.rb"])
    assert on(g) == [] and l == [], (g, l)
    g, l = run(["packaging/release-build.sh"])
    assert on(g) == [] and targets(l) == sorted(ALL) and not any(x["upload"] for x in l), (g, l)  # nothing downloads them
    g, l = run(["packaging/mcp/manifest.json", "packaging/check-build-dir.sh"])
    assert [x["target"] for x in l if x["upload"]] == [t for t in LEGS if t in LINUX | {"x86_64-pc-windows-gnu"}], l
    # the matrix release.yml falls back to (releases, pushes) is the same list of legs
    fallback = re.search(r"\|\| '(\[\{\"os\".*?\])'", yml).group(1)
    assert json.loads(fallback) == list(LEGS.values()), fallback
    _, _, needs = jobs_of(yml)
    assert needs["release"] == {"build", "mcpb", "packages-check", "appimage-check"} and needs["packages-check"] == {"packages"}
    _, blocks, needs = jobs_of("jobs:\n  a:  # one\n    run: x\n  b:\n    needs:\n      - a\n      - c\n    run: y\n")
    assert set(blocks) == {"a", "b"} and needs["b"] == {"a", "c"}, (blocks, needs)
    g, l = run(["docs/install"])
    assert on(g) == ["chocolatey"] and l == [], (g, l)
    g, l = run(["packaging/something-new.sh"])
    assert all(g.values()) and targets(l) == sorted(ALL), (g, l)
    g, l = run(["linux/packaging/smoke.sh"])
    assert on(g) == ["appimage", "desktop", "packages", "ppa", "snap"] and targets(l) == sorted(LINUX), (g, l)
    # a workflow edit: the job, what it needs and what needs it
    edit = lambda job: yml.replace(f"\n  {job}:\n", f"\n  {job}:\n    timeout-minutes: 61\n", 1)
    g, l = run([".forgejo/workflows/release.yml"], edit("ppa-check"))
    assert on(g) == ["ppa"] and l == [], (g, l)
    g, l = run([".forgejo/workflows/release.yml"], edit("packages-check"))
    assert on(g) == ["desktop", "packages"] and targets(l) == sorted(LINUX), (g, l)
    g, l = run([".forgejo/workflows/release.yml"], edit("build"))
    assert on(g) == ["desktop", "mcpb", "packages", "snap"] and targets(l) == sorted(ALL), (g, l)
    g, l = run([".forgejo/workflows/release.yml"], edit("homebrew"))  # a release-only job
    assert on(g) == [] and l == [], (g, l)
    g, l = run([".forgejo/workflows/release.yml"], yml.replace("# Publishing", "# Making", 1))  # a comment
    assert on(g) == [] and l == [], (g, l)
    g, l = run([".forgejo/workflows/release.yml"], yml.replace("\n  RUST: ", "\n  RUST: 9", 1))
    assert all(g.values()) and targets(l) == sorted(ALL), (g, l)
    print("ok")


main()
