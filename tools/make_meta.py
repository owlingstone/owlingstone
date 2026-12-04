"""Refreshes the meta numbers from Firestone's public stats: comp averages (data/comps.yaml `stats`) and
the hero averages (data/heroes.yaml). Not data/hero_comps.yaml: Firestone's per-hero comp numbers are
small samples (about 35 games per hero and comp at most), too few to rank heroes.

Usage:  python tools/make_meta.py [path of cards.json] [--dry]

- cards.json (HearthstoneJSON) turns hero card ids into names.
- Firestone (https://www.firestoneapp.com) publishes the stats of its players' games, all ranks:
    https://static.zerotoheroes.com/api/bgs/comp-stats/{period}/overview-from-hourly.gz.json
    https://static.zerotoheroes.com/api/bgs/hero-stats/mmr-100/{period}/overview-from-hourly.gz.json
  period = last-patch, past-three or past-seven. Comp stats count a game for a comp when the final board
  matches one of Firestone's comp definitions (their "archetypes"); COMP_MAP below links them to our ids.
- Season start: Firestone's "last-patch" only switches to the new patch once Firestone lists it in
  https://static.zerotoheroes.com/hearthstone/data/patches.json. Until then the tool separates the new
  season's games itself: in the first 3 days of a season every new-season game is in "past-three", so
  "past-seven" minus "past-three" holds only old games, and the share of old games inside "past-three" is
  measured on the comps that only exist in the old season. That estimate is written as `est` in the files.
  After 3 days without the patch in Firestone's list the tool stops: wait for Firestone, run it again.
Only facts (numbers) are taken; nothing of Firestone's code or texts.
"""
import gzip
import json
import re
import sys
import urllib.request
from datetime import date, datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ARGS = [a for a in sys.argv[1:] if not a.startswith("--")]
DRY = "--dry" in sys.argv
CARDS = Path(ARGS[0]) if ARGS else ROOT / "data" / "cards.json"

SEASON_PATCH = "37.2"  # first patch of the current season
SEASON_START = datetime(2026, 12, 1, 17, 0, tzinfo=timezone.utc)  # when it went live (Europe/Americas)

API = "https://static.zerotoheroes.com/api/bgs"
PATCHES = "https://static.zerotoheroes.com/hearthstone/data/patches.json"

# Our comp id -> Firestone archetype. Comps not listed have no Firestone definition: they keep their
# guessed tier.
COMP_MAP = {
    "aberration-ooze": "aberration_ooze",
    "beast-goldrinn": "beast_goldrinn's_blessing",
    "beast-goldrinn-deathrattle": "beast_goldrinn",
    "demon-tichondrius": "demon_self_damage",
    "demon-batty": "demon_shop_buff",
    "dragon-dragonstorm": "dragon_end_of_turn",
    "dragon-evoker": "dragon_evoker",
    "elemental-keywords": "elemental_bonus_keyword",
    "elemental-cycle": "elemental_deathrattle",
    "mech-shield": "mech_divine_shield",
    "mech-automaton": "mech_automaton",
    "murloc-spells": "murloc_spell",
    "pirate-bounty": "pirate_bounty",
    "quilboar-keywords": "quilboar_bonus_keyword",
    "undead-attack": "undead_attack",
    "undead-catacomb": "undead_overflow",
}
HEROES_MIN_GAMES = 100


def fetch(url):
    req = urllib.request.Request(url, headers={"User-Agent": "Owlingstone data tool"})
    raw = urllib.request.urlopen(req, timeout=60).read()
    if raw[:2] == b"\x1f\x8b":
        raw = gzip.decompress(raw)
    return json.loads(raw)


def season_mode():
    patches = fetch(PATCHES)
    current = patches["currentBattlegroundsMetaPatch"]
    version = next((p["version"] for p in patches["patches"] if p["number"] == current), "")
    if version.startswith(SEASON_PATCH):
        return "last-patch"
    age = (datetime.now(timezone.utc) - SEASON_START).total_seconds() / 86400
    if age < 2.9:
        return "split"
    sys.exit(f"Firestone's current patch is still {version}, and the season is {age:.1f} days old: "
             "the new games can't be told apart any more. Run the tool again once Firestone lists "
             f"{SEASON_PATCH} in {PATCHES}.")


def split(n3, a3, n7, a7, r):
    """(games, avg) of the new season out of past-three (n3, a3) and past-seven (n7, a7)."""
    if n7 <= n3:  # no game older than 3 days: all new
        return n3, a3
    n_old = n7 - n3
    a_old = (n7 * a7 - n3 * a3) / n_old
    old_in_3 = r * n_old
    n_new = n3 - old_in_3
    if n_new <= 0:
        return 0, None
    return n_new, (n3 * a3 - old_in_3 * a_old) / n_new


