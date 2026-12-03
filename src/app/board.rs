//! Board on hover: the mouse over a hero portrait of the game's leaderboard (left of the board) shows
//! that player's last board seen in a fight against me, with the card pictures and their stats then.
//!
//! - Where the portraits are: the game draws its play area 1.4 times as wide as it is high, centred in the
//!   window; the 8 portraits sit in a column near its left edge, from 15% to 89% of the height (one per
//!   leaderboard place, 1st at the top). `leaderboard_slot` turns a cursor position into a place.
//! - A small thread reads the cursor 20 times a second and wakes the window only when the place under it
//!   changes, so the overlay costs nothing while the mouse is elsewhere.
//! - The board window sits right of the game's own tooltip for the portrait (hero powers included), at the
//!   right of the play area, 4 cards per row. The hero's Buddy (when it has one) comes last, framed in teal.

use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui::{self, Align2, Color32, CornerRadius, Rect, Stroke, StrokeKind, pos2, vec2};
use owlingstone::cards;
use owlingstone::snapshot::{PlayerLine, Snapshot};

use super::draw::{self, Rich};
use super::win;

/// Play area width / height.
const AREA_RATIO: f32 = 1.4;
const TOP: f32 = 0.15;
const COLUMN_H: f32 = 0.74;
const SLOTS: usize = 8;
const COLUMN_LEFT: f32 = 0.03;
/// The portrait is about as wide as its slot is high; a little margin on the right.
const SLOT_W: f32 = 1.15;

/// Card pictures (256 x 388): where the printed attack and health gems are, and their radius (in widths).
pub const CARD_ASPECT: f32 = 388.0 / 256.0;
const ATTACK_AT: (f32, f32) = (0.145, 0.907);
const HEALTH_AT: (f32, f32) = (0.92, 0.907);
const GEM_R: f32 = 0.095;

const HEADER_H: f32 = 40.0;
const PAD: f32 = 8.0;
/// Tier history under the header: one row of tiles, the last 6 turns.
const TILE: f32 = 42.0;
const TILE_GAP: f32 = 4.0;
const TILES: usize = 6;
const STRIP_H: f32 = TILE + TILE_GAP;

/// The leaderboard place (1-8) of the portrait at `cursor`, both in the same unit as `game` (x, y, w, h).
pub fn leaderboard_slot(game: (f32, f32, f32, f32), cursor: (f32, f32)) -> Option<i64> {
    let (x, y, w, h) = game;
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let slot_h = h * COLUMN_H / SLOTS as f32;
    let left = x + (w - h * AREA_RATIO) / 2.0 + h * COLUMN_LEFT;
    let top = y + h * TOP;
    let (cx, cy) = cursor;
    // The badges column right of the portraits counts too (the mouse moving onto it keeps them shown).
    if cx < left || cx > left + slot_h * (SLOT_W + BADGE_W) || cy < top || cy >= top + slot_h * SLOTS as f32 {
        return None;
    }
    Some(((cy - top) / slot_h) as i64 + 1)
}

/// Cards per row in the board window (7 minions = 2 rows).
pub const PER_ROW: usize = 4;

/// Where the board window goes for the portrait of `place` with `n` cards (points): (x, y, w, h), and the
/// width of one card. The game's own tooltip for a portrait (hero, hero powers, trinkets) reaches about
/// 0.98 heights right of the play area's left edge, so the window sits in the strip after it, at the
/// right of the play area, level with the portrait.
pub fn board_geometry(game: (f32, f32, f32, f32), place: i64, n: usize) -> ((f32, f32, f32, f32), f32) {
    let (x, y, w, h) = game;
    let area_left = x + (w - h * AREA_RATIO) / 2.0;
    let x0 = (area_left + h * 1.0).max(x);
    let x1 = (area_left + h * 1.37).min(x + w);
    let n = n.max(1);
    let cols = n.min(PER_ROW) as f32;
    let rows = n.div_ceil(PER_ROW) as f32;
    let zone = (x1 - x0).max(120.0);
    let card_w = (h * 0.095).min((zone - 2.0 * PAD) / cols).max(30.0);
    let strip_w = TILES as f32 * (TILE + TILE_GAP) + 2.0 * PAD;
    let width = (card_w * cols + 2.0 * PAD).max(zone.min(260.0)).max(strip_w);
    let height = HEADER_H + STRIP_H + card_w * CARD_ASPECT * rows + 2.0 * PAD;
    let slot_h = h * COLUMN_H / SLOTS as f32;
    let centre = y + h * TOP + slot_h * (place as f32 - 0.5);
    let top = (centre - height / 2.0).clamp(y + h * 0.02, (y + h - height).max(y));
    (((x1 - width).max(x).round(), top.round(), width.round(), height.round()), card_w)
}

