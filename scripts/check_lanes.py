#!/usr/bin/env python3
"""CI gate `lane-check` (also run by `factory.py check`): two agents, two lanes, no shared work.
Lanes come from scripts/lanes.json. Rules for agent/<name>/ branches whose name is in lanes.json "agents":
  1. a file of the other lane is an error (ask for it with `factory.py request`)
  2. a `shared` file (Cargo.*, scripts, .github, core docs) needs a PR title starting with `shared:`
  3. no non-hotspot file may be touched by another open PR (hotspots like main.rs: conflicts are resolved by rebase)
Other branches (humans, unknown agents) are not gated."""
import fnmatch, json, os, re, subprocess, sys, urllib.request
ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
CFG = json.load(open(os.path.join(ROOT, "scripts", "lanes.json")))
REPO = os.environ.get("GITHUB_REPOSITORY") or os.environ.get("FACTORY_REPO", "aymenguentri1/blender_rust")
TOKEN = os.environ.get("GITHUB_TOKEN") or os.environ.get("GH_TOKEN") or ""

def m(path, pats): return any(fnmatch.fnmatch(path, p) for p in pats)
def classify(f):
    if m(f, CFG["shared"]): return "shared"
    if m(f, CFG["hotspot"]): return "hotspot"
    if m(f, CFG["ui_force"]): return "ui"
    if m(f, CFG["core"]): return "core"
    return "ui" if f.startswith("src/") else "free"
def api(path):
    r = urllib.request.Request(f"https://api.github.com/repos/{REPO}{path}", headers={"Accept": "application/vnd.github+json", **({"Authorization": "Bearer " + TOKEN} if TOKEN else {})})
    return json.load(urllib.request.urlopen(r))
def pr_files(n):
    out, p = [], 1
    while True:
        c = api(f"/pulls/{n}/files?per_page=100&page={p}"); out += [x["filename"] for x in c]
        if len(c) < 100: return out
        p += 1
def main():
    n = int(os.environ["PR_NUMBER"]) if os.environ.get("PR_NUMBER") else None
    branch = subprocess.run(["git", "rev-parse", "--abbrev-ref", "HEAD"], cwd=ROOT, capture_output=True, text=True).stdout.strip()
    title = ""
    if n: pr = api(f"/pulls/{n}"); branch, title = pr["head"]["ref"], pr["title"]
    mm = re.match(r"agent/([^/]+)/", branch)
    if not mm or mm.group(1) not in CFG["agents"]: print("lane-check: branch not owned by a laned agent, skipped"); return 0
    lane = CFG["agents"][mm.group(1)]
    if n: files = pr_files(n)
    else:
        files = subprocess.run(["git", "diff", "--name-only", "origin/main...HEAD"], cwd=ROOT, capture_output=True, text=True).stdout.split()
        title = title or "(local)"
    errs = []
    for f in files:
        c = classify(f)
        if c in ("core", "ui") and c != lane: errs.append(f"{f} belongs to lane '{c}', you are '{lane}': `factory.py request` it instead of editing it")
        if c == "shared" and not title.lower().startswith("shared:") and title != "(local)": errs.append(f"{f} is a shared file: use a separate PR titled 'shared: ...'")
    if TOKEN:
        mine = {f for f in files if classify(f) not in ("hotspot", "free")}
        try: others = [p for p in api("/pulls?state=open&per_page=100") if p["number"] != n and p["head"]["ref"] != branch]
        except Exception as e: others = []; print("lane-check: could not list PRs:", e)
        for p in others:
            hit = sorted(mine & set(pr_files(p["number"])))
            if hit: errs.append(f"PR #{p['number']} ({p['head']['ref']}) also touches {', '.join(hit[:5])}: pick another task or wait for it to merge")
    if errs: print("FAIL lane-check:\n- " + "\n- ".join(errs)); return 1
    print(f"lane-check OK (lane {lane}, {len(files)} files)"); return 0
sys.exit(main())
