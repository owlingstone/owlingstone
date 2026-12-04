"""Adds HSReplay's comp tier list (by the top player JeefHS) to data/comps.yaml as `expert` tiers.

Usage:  python tools/apply_hsreplay.py [path of cards.json]

- tools/hsreplay_comps.json is a snapshot of https://hsreplay.net/battlegrounds/comps/: per comp its tier
  and its core / add-on cards (dbfIds). HSReplay refuses scripts, so the snapshot is read in a normal
  browser: on any hsreplay.net page, run in the console for each comp page link
      fetch('/battlegrounds/comps/<id>/<slug>').then(r => r.text())
  and read the JSON of <script id="react_context"> (comp_tier, comp_difficulty, comp_core_cards,
  comp_addon_cards). Only these facts are kept, not the guide texts.
- For each comp of COMP_MAP the tool writes `expert: S/A/B/C` in its stats; a comp without community
  numbers also takes it as its `guess`. HSReplay cards missing from the comp are added to its add-ons
  (Solo pool cards only).
"""
import json
import re

import yaml
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CARDS = Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "data" / "cards.json"
TIERS = {1: "S", 2: "A", 3: "B", 4: "C", 5: "D"}

# HSReplay comp id -> our comp id
COMP_MAP = {
    6: "undead-catacomb",
    76: "demon-batty",
    110: "murloc-painter",
    12: "beast-goldrinn-deathrattle",
    106: "quilboar-keywords",
    107: "dragon-nether",
    109: "aberration-ooze",
    98: "neutral-tea-set",
    108: "dragon-dragonstorm",
    89: "pirate-bounty",
    73: "dragon-evoker",
    111: "neutral-musician",
    21: "mech-shield",
}


def flow(names):
    return "[" + ", ".join(f'"{n}"' if re.search(r"[,:#\[\]{}]", n) else n for n in names) + "]"


def main():
    cards = json.loads(CARDS.read_text(encoding="utf-8"))
    by_dbf = {c["dbfId"]: c for c in cards if "dbfId" in c}
    pool = {c["name"] for c in cards if (c.get("isBattlegroundsPoolMinion") or c.get("isBattlegroundsPoolSpell"))
            and not c.get("isBattlegroundsDuosExclusive")}
    snap = json.loads((ROOT / "tools" / "hsreplay_comps.json").read_text(encoding="utf-8"))
    path = ROOT / "data" / "comps.yaml"
    text = path.read_text(encoding="utf-8")
    for hc in snap["comps"]:
        cid = COMP_MAP.get(hc["id"])
        if not cid:
            print(f"  no comp of ours for HSReplay {hc['name']}")
            continue
        m = re.search(rf"- id: {re.escape(cid)}\n((?:  .*\n)+)", text)
        if not m:
            print(f"  {cid}: not in comps.yaml")
            continue
        block = m.group(1)
        tier = TIERS[hc["tier"]]
        core = re.search(r"^  core: (.*)$", block, re.M).group(1)
        addons_line = re.search(r"^  addons: (.*)$", block, re.M)
        have = core + (addons_line.group(1) if addons_line else "")
        extra = [by_dbf[d]["name"] for d in hc["core"] + hc["addon"]
                 if d in by_dbf and by_dbf[d]["name"] in pool and by_dbf[d]["name"] not in have]
        extra = list(dict.fromkeys(extra))
        if extra and addons_line:
            current = yaml.safe_load(addons_line.group(1))
            block = block.replace(addons_line.group(0), f"  addons: {flow(current + extra)}")
        st = re.search(r"^  stats: \{(.*)\}$", block, re.M)
        fields = [f.strip() for f in st.group(1).split(",") if f.strip() and not f.strip().startswith(("expert:", "guess:"))]
        if not any(f.startswith("avg:") for f in fields):
            fields.append(f"guess: {tier}")
        fields.append(f"expert: {tier}")
        block = block.replace(st.group(0), "  stats: {" + ", ".join(fields) + "}")
        text = text[:m.start(1)] + block + text[m.end(1):]
        print(f"  {cid:28} {hc['name']:32} {tier}" + (f"  +{', '.join(extra)}" if extra else ""))
    path.write_text(text, encoding="utf-8")


if __name__ == "__main__":
    main()