/// Follows the cursor over the leaderboard in the background.
pub struct Watch {
    /// Hearthstone's game area (physical pixels), or None.
    pub game: Arc<Mutex<Option<win::Rect>>>,
    /// Watch the cursor at all (overlay shown, in a game, setting on).
    pub active: Arc<AtomicBool>,
    /// The place under the cursor, 0 = none.
    pub slot: Arc<AtomicI64>,
}

impl Watch {
    pub fn start(ctx: &egui::Context) -> Watch {
        let w = Watch { game: Arc::default(), active: Arc::default(), slot: Arc::default() };
        let (game, active, slot, ctx) = (w.game.clone(), w.active.clone(), w.slot.clone(), ctx.clone());
        let _ = std::thread::Builder::new().name("leaderboard hover".into()).spawn(move || {
            loop {
                let rect = *game.lock().unwrap_or_else(|e| e.into_inner());
                let found = match (active.load(Ordering::Relaxed), rect, win::cursor_pos()) {
                    (true, Some((x, y, w, h)), Some((cx, cy))) => {
                        leaderboard_slot((x as f32, y as f32, w as f32, h as f32), (cx as f32, cy as f32)).unwrap_or(0)
                    }
                    _ => 0,
                };
                if slot.swap(found, Ordering::Relaxed) != found {
                    ctx.request_repaint();
                }
                std::thread::sleep(Duration::from_millis(if active.load(Ordering::Relaxed) { 50 } else { 300 }));
            }
        });
        w
    }

    pub fn place(&self) -> Option<i64> {
        Some(self.slot.load(Ordering::Relaxed)).filter(|p| *p > 0)
    }
}

// ------------------------------------------------------------------------------- leaderboard badges
/// Badges column, right of the portraits: width in slot heights.
const BADGE_W: f32 = 0.46;

/// Where the badges column goes (x, y, w, h): just right of the portraits, as tall as the 8 slots.
pub fn badges_geometry(game: (f32, f32, f32, f32)) -> Option<((f32, f32, f32, f32), f32)> {
    let (x, y, w, h) = game;
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let slot_h = h * COLUMN_H / SLOTS as f32;
    let left = x + (w - h * AREA_RATIO) / 2.0 + h * COLUMN_LEFT + slot_h * SLOT_W;
    let top = y + h * TOP;
    Some(((left.round(), top.round(), (slot_h * BADGE_W).round(), (slot_h * SLOTS as f32).round()), slot_h))
}

/// The tribe most of these minions have (Amalgams don't count), with how many: shown only from 2.
pub fn main_tribe<'a>(races: impl Iterator<Item = &'a [String]>) -> Option<(String, usize)> {
    let mut counts: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
    for rs in races {
        if rs.iter().any(|r| r == "ALL") {
            continue;
        }
        for r in rs {
            *counts.entry(r.as_str()).or_insert(0) += 1;
        }
    }
    let best = counts.into_iter().max_by_key(|(_, n)| *n)?;
    (best.1 >= 2).then(|| (best.0.to_string(), best.1))
}