def comp_stats(mode):
    if mode == "last-patch":
        comps = {c["archetype"]: c for c in fetch(f"{API}/comp-stats/last-patch/overview-from-hourly.gz.json")["compStats"]}
        return {a: (c["dataPoints"], c["averagePlacement"], c, True) for a, c in comps.items()}, None
    p3 = {c["archetype"]: c for c in fetch(f"{API}/comp-stats/past-three/overview-from-hourly.gz.json")["compStats"]}
    p7 = {c["archetype"]: c for c in fetch(f"{API}/comp-stats/past-seven/overview-from-hourly.gz.json")["compStats"]}
    new = set(COMP_MAP.values())
    old = [a for a in p3 if a not in new and a in p7]
    s3 = sum(p3[a]["dataPoints"] for a in old)
    s7 = sum(p7[a]["dataPoints"] for a in old)
    r = s3 / (s7 - s3)
    out = {}
    for a, c in p3.items():
        o = p7.get(a, c)
        n, avg = split(c["dataPoints"], c["averagePlacement"], o["dataPoints"], o["averagePlacement"], r)
        out[a] = (n, avg, c, o["dataPoints"] <= c["dataPoints"])
    return out, r


def hero_stats(mode, r, names):
    if mode == "last-patch":
        hs = fetch(f"{API}/hero-stats/mmr-100/last-patch/overview-from-hourly.gz.json")["heroStats"]
        return {names[h["heroCardId"]]: (h["dataPoints"], h["averagePosition"]) for h in hs if h["heroCardId"] in names}
    p3 = {h["heroCardId"]: h for h in fetch(f"{API}/hero-stats/mmr-100/past-three/overview-from-hourly.gz.json")["heroStats"]}
    p7 = {h["heroCardId"]: h for h in fetch(f"{API}/hero-stats/mmr-100/past-seven/overview-from-hourly.gz.json")["heroStats"]}
    out = {}
    for hid, h in p3.items():
        if hid not in names:
            continue
        o = p7.get(hid, h)
        n, avg = split(h["dataPoints"], h["averagePosition"], o["dataPoints"], o["averagePosition"], r)
        if avg is not None:
            out[names[hid]] = (n, avg)
    return out


def yaml_key(name):
    return f'"{name}"' if re.search(r"[:'#,\[\]{}&*!|>%@`]", name) else name


def round_games(n):
    return int(round(n, -1)) if n >= 1000 else int(round(n))


def main():
    cards = json.loads(CARDS.read_text(encoding="utf-8"))
    names = {c["id"]: c["name"] for c in cards if c["id"].startswith(("TB_BaconShop_HERO", "BG"))
             and c.get("type") == "HERO" and c.get("battlegroundsHero")}
    mode = season_mode()
    est = mode == "split"
    comps, r = comp_stats(mode)
    today = date.today().isoformat()
    print(f"mode {mode}" + (f", old-game share in past-three r = {r:.3f}" if r else ""))

    # comps.yaml: replace the stats line of each mapped comp
    path = ROOT / "data" / "comps.yaml"
    text = path.read_text(encoding="utf-8")
    for cid, arch in COMP_MAP.items():
        if arch not in comps or comps[arch][1] is None:
            print(f"  {cid}: no Firestone numbers for {arch}")
            continue
        n, avg, _, pure = comps[arch]
        flag = ", est: true" if est and not pure else ""
        block = re.compile(rf"(- id: {re.escape(cid)}\n(?:  .*\n)*?  )stats: (.*)")
        found = block.search(text)
        expert = re.search(r"expert: \w", found.group(2)) if found else None  # kept (tools/apply_hsreplay.py)
        keep = f", {expert.group(0)}" if expert else ""
        line = f"stats: {{avg: {avg:.2f}, games: {round_games(n)}{flag}{keep}}}"
        text, k = block.subn(lambda m: m.group(1) + line, text, count=1)
        print(f"  {cid:28} {arch:28} {line}" + ("" if k else "   (comp not found!)"))
    if not DRY:
        path.write_text(text, encoding="utf-8")

    # heroes.yaml
    heroes = hero_stats(mode, r, names)
    rows = sorted(((n, a, g) for n, (g, a) in heroes.items() if g >= HEROES_MIN_GAMES), key=lambda t: t[1])
    how = ("estimated: Firestone doesn't list patch 37.2 yet, so last season's games were taken out of its\n"
           "# 3-day numbers (see tools/make_meta.py)") if est else "Firestone's current patch"
    out = [
        "# Average place of each hero (lower = better).",
        "#",
        f"# Source: Firestone hero stats (all ranks), Season 15 (patch {SEASON_PATCH}) games, read on {today} by",
        f"# tools/make_meta.py; {how}. Names are those of cards.json (a test checks it).",
        f"# Heroes under {HEROES_MIN_GAMES} games are left out (shown without a number).",
        "",
    ]
    out += [f"{yaml_key(n)}: {{avg: {a:.2f}, games: {round_games(g)}}}" for n, a, g in rows]
    if not DRY:
        (ROOT / "data" / "heroes.yaml").write_text("\n".join(out) + "\n", encoding="utf-8")
    print(f"{len(rows)} heroes")


if __name__ == "__main__":
    main()
