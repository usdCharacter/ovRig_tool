//! Where a panel docks in the main window: its home, or one of the slots
//! along the viewport's sides and in its corners. Panels in slots are laid
//! out together and never over one another: rows run across the top and the
//! bottom, columns down the sides between them, and panels in one slot
//! share it.

use crate::Panel;
use ovrig_types::{Rect, Vec2};

/// A place a panel can dock in other than its home.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Slot {
    /// Down the left side.
    Left,
    /// Down the right side.
    Right,
    /// Across the top.
    Top,
    /// Across the bottom, on the timeline.
    Bottom,
    /// The upper half of the left side.
    TopLeft,
    /// The upper half of the right side.
    TopRight,
    /// The lower half of the left side.
    BottomLeft,
    /// The lower half of the right side.
    BottomRight,
}

/// Where a panel docks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Berth {
    /// Its own place, where it is until it is put elsewhere.
    Home,
    /// A slot.
    Slot(Slot),
}

/// What the slots leave free at the top: the main window's tab and buttons
/// hang over the viewport's corners there.
const TOP: f32 = 12.0;
/// What the right side leaves free at the bottom: the viewport's round
/// buttons are there, as beside the outliner's home.
const BUTTONS: f32 = 72.0;
/// The height of a row, the graph editor's lane with a grip on it.
const ROW: f32 = 268.0;

impl Slot {
    /// Every slot.
    pub const ALL: [Slot; 8] = [
        Slot::Left,
        Slot::Right,
        Slot::Top,
        Slot::Bottom,
        Slot::TopLeft,
        Slot::TopRight,
        Slot::BottomLeft,
        Slot::BottomRight,
    ];

    /// Its name, in scripts and for the assistant: `left`, `top_left`.
    pub fn name(self) -> &'static str {
        match self {
            Slot::Left => "left",
            Slot::Right => "right",
            Slot::Top => "top",
            Slot::Bottom => "bottom",
            Slot::TopLeft => "top_left",
            Slot::TopRight => "top_right",
            Slot::BottomLeft => "bottom_left",
            Slot::BottomRight => "bottom_right",
        }
    }

    /// The slot by its name.
    pub fn named(name: &str) -> Option<Slot> {
        let name = name.trim().to_lowercase().replace([' ', '-'], "_");
        Slot::ALL.into_iter().find(|s| s.name() == name)
    }

    /// Where it is across and down: 0 at the left or top, 1 at the middle,
    /// 2 at the right or bottom.
    pub fn cell(self) -> (u8, u8) {
        match self {
            Slot::Left => (0, 1),
            Slot::Right => (2, 1),
            Slot::Top => (1, 0),
            Slot::Bottom => (1, 2),
            Slot::TopLeft => (0, 0),
            Slot::TopRight => (2, 0),
            Slot::BottomLeft => (0, 2),
            Slot::BottomRight => (2, 2),
        }
    }

    /// The slot nearest a place that is not in one; `None` for one over
    /// all of the pane.
    pub(crate) fn nearest(place: Rect, pane: Rect) -> Option<Slot> {
        let middle = |r: Rect| Vec2::new((r.min.x + r.max.x) / 2.0, (r.min.y + r.max.y) / 2.0);
        let (at, all) = (middle(place), middle(pane));
        let wide = place.width() > pane.width() * 0.8;
        Some(match (wide, place.height() > pane.height() * 0.8) {
            (true, true) => return None,
            (true, false) if at.y < all.y => Slot::Top,
            (true, false) => Slot::Bottom,
            _ if at.x < all.x => Slot::Left,
            _ => Slot::Right,
        })
    }
}

/// Whether two places share more than an edge.
pub(crate) fn overlap(a: Rect, b: Rect) -> bool {
    a.min.x + 1.0 < b.max.x
        && b.min.x + 1.0 < a.max.x
        && a.min.y + 1.0 < b.max.y
        && b.min.y + 1.0 < a.max.y
}

/// How wide a column is for `panel`: one the assistant built is no wider
/// than its controls need.
fn width(panel: Panel, pane: Rect) -> f32 {
    let most = pane.width() * 0.5;
    match panel {
        Panel::Built(_) => 300.0f32.min(most),
        _ => (pane.width() * 0.42).clamp(320.0, 760.0).min(most),
    }
}