/// Main tribe of a player: their last board seen (mine: my board now).
pub fn player_tribe(s: &Snapshot, p: &PlayerLine) -> Option<(String, usize)> {
    if p.me {
        let db = cards::db();
        let races: Vec<Vec<String>> = s.board.iter().filter_map(|id| db.base(id)).map(|c| c.races.clone()).collect();
        return main_tribe(races.iter().map(Vec::as_slice));
    }
    let board = &p.fight.as_ref()?.board;
    main_tribe(board.iter().map(|m| m.races.as_slice()))
}

/// Short tribe label and colour for the badge.
pub fn tribe_badge(race: &str) -> (&'static str, Color32) {
    match race {
        "BEAST" => ("BST", Color32::from_rgb(0x8a, 0x5a, 0x2b)),
        "DEMON" => ("DEM", Color32::from_rgb(0x7b, 0x2d, 0x8e)),
        "DRAGON" => ("DRG", Color32::from_rgb(0xb2, 0x3a, 0x2a)),
        "ELEMENTAL" => ("ELE", Color32::from_rgb(0x2f, 0x7f, 0xb5)),
        "MECHANICAL" => ("MCH", Color32::from_rgb(0x6b, 0x77, 0x82)),
        "MURLOC" => ("MUR", Color32::from_rgb(0x2a, 0x8f, 0x6a)),
        "NAGA" => ("NAG", Color32::from_rgb(0x25, 0x8a, 0x9a)),
        "PIRATE" => ("PIR", Color32::from_rgb(0xa8, 0x7d, 0x22)),
        "QUILBOAR" => ("QUI", Color32::from_rgb(0xb5, 0x4f, 0x7a)),
        "UNDEAD" => ("UND", Color32::from_rgb(0x55, 0x6b, 0x3a)),
        "ABERRATION" => ("ABR", Color32::from_rgb(0x5b, 0x3a, 0x7a)),
        _ => ("?", draw::BORDER),
    }
}

/// Draws, level with each portrait: a shield with the player's tavern tier, and under it their main
/// tribe (from the last board seen) with its count.
pub fn show_badges(ui: &mut egui::Ui, s: &Snapshot, slot_h: f32) {
    egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
        let painter = ui.painter().clone();
        let rect = ui.max_rect();
        let w = rect.width();
        let r = (slot_h * 0.17).clamp(7.0, 18.0);
        let size = (r * 1.05).max(9.0);
        for p in &s.players {
            let Some(place) = p.place.filter(|n| (1..=SLOTS as i64).contains(n)) else { continue };
            if p.dead {
                continue;
            }
            let top = rect.top() + slot_h * (place - 1) as f32;
            let cx = rect.left() + w / 2.0;
            if let Some(t) = p.tier.filter(|t| *t > 0) {
                // Shield: a rounded square with a point at the bottom.
                let c = pos2(cx, top + slot_h * 0.28);
                let pts = vec![
                    pos2(c.x - r, c.y - r),
                    pos2(c.x + r, c.y - r),
                    pos2(c.x + r, c.y + r * 0.35),
                    pos2(c.x, c.y + r * 1.15),
                    pos2(c.x - r, c.y + r * 0.35),
                ];
                painter.add(egui::Shape::convex_polygon(pts, Color32::from_rgb(0x4a, 0x2a, 0x6a), Stroke::new(1.5, draw::LIGHT_GOLD)));
                painter.text(c, Align2::CENTER_CENTER, t.to_string(), draw::bold(size), Color32::WHITE);
            }
            if let Some((race, n)) = player_tribe(s, p) {
                let (label, fill) = tribe_badge(&race);
                let c = pos2(cx, top + slot_h * 0.72);
                painter.circle(c, r * 1.05, fill, Stroke::new(1.5, Color32::from_black_alpha(200)));
                painter.text(c, Align2::CENTER_CENTER, label, draw::bold((size * 0.62).max(8.0)), Color32::WHITE);
                if n >= 3 {
                    let at = pos2(c.x + r * 0.9, c.y + r * 0.8);
                    painter.circle(at, r * 0.5, Color32::from_black_alpha(220), Stroke::NONE);
                    painter.text(at, Align2::CENTER_CENTER, n.to_string(), draw::bold((size * 0.6).max(8.0)), Color32::WHITE);
                }
            }
        }
    });
}

