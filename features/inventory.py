#!/usr/bin/env python3
"""Lists every Rex feature from its public docs and changelog.

python3 inventory.py   downloads the sources, updates triage.json and FEATURES.md,
                       and prints what is new or gone since the last run,
                       then what still has no lot ("to sort").

triage.json is ours and is in git. The texts belong to Rex: they stay in
features.json and FEATURES.md, which git ignores and this script rebuilds.

Written by hand in triage.json, and kept:
  status   todo, done or skip
  lot      1 to 5, "server" (nothing to do in the client) or "skip"
  why      the reason of a skip
  same_as  the key of the entry that already covers this one
"""
import datetime, hashlib, html, json, pathlib, re, subprocess, urllib.request

HERE = pathlib.Path(__file__).resolve().parent
SITE = "https://www.superlogical.com/rex"
OURS = ("status", "seen", "gone", "lot", "why", "same_as")
TEXTS = ("area", "name", "detail")


def pick(feature, names):
    return {name: feature[name] for name in names if name in feature}


def save(path, content):
    path.write_text(json.dumps(content, indent=1, ensure_ascii=False, sort_keys=True) + "\n")


def fetch(path):
    request = urllib.request.Request(f"{SITE}/{path}", headers={"User-Agent": "feature-inventory"})
    return urllib.request.urlopen(request, timeout=60).read().decode()


def text(fragment):
    fragment = re.sub(r"<span hidden>.*?</span>", "", fragment, flags=re.S)
    return " ".join(html.unescape(re.sub(r"<[^>]+>", "", fragment)).split())


def reference(page, kind):
    """The actions or the settings: one table row each, under its headings."""
    found, section, group = {}, "", ""
    for line in fetch(f"docs/reference/{page}.md").splitlines():
        if line.startswith("## "):
            section, group = text(line[3:]), ""
        elif line.startswith("### "):
            group = text(line[4:])
        anchor = re.search(r'<span id="([^"]+)" data-entry="([^"]*)"></span>(.*)', line)
        if not anchor:
            continue
        cells = re.split(r"(?<!\\)\|", anchor[3])
        name = html.unescape(anchor[2])
        about = text(cells[0]).removeprefix(name).strip()
        extra = " · ".join(filter(None, (text(c) for c in cells[1:])))
        found[f"{kind}:{anchor[1]}"] = {
            "area": " › ".join(filter(None, (section, group))),
            "name": name,
            "detail": " — ".join(filter(None, (about, extra))),
        }
    return found


def changelog():
    found = {}
    page = fetch("changelog")
    releases = re.findall(r'<li class="release[^"]*" id="((?:mac|windows|server)-[^"]+)">(.*?)</article>', page, re.S)
    for release, body in releases:
        for item in re.findall(r"<li>(.*?)</li>", body, re.S):
            line = text(item)
            if line.startswith(("Fix:", "Includes ")):
                continue
            key = hashlib.sha1(line.encode()).hexdigest()[:10]
            platform = release.split("-")[0]
            found.setdefault(f"log:{platform}:{key}", {"area": release, "name": line, "detail": ""})
    return found


def blocks():
    rows = subprocess.run(["rex", "block", "types"], capture_output=True, text=True, check=True).stdout
    found = {}
    for row in rows.splitlines()[1:]:
        flavor, title, _state, about = re.split(r"\s{2,}", row.strip(), maxsplit=3)
        found[f"block:{flavor}"] = {"area": "Blocks", "name": title, "detail": f"{flavor} — {about}"}
    return found


def label(feature):
    """What FEATURES.md shows of our triage."""
    lot = feature.get("lot", "to sort")
    if lot == "skip":
        return f"skip: {feature.get('why', 'no reason given')}"
    return f"lot {lot}" if isinstance(lot, int) else lot


def main():
    triage_file, texts_file = HERE / "triage.json", HERE / "features.json"
    triage = json.loads(triage_file.read_text()) if triage_file.exists() else {}
    texts = json.loads(texts_file.read_text()) if texts_file.exists() else {}
    unknown = {"area": "", "name": "(text not kept)", "detail": ""}
    old = {key: unknown | texts.get(key, {}) | ours for key, ours in triage.items()}
    groups = {
        "Actions": reference("mac-actions", "action"),
        "Settings": reference("mac-settings", "setting"),
        "Block types": blocks(),
        "Changelog": changelog(),
    }
    for title, group in groups.items():
        if not group:
            raise SystemExit(f"{title}: nothing found, the page has probably changed. Nothing was written.")
    today = datetime.date.today().isoformat()
    now = {}
    for group in groups.values():
        for key, feature in group.items():
            before = old.get(key, {})
            kept = pick(before, OURS)
            kept.pop("gone", None)
            now[key] = {"status": "todo", "seen": today} | feature | kept
    current = set(now)
    # A feature that left the docs keeps its line, marked as gone.
    for key in old.keys() - now.keys():
        now[key] = old[key] | {"gone": old[key].get("gone", today)}
    save(triage_file, {key: pick(feature, OURS) for key, feature in now.items()})
    save(texts_file, {key: pick(feature, TEXTS) for key, feature in now.items()})

    lines = ["# Rex features", "", f"Generated by inventory.py on {today}. Change a status or a lot in triage.json.",
             "Duplicates are left out. The counts are for lots 1 to 5.", ""]
    mark = {"done": "x", "todo": " ", "skip": "-"}
    for title, group in groups.items():
        # A duplicate comes back in the list if the entry that covers it leaves the docs.
        shown = {key: now[key] for key in group if now[key].get("same_as") not in current}
        to_build = [feature for feature in shown.values() if isinstance(feature.get("lot"), int)]
        done = sum(feature["status"] == "done" for feature in to_build)
        lines += [f"## {title} ({done}/{len(to_build)})", ""]
        area = None
        for feature in shown.values():
            if feature["area"] != area:
                area = feature["area"]
                lines += ["", f"### {area}", ""]
            detail = f" — {feature['detail']}" if feature["detail"] else ""
            lines.append(f"- [{mark[feature['status']]}] ({label(feature)}) {feature['name']}{detail}")
        lines.append("")
    (HERE / "FEATURES.md").write_text("\n".join(lines))

    print(" · ".join(f"{title}: {len(group)}" for title, group in groups.items()))
    if old:
        for key in sorted(now.keys() - old.keys()):
            print("NEW ", key, now[key]["name"][:140])
        for key in sorted(k for k in now if now[k].get("gone") == today and "gone" not in old.get(k, {})):
            print("GONE", key, now[key]["name"][:140])
    to_sort = sorted(key for key in current if "lot" not in now[key])
    print(f"to sort: {len(to_sort)}")
    for key in to_sort:
        print("to sort", key, now[key]["name"][:140])


main()
