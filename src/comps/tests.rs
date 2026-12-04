use super::*;
use crate::cards;
use crate::data;
use crate::knowledge::{Cond, Effect, OneOrMany};

fn know() -> Knowledge {
    Knowledge::build(&cards::test_db(), &|n| data::read(n))
}

fn cards_named(names: &[&str]) -> Vec<Arc<Card>> {
    let db = cards::test_db();
    let pool: Vec<Arc<Card>> = db.pool_minions(false).into_iter().chain(db.pool_spells(false)).collect();
    names.iter().map(|n| pool.iter().find(|c| c.name == *n).unwrap_or_else(|| panic!("{n}")).clone()).collect()
}

fn lobby() -> Vec<String> {
    ["ABERRATION", "BEAST", "DRAGON", "MECHANICAL", "MURLOC"].iter().map(|s| s.to_string()).collect()
}

fn best(k: &Knowledge, board: &[Arc<Card>], hand: &[Arc<Card>], rules: &[Rule], ctx: &Ctx) -> Vec<String> {
    match_comps(&k.comps, board, hand, rules, ctx, 3, 0).iter().map(|m| m.comp.id.clone()).collect()
}

fn prefer(comp: &str, effect: Effect, cond: Cond) -> Vec<Rule> {
    vec![Rule { comps: vec![comp.into()], effect, cond, bonus: 3.0, note: String::new() }]
}

fn cthun() -> Cond {
    Cond { deity: Some("C'Thun".into()), ..Default::default() }
}

#[test]
fn comps_file_valid() {
    let k = know();
    assert!(k.comps.len() >= 25);
    let mut ids: Vec<&str> = k.comps.iter().map(|c| c.id.as_str()).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), k.comps.len());
    // Season 15 (patch 37.2): no public comp numbers yet, so every comp has a guessed tier and says how
    // it scales.
    assert!(k.comps.iter().all(|c| c.stats.avg.is_some() || c.stats.guess_avg().is_some()));
    assert!(k.comps.iter().all(|c| !c.scaling.is_empty()));
}

#[test]
fn comps_filtered_by_lobby_races() {
    let k = know();
    let l = lobby();
    let ids: Vec<&str> = available_comps(&k.comps, Some(&l))
        .iter()
        .map(|c| c.id.as_str())
        .collect();
    for id in ["aberration-discard", "dragon-murkeye", "neutral-tea-set"] {
        assert!(ids.contains(&id), "{id}");
    }
    assert!(!ids.contains(&"pirate-bounty") && !ids.contains(&"undead-catacomb"));
}

#[test]
fn board_detection_core_cards_win() {
    let k = know();
    let board = cards_named(&["Harbinger Aph'lass", "Cutthroat K'Thir", "Brain Rotter"]);
    let m = match_comps(&k.comps, &board, &[], &[], &Ctx::default(), 3, 0);
    assert_eq!(m[0].comp.id, "aberration-discard");
    assert!(
        m[0].missing_core
            .iter()
            .any(|c| c.name == "Mindbender Ghur'sha")
    );
}

#[test]
fn hand_counts_less_than_board() {
    let k = know();
    let board = cards_named(&["Surging Sanctifier", "Defense Mechanism"]);
    let hand = cards_named(&[
        "Junk Jouster",
        "Clunker Junker",
        "Mechagnome Interpreter",
        "Accord-o-Tron",
    ]);
    assert_eq!(
        best(&k, &board, &hand, &[], &Ctx::default())[0],
        "mech-shield"
    );
    let all: Vec<Arc<Card>> = board.iter().chain(&hand).cloned().collect();
    assert_eq!(
        best(&k, &all, &[], &[], &Ctx::default())[0],
        "mech-magnetic"
    );
}

#[test]
fn rules_hide_and_break_ties() {
    let k = know();
    let ctx = Ctx {
        races: Some(lobby()),
        deity: Some("C'Thun".into()),
        ..Default::default()
    };
    let board = cards_named(&["Mindbending Recruiter"]); // add-on of both Discard and Ooze: a tie
    let r = prefer("aberration-ooze", Effect::PreferIf, cthun());
    assert_eq!(best(&k, &board, &[], &r, &ctx)[0], "aberration-ooze");
    let r = prefer("aberration-discard", Effect::PreferIf, cthun());
    assert_eq!(best(&k, &board, &[], &r, &ctx)[0], "aberration-discard");
    let hide = prefer(
        "aberration-ooze",
        Effect::NeverIf,
        Cond { lobby_has: Some(OneOrMany::Many(vec!["BEAST".into()])), ..Default::default() },
    );
    let board = cards_named(&["Sickly Ooze"]);
    assert!(!best(&k, &board, &[], &hide, &ctx).contains(&"aberration-ooze".to_string()));
    // Tribes not sure yet: the rule hides nothing.
    let unsure = Ctx { races: None, ..ctx };
    assert!(best(&k, &board, &[], &hide, &unsure).contains(&"aberration-ooze".to_string()));
}