/// The player at a leaderboard place, unless it's me (the game shows my own board).
pub fn player_at(s: &Snapshot, place: i64) -> Option<&PlayerLine> {
    s.players.iter().find(|p| p.place == Some(place) && !p.me)
}

/// Number of cards the window is sized for: the last board, then the hero's Buddy (one at least, for the
/// "not fought yet" line).
pub fn card_count(p: &PlayerLine) -> usize {
    let board = p.fight.as_ref().map(|f| f.board.len()).unwrap_or(0);
    (board + usize::from(cards::db().buddy(&p.hero_id).is_some())).max(1)
}

const BUDDY: Color32 = Color32::from_rgb(0x3f, 0xc1, 0xb0);

/// One card picture (or its name in a frame when pictures are off or not loaded yet).
fn card_picture(painter: &egui::Painter, rect: Rect, card_id: &str, name: &str, images: &mut super::images::Images, art: bool) {
    match if art { images.card(card_id) } else { None } {
        Some(t) => {
            painter.image(t.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        None => {
            let inner = rect.shrink(3.0);
            painter.rect(inner, CornerRadius::same(6), draw::CARD_BG, Stroke::new(1.0, draw::BORDER), StrokeKind::Inside);
            let galley = painter.layout(name.to_string(), draw::bold(11.0), draw::TEXT, inner.width() - 8.0);
            painter.galley(pos2(inner.left() + 4.0, inner.center().y - galley.size().y / 2.0), galley, draw::TEXT);
        }
    }
}

fn gem(painter: &egui::Painter, c: egui::Pos2, r: f32, text: &str, fill: Color32, size: f32) {
    painter.circle(c, r, fill, Stroke::new(1.5, Color32::from_black_alpha(200)));
    let shadow = Color32::from_black_alpha(230);
    for (dx, dy) in [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
        painter.text(c + vec2(dx, dy), Align2::CENTER_CENTER, text, draw::bold(size), shadow);
    }
    painter.text(c, Align2::CENTER_CENTER, text, draw::bold(size), Color32::WHITE);
}

/// The player's tavern tier over the last turns (one row), an arrow on the turns they levelled, empty
/// tiles for the turns to come.
fn tier_strip(painter: &egui::Painter, at: egui::Pos2, tiers: &[i64]) {
    let first = tiers.len().saturating_sub(TILES);
    for i in 0..TILES {
        let rect = Rect::from_min_size(pos2(at.x + i as f32 * (TILE + TILE_GAP), at.y), vec2(TILE, TILE));
        let idx = first + i;
        let Some(&tier) = tiers.get(idx) else {
            painter.rect(rect, CornerRadius::same(4), Color32::from_white_alpha(8), Stroke::new(1.0, draw::BORDER), StrokeKind::Inside);
            continue;
        };
        let up = idx > 0 && tiers[idx - 1] < tier;
        let stroke = if up { Stroke::new(1.5, draw::LIGHT_GOLD) } else { Stroke::new(1.0, draw::BORDER) };
        painter.rect(rect, CornerRadius::same(4), Color32::from_white_alpha(18), stroke, StrokeKind::Inside);
        let c = pos2(rect.center().x, rect.top() + TILE * 0.36);
        let r = TILE * 0.2;
        let pts = vec![
            pos2(c.x - r, c.y - r),
            pos2(c.x + r, c.y - r),
            pos2(c.x + r, c.y + r * 0.35),
            pos2(c.x, c.y + r * 1.15),
            pos2(c.x - r, c.y + r * 0.35),
        ];
        painter.add(egui::Shape::convex_polygon(pts, Color32::from_rgb(0x4a, 0x2a, 0x6a), Stroke::new(1.0, draw::LIGHT_GOLD)));
        painter.text(c, Align2::CENTER_CENTER, tier.to_string(), draw::bold(11.0), Color32::WHITE);
        if up {
            let (ax, ay) = (rect.right() - 8.0, rect.top() + 6.0);
            painter.add(egui::Shape::convex_polygon(vec![pos2(ax, ay), pos2(ax + 5.0, ay + 7.0), pos2(ax - 5.0, ay + 7.0)], draw::GREEN, Stroke::NONE));
        }
        painter.text(pos2(rect.center().x, rect.bottom() - 8.0), Align2::CENTER_CENTER, format!("Turn {}", idx + 1), draw::font(9.5), draw::TEXT);
    }
}

/// Draws the window's content: who, when, the result, then the cards.
pub fn show(ui: &mut egui::Ui, p: &PlayerLine, card_w: f32, images: &mut super::images::Images, art: bool) {
    let frame = egui::Frame::NONE
        .fill(Color32::from_rgba_unmultiplied(0x15, 0x17, 0x1c, 235))
        .stroke(Stroke::new(1.0, draw::BORDER))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::same(PAD as i8));
    egui::CentralPanel::default().frame(frame).show(ui, |ui| {
        let full = ui.max_rect();
        tier_strip(ui.painter(), pos2(full.left(), full.top() + HEADER_H), &p.tiers);
        let mut head = Rich::new().bc(&p.hero, draw::GOLD);
        if let Some(t) = p.tier.filter(|t| *t > 0) {
            head = head.gray(format!("  ·  tier {t}"));
        }
        if !p.dead {
            head = head.gray(format!("  ·  {} health", p.health));
        }
        let db = cards::db();
        let top = full.top() + HEADER_H + STRIP_H;
        let card_h = card_w * CARD_ASPECT;
        let slot = |i: usize| Rect::from_min_size(pos2(full.left() + (i % PER_ROW) as f32 * card_w, top + (i / PER_ROW) as f32 * card_h), vec2(card_w, card_h));
        let shown = p.fight.as_ref().map(|f| f.board.len()).unwrap_or(0);
        if let Some(buddy) = db.buddy(&p.hero_id) {
            let rect = slot(shown);
            let painter = ui.painter().clone();
            card_picture(&painter, rect, &buddy.id, &buddy.name, images, art);
            painter.rect_stroke(rect.shrink(2.0), CornerRadius::same(8), Stroke::new(2.0, BUDDY), StrokeKind::Inside);
            let tag = Rect::from_center_size(pos2(rect.center().x, rect.top() + 9.0), vec2(46.0, 16.0));
            painter.rect_filled(tag, CornerRadius::same(4), BUDDY);
            painter.text(tag.center(), Align2::CENTER_CENTER, "Buddy", draw::bold(10.0), Color32::BLACK);
        }
        let Some(fight) = &p.fight else {
            head.br().gray("Not fought yet: board unknown.").show(ui);
            return;
        };
        let mut r = head.br().gray(format!("Last board seen, turn {}: ", fight.turn)).bc(draw::result_word(fight.result), draw::result_color(fight.result));
        if fight.damage != 0 {
            r = r.gray(format!(" ({} damage)", fight.damage));
        }
        r.show(ui);
        if fight.board.is_empty() {
            ui.label(egui::RichText::new("(empty board)").color(draw::GRAY));
            return;
        }
        let painter = ui.painter().clone();
        for (i, m) in fight.board.iter().enumerate() {
            let rect = slot(i);
            let card = db.base(&m.card_id);
            let name = card.map(|c| c.name.clone()).unwrap_or_else(|| m.card_id.clone());
            card_picture(&painter, rect, &m.card_id, &name, images, art);
            if m.golden {
                painter.rect_stroke(rect.shrink(2.0), CornerRadius::same(8), Stroke::new(2.5, draw::LIGHT_GOLD), StrokeKind::Inside);
            }
            if card.is_some_and(|c| c.is_pool_spell) {
                continue;
            }
            let r = card_w * GEM_R;
            let at = |(fx, fy): (f32, f32)| pos2(rect.left() + fx * card_w, rect.top() + fy * card_h);
            let size = (r * 1.15).max(10.0);
            gem(&painter, at(ATTACK_AT), r, &m.attack.to_string(), draw::ATTACK, size);
            gem(&painter, at(HEALTH_AT), r, &m.health.to_string(), draw::HEALTH, size);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    // 1920 x 1080: play area 1512 wide from x = 204; portraits from y = 162, 94.3 high, x 236..344.
    const FHD: (f32, f32, f32, f32) = (0.0, 0.0, 1920.0, 1080.0);

    #[test]
    fn badges_sit_right_of_the_portraits_and_tribe_needs_two() {
        let ((x, y, w, h), slot_h) = badges_geometry(FHD).unwrap();
        assert!(leaderboard_slot(FHD, (x - 2.0, y + slot_h / 2.0)).is_some(), "touching the portrait column");
        assert!(leaderboard_slot(FHD, (x + 2.0, y + slot_h / 2.0)).is_some(), "the badges keep the hover");
        assert!(leaderboard_slot(FHD, (x + w + 2.0, y + slot_h / 2.0)).is_none());
        assert!(w > 10.0 && (h - slot_h * 8.0).abs() < 1.0);
        let v = |r: &[&str]| r.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let boards = [v(&["UNDEAD"]), v(&["UNDEAD"]), v(&["BEAST"]), v(&["ALL"]), v(&["UNDEAD", "BEAST"])];
        assert_eq!(main_tribe(boards.iter().map(Vec::as_slice)), Some(("UNDEAD".into(), 3)));
        assert_eq!(main_tribe([v(&["BEAST"])].iter().map(Vec::as_slice)), None);
        assert!(badges_geometry((0.0, 0.0, 0.0, 0.0)).is_none());
    }

    #[test]
    fn slots_of_a_full_hd_game() {
        assert_eq!(leaderboard_slot(FHD, (280.0, 170.0)), Some(1));
        assert_eq!(leaderboard_slot(FHD, (280.0, 162.0 + 94.3 * 3.5)), Some(4));
        assert_eq!(leaderboard_slot(FHD, (280.0, 950.0)), Some(8));
        assert_eq!(leaderboard_slot(FHD, (280.0, 100.0)), None, "above the column");
        assert_eq!(leaderboard_slot(FHD, (280.0, 1000.0)), None, "below the column");
        assert_eq!(leaderboard_slot(FHD, (200.0, 500.0)), None, "left of it");
        assert_eq!(leaderboard_slot(FHD, (600.0, 500.0)), None, "on the board");
    }

    #[test]
    fn slots_follow_the_window() {
        // Same game in a 1280 x 720 window at (100, 50): everything scales and moves with it.
        let g = (100.0, 50.0, 1280.0, 720.0);
        let s = 720.0 / 1080.0;
        assert_eq!(leaderboard_slot(g, (100.0 + 280.0 * s, 50.0 + 170.0 * s)), Some(1));
        assert_eq!(leaderboard_slot(g, (100.0 + 280.0 * s, 50.0 + 950.0 * s)), Some(8));
        assert_eq!(leaderboard_slot((0.0, 0.0, 0.0, 0.0), (1.0, 1.0)), None);
    }

    #[test]
    fn board_stays_in_the_game_right_of_the_tooltip() {
        for place in 1..=8 {
            for n in [1, 4, 7] {
                let ((x, y, w, h), card_w) = board_geometry(FHD, place, n);
                // The game's tooltip ends near 204 + 0.98 * 1080 = 1262; the right panel starts at 1690.
                assert!(x >= 1262.0 && x + w <= 1690.0, "place {place}, {n} cards: {x},{y},{w},{h}");
                assert!(y >= 0.0 && y + h <= 1080.0, "place {place}, {n} cards: {x},{y},{w},{h}");
                assert!(card_w * n.min(PER_ROW) as f32 <= w);
            }
        }
        // Seven cards on two rows, still readable on a full HD screen.
        let ((_, _, _, h), card_w) = board_geometry(FHD, 1, 7);
        assert!(card_w >= 90.0 && h > 2.0 * card_w * CARD_ASPECT);
    }
}