/// Where `panel` is among `members`, the panels in slots, itself one of
/// them, in the order they were put there.
pub(crate) fn place(panel: Panel, members: &[(Panel, Slot)], pane: Rect) -> Option<Rect> {
    let slot = members.iter().find(|(p, _)| *p == panel)?.1;
    let has = |slot: Slot| members.iter().any(|(_, s)| *s == slot);
    let row = ROW.min(pane.height() * 0.4);
    let top = pane.min.y + TOP.min(pane.height() / 2.0);
    // The panels of one row or column, and which of them this is.
    let among = |slots: &[Slot]| {
        let inside: Vec<Panel> = slots
            .iter()
            .flat_map(|slot| members.iter().filter(move |(_, s)| s == slot))
            .map(|(p, _)| *p)
            .collect();
        let at = inside.iter().position(|p| *p == panel).unwrap_or(0);
        (inside, at)
    };
    let (across, down) = slot.cell();
    if across == 1 {
        let (inside, at) = among(&[slot]);
        let wide = pane.width() / inside.len() as f32;
        let y = if down == 0 { top } else { pane.max.y - row };
        let x = pane.min.x + wide * at as f32;
        return Some(Rect::from_xywh(x, y, wide, row));
    }
    let column = match across {
        0 => [Slot::TopLeft, Slot::Left, Slot::BottomLeft],
        _ => [Slot::TopRight, Slot::Right, Slot::BottomRight],
    };
    let upper = if has(Slot::Top) { top + row } else { top };
    let lower = match (has(Slot::Bottom), across) {
        (true, _) => pane.max.y - row,
        (false, 0) => pane.max.y,
        (false, _) => (pane.max.y - BUTTONS).max(upper),
    };
    let (all, _) = among(&column);
    let wide = all.iter().map(|p| width(*p, pane)).fold(0.0, f32::max);
    let x = match across {
        0 => pane.min.x,
        _ => pane.max.x - wide,
    };
    // A panel down the whole side and one in its corner share the side
    // evenly; corners alone have a half each.
    let (inside, at, y, height) = if has(column[1]) {
        let (inside, at) = among(&column);
        (inside, at, upper, lower - upper)
    } else {
        let half = (lower - upper) / 2.0;
        let (inside, at) = among(&[slot]);
        (
            inside,
            at,
            if down == 0 { upper } else { upper + half },
            half,
        )
    };
    let each = height / inside.len() as f32;
    Some(Rect::from_xywh(x, y + each * at as f32, wide, each))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PANE: Rect = Rect {
        min: Vec2 { x: 0.0, y: 0.0 },
        max: Vec2 {
            x: 1600.0,
            y: 800.0,
        },
    };

    #[test]
    fn panels_in_any_slots_stay_in_the_pane_and_off_each_other() {
        let panels = [Panel::Text, Panel::Graph, Panel::Built(0)];
        for a in Slot::ALL {
            for b in Slot::ALL {
                for c in Slot::ALL {
                    let members: Vec<_> = panels.into_iter().zip([a, b, c]).collect();
                    let places = panels.map(|p| place(p, &members, PANE).unwrap());
                    for (i, one) in places.iter().enumerate() {
                        assert!(one.width() > 100.0 && one.height() > 50.0, "{members:?}");
                        assert!(one.min.x >= 0.0 && one.max.x <= PANE.max.x + 0.01);
                        assert!(one.min.y >= 0.0 && one.max.y <= PANE.max.y + 0.01);
                        for other in &places[..i] {
                            assert!(!overlap(*one, *other), "{members:?}: {places:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_slot_is_known_by_its_name_and_a_home_has_one_near_it() {
        for slot in Slot::ALL {
            assert_eq!(Slot::named(slot.name()), Some(slot));
        }
        assert_eq!(Slot::named("Top left"), Some(Slot::TopLeft));
        let near = |x, y, w, h| Slot::nearest(Rect::from_xywh(x, y, w, h), PANE);
        assert_eq!(near(0.0, 12.0, 700.0, 788.0), Some(Slot::Left));
        assert_eq!(near(900.0, 48.0, 680.0, 680.0), Some(Slot::Right));
        assert_eq!(near(0.0, 532.0, 1600.0, 268.0), Some(Slot::Bottom));
        assert_eq!(near(0.0, 12.0, 1600.0, 788.0), None, "over everything");
    }

    #[test]
    fn a_panel_at_home_makes_way_and_goes_home_again() {
        let mut panels = crate::Undocked::default();
        let home = Rect::from_xywh(1100.0, 16.0, 484.0, 700.0);
        let frame = |panels: &mut crate::Undocked, text: bool| {
            let at = panels.placed(Panel::Outliner, PANE).unwrap_or(home);
            panels.show_docked(Panel::Outliner, at, at);
            if text {
                let at = panels.placed(Panel::Text, PANE).unwrap();
                panels.show_docked(Panel::Text, at, at);
            }
            panels.begin_frame(PANE);
        };
        panels.set_slot(Panel::Text, Some(Slot::Left));
        frame(&mut panels, true);
        assert!(panels.at_home(Panel::Outliner), "out of its way");
        panels.set_slot(Panel::Text, Some(Slot::TopRight));
        for _ in 0..5 {
            frame(&mut panels, true);
            assert_eq!(panels.slot(Panel::Outliner), Some(Slot::Right));
            let at = |p| panels.placed(p, PANE).unwrap();
            assert!(!overlap(at(Panel::Outliner), at(Panel::Text)));
        }
        frame(&mut panels, false);
        frame(&mut panels, false);
        assert!(panels.at_home(Panel::Outliner));
        // Put there by hand, it stays.
        panels.set_slot(Panel::Outliner, Some(Slot::Bottom));
        frame(&mut panels, false);
        assert_eq!(panels.slot(Panel::Outliner), Some(Slot::Bottom));
        // A window keeps the slot it goes back to.
        panels.undock(Panel::Outliner, home);
        assert_eq!(panels.placed(Panel::Outliner, PANE), None);
        panels.dock(Panel::Outliner);
        assert!(panels.placed(Panel::Outliner, PANE).is_some());
    }
}
