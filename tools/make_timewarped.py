"""Remakes data/timewarped.yaml: the cards of the Timewarped Tavern with their stats.

Usage:  python tools/make_timewarped.py [path of cards.json] [path of Firestone card-stats JSON]

- tools/timewarp_pool.txt lists this season's Timewarped cards ([minor] = turn 6, [major] = turn 9), from the
  patch notes. Edit it when a patch changes the pool.
- cards.json (HearthstoneJSON) gives the id and the Chronum cost of each card.
- The stats come from Firestone's public card stats (all ranks, games of the last 7 days):
  https://static.zerotoheroes.com/api/bgs/card-stats/mmr-100/past-seven/overview-from-hourly.gz.json
  Timewarped cards only exist this season, so these are all Season 15 games. "past-seven" rather than
  "last-patch" because Firestone's last patch can lag behind (its 37.2 games were filed under 37.0.3) and
  keep only part of the season; switch to "last-patch" once the season is older than a week.
  Without a stats file the tool downloads it. avg = average place of the players who bought the card.
"""
import gzip
import json
import sys
import urllib.request
from datetime import date
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parent.parent
CARDS = Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "data" / "cards.json"
STATS = Path(sys.argv[2]) if len(sys.argv) > 2 else None
POOL = ROOT / "tools" / "timewarp_pool.txt"
OUT = ROOT / "data" / "timewarped.yaml"
URL = "https://static.zerotoheroes.com/api/bgs/card-stats/mmr-100/past-seven/overview-from-hourly.gz.json"

HEADER = """\
# Cards of the Timewarped Tavern (turn 6 = minor, turn 9 = major; paid with Chronum), with their stats.
# File made by tools/make_timewarped.py (don't edit by hand: edit tools/timewarp_pool.txt, run the tool again).
#
# Stats source: Firestone public card stats (all ranks), games of the last 7 days, read on {day}: {note}
#   avg   = average place of the players who bought it (lower = better)
#   games = how many times it was bought (under 300 = not very reliable)
#   cost  = price in Chronum
"""


def read_pool():
    pool, kind = [], None
    for line in POOL.read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        if line.startswith("[") and line.endswith("]"):
            kind = line[1:-1]
            continue
        pool.append((line, kind))
    return pool


def read_stats():
    if STATS is not None:
        raw = STATS.read_bytes()
    else:
        req = urllib.request.Request(URL, headers={"User-Agent": "owlingstone-tools", "Accept-Encoding": "gzip"})
        raw = urllib.request.urlopen(req, timeout=60).read()
    if raw[:2] == b"\x1f\x8b":
        raw = gzip.decompress(raw)
    data = json.loads(raw)
    return {s["cardId"]: s for s in data.get("cardStats", [])}, data.get("lastUpdateDate", "")


def main():
    cards = json.loads(CARDS.read_text(encoding="utf-8"))
    by_name = {}
    for c in cards:
        if c.get("set") != "BATTLEGROUNDS" or c["id"].endswith("_G") or c.get("battlegroundsNormalDbfId"):
            continue
        if c.get("type") not in ("MINION", "BATTLEGROUND_SPELL"):
            continue
        # The Timewarped version first when a name exists twice.
        if c["name"] not in by_name or c.get("battlegroundsTimewarpCard"):
            by_name[c["name"]] = c
    stats, updated = read_stats()
    out = []
    for name, kind in read_pool():
        c = by_name.get(name)
        if c is None:
            print("not found:", name)
            continue
        entry = {"id": c["id"], "name": name, "kind": kind, "cost": c.get("cost", 1)}
        s = stats.get(c["id"])
        if s and s.get("totalPlayed", 0) > 0:
            entry["avg"] = round(s["averagePlacement"], 2)
            entry["games"] = s["totalPlayed"]
        out.append(entry)
    out.sort(key=lambda e: (e["kind"] != "minor", e.get("avg", 9), e["name"]))
    note = f"Firestone data updated {updated[:10]}." if updated else "no stats file."
    with open(OUT, "w", encoding="utf-8") as f:
        f.write(HEADER.format(day=date.today().isoformat(), note=note))
        yaml.safe_dump(out, f, allow_unicode=True, sort_keys=False, width=200)
    print(len(out), "cards ->", OUT, f"({sum(1 for e in out if 'avg' in e)} with stats)")


if __name__ == "__main__":
    main()