#[test]
fn rule_bonus_does_not_beat_a_real_match() {
    let k = know();
    let board = cards_named(&[
        "Hammer Hero",
        "Deflect-o-Bot",
        "The Shadow of Doubt",
        "Futurefin",
    ]);
    let r = prefer("aberration-summon", Effect::PreferIf, cthun());
    let ctx = Ctx {
        deity: Some("C'Thun".into()),
        ..Default::default()
    };
    assert_eq!(
        match_comps(&k.comps, &board, &[], &r, &ctx, 3, 15)[0]
            .comp
            .id,
        "mech-shield"
    );
}

#[test]
fn lobby_comps_sorted_by_preference_then_placement() {
    let mut k = know();
    let ctx = Ctx {
        races: Some(lobby()),
        ..Default::default()
    };
    k.rules.clear();
    for c in k.comps.iter_mut() {
        c.stats.avg = match c.id.as_str() {
            "beast-goldrinn" => Some(3.2),
            "dragon-murkeye" => Some(3.4),
            "mech-shield" => Some(3.9),
            _ => None,
        };
    }
    let ids: Vec<String> = lobby_comps(&k, &ctx).iter().map(|c| c.id.clone()).collect();
    assert_eq!(
        &ids[..3],
        ["beast-goldrinn", "dragon-murkeye", "mech-shield"],
        "{ids:?}"
    );
    // Comps without stats come last.
    assert!(k.comp(ids.last().unwrap()).unwrap().stats.avg.is_none());
    let worst = "mech-shield".to_string();
    k.rules = prefer(&worst, Effect::PreferIf, Cond::default());
    assert_eq!(lobby_comps(&k, &ctx)[0].id, worst);
}

#[test]
fn race_fit_alone_is_not_a_comp() {
    let k = know();
    assert!(best(&k, &cards_named(&["Cord Puller"]), &[], &[], &Ctx::default()).is_empty());
}

#[test]
fn board_profile_counts_races_and_keywords() {
    let (races, kw) = board_profile(&cards_named(&["Ghastcoiler", "Sewer Lord", "Mummifier"]));
    assert_eq!(races.len(), 2);
    assert_eq!((races["BEAST"], races["UNDEAD"]), (2, 1));
    assert_eq!(kw["Deathrattle"], 3);
}

#[test]
fn comp_tier_letters() {
    let mut k = know();
    // No numbers: the guessed tier, flagged as a guess; without a guess "?".
    let summon = k.comp("aberration-summon").unwrap();
    assert_eq!(comp_tier(&k, summon, None, 0.0), ("B", 3.6));
    assert!(comp_guessed(&k, summon, None));
    assert_eq!(comp_avg(&k, summon, None), 9.0); // a guess never weighs in the advice
    k.comps.iter_mut().find(|c| c.id == "aberration-summon").unwrap().stats.guess = None;
    assert_eq!(comp_tier(&k, k.comp("aberration-summon").unwrap(), None, 0.0).0, "?");
    let c = k
        .comps
        .iter_mut()
        .find(|c| c.id == "aberration-discard")
        .unwrap();
    c.stats.avg = Some(3.23);
    let c = k.comp("aberration-discard").unwrap();
    assert_eq!(comp_tier(&k, c, None, 0.0).0, "S");
    // A 5-point penalty moves 3.23 to 3.48: A.
    let (letter, avg) = comp_tier(&k, c, None, -5.0);
    assert_eq!((letter, avg), ("A", 3.48));
    // The hero's own number wins over the comp's.
    k.hero_comps.insert(
        "aberration-discard".into(),
        [("Thorim, Stormlord".to_string(), (2.9, 250.0))].into(),
    );
    assert!(!hero_best_comps(&k, "Thorim, Stormlord", None, 2).is_empty());
    assert_eq!(
        comp_tier(
            &k,
            k.comp("aberration-discard").unwrap(),
            Some("Thorim, Stormlord"),
            0.0
        )
        .1,
        2.9
    );
}
