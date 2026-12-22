//! Room for the panels docked in the viewport.
//!
//! The exec stack, the profiler, the shape editor and the deformers' list
//! each have a home in the pane, and in a small window, or with a long
//! list, the homes meet. A panel shortens its list to what is free over
//! its home, and when that is not enough stands beside what is in the way.
//! The pucks at the bottom right and the Edits box at the top right count
//! as in the way, so no row is under them. Once it has a place a panel
//! keeps it for as long as it fits there: a list that gets longer or
//! shorter does it there, and so does one beside a panel that grows or
//! shrinks. One that is grown over moves no further than it has to. It
//! looks for a place from home again when the pane changes or one of the
//! others is gone. A panel the user has dragged stays where it was put.

use ovrig_overlay::{theme, wheel_step};
use ovrig_scene::Scene;
use ovrig_types::draw::DrawList;
use ovrig_types::{font, PathId, Rect, Rgba, Vec2};
use ovrig_viewport::{Viewport, PUCK_RADIUS};

/// The gap kept between a panel and what it stands beside.
const GAP: f32 = 8.0;
/// Fewest rows a list is shortened to.
const LEAST: usize = 3;
const TRACK: Rgba = Rgba::new(1.0, 1.0, 1.0, 0.08);
const THUMB: Rgba = Rgba::new(0.55, 0.56, 0.6, 1.0);

/// Where a panel stands when nobody has dragged it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Dock {
    /// How far from its home it stands, to be clear of what is there.
    pub aside: Vec2,
    /// Rows there is room for; none until it has been drawn.
    room: Option<usize>,
    /// The mesh's panel when this last made way for it.
    floating: Option<Rect>,
    /// What its place was found among, the pane first, and the rows the
    /// list had then.
    found: Option<(Vec<Rect>, usize)>,
}

/// What a panel measures: its home, with no rows, and its rows.
pub(crate) struct Wants {
    /// The panel at home with `rows` rows.
    pub home: Rect,
    /// How many rows `home` was measured with.
    pub rows: usize,
    /// Rows the list has.
    pub count: usize,
    /// Most rows it ever shows.
    pub most: usize,
    /// Height of one.
    pub row: f32,
    /// How much taller the rest of the panel may still get, as its find
    /// box does when it opens.
    pub spare: f32,
    /// It hangs from the top of the pane rather than standing on its
    /// bottom.
    pub hangs: bool,
}

impl Dock {
    /// Rows the panel has room for, `most` before it has been drawn.
    pub fn rows(&self, most: usize) -> usize {
        self.room.unwrap_or(most).min(most)
    }

    /// Finds the room for a panel among what this frame has drawn so far.
    /// `mesh_panel` is the panel of the weights or the subsets, which is
    /// dragged about: this one makes way once that has come to rest.
    pub fn find(&mut self, viewport: &Viewport, mesh_panel: Option<Rect>, wants: &Wants) {
        let moving = mesh_panel.is_some() && self.room.is_some() && self.floating != mesh_panel;
        self.floating = mesh_panel;
        if moving {
            return;
        }
        let pane = viewport.rect;
        let mut others = viewport.claims.clone();
        others.extend(viewport.notch);
        if viewport.show_pucks {
            others.push(pucks(viewport));
        }
        let least = LEAST.min(wants.most).max(1);
        let mut among = vec![pane];
        among.extend(&others);
        let stays = |was: &Vec<Rect>| was[0] == pane && was.len() <= among.len();
        let kept = self.found.take().filter(|(was, _)| stays(was));
        let stood = kept.is_some().then_some(self.aside);
        if let Some((was, count)) = kept {
            // A list that is longer than when its place was found, or has
            // others about it now, has to show enough of itself there, any
            // other a row.
            let few = if wants.count > count || was != among {
                wants.count.min(least)
            } else {
                1
            };
            if let Some(rows) = self.fill(pane, &others, wants).filter(|r| *r >= few) {
                self.room = Some(rows);
                self.found = Some((among, count));
                return;
            }
        }
        let head = wants.home.height() + wants.spare - wants.rows as f32 * wants.row;
        let need = head + wants.row * wants.count.clamp(1, least) as f32;
        // What stands over the home, or hangs under it, cuts the list
        // short; what leaves less than the least room is stood beside.
        let (mut top, mut bottom) = (wants.home.min.y, wants.home.max.y);
        if wants.hangs {
            bottom = pane.max.y - GAP;
        } else {
            top = pane.min.y + GAP;
        }
        for other in &others {
            if other.max.x <= wants.home.min.x || other.min.x >= wants.home.max.x {
                continue;
            }
            if wants.hangs {
                let edge = other.min.y - GAP;
                if edge - top >= need {
                    bottom = bottom.min(edge);
                }
            } else {
                // The pucks lift the whole panel.
                let foot = other.min.y - GAP;
                if other.max.y > bottom && foot - top >= need {
                    bottom = bottom.min(foot);
                }
                let edge = other.max.y + GAP;
                if bottom - edge >= need {
                    top = top.max(edge);
                }
            }
        }
        let fits = ((bottom - top - head) / wants.row).floor().max(0.0) as usize;
        let most = fits.clamp(least, wants.most.max(least));
        // With its left at `x`, hanging from `foot` or standing on it.
        let at = |x: f32, foot: f32, rows: usize| {
            let height = head + wants.row * wants.count.clamp(1, rows) as f32;
            let y = if wants.hangs { foot } else { foot - height };
            let want = Rect::from_xywh(x, y, wants.home.width(), height);
            settle(want, pane, &others)
        };
        let aside = |place: Rect| {
            let x = place.min.x - wants.home.min.x;
            if wants.hangs {
                Vec2::new(x, place.min.y - wants.home.min.y)
            } else {
                Vec2::new(x, place.max.y - wants.home.max.y)
            }
        };
        // Where nowhere is free for it whole, a shorter one may still fit.
        let clear = |place: &Rect| others.iter().all(|other| shared(place, other) < 0.5);
        let find = |x: f32, foot: f32, most: usize| {
            (least..=most)
                .rev()
                .map(|rows| (rows, at(x, foot, rows)))
                .find(|(_, place)| clear(place))
        };
        let foot = if wants.hangs { top } else { bottom };
        let home = find(wants.home.min.x, foot, most);
        let (rows, place) = home.unwrap_or_else(|| (most, at(wants.home.min.x, foot, most)));
        self.room = Some(rows);
        self.aside = aside(place);
        // What grew over it moves it no further than it has to.
        if let Some(stood) = stood {
            let foot = if wants.hangs {
                wants.home.min.y + stood.y
            } else {
                wants.home.max.y + stood.y
            };
            let near = find(wants.home.min.x + stood.x, foot, wants.most.max(least));
            if let Some((rows, place)) = near {
                if aside(place).distance(stood) < self.aside.distance(stood) {
                    self.room = Some(rows);
                    self.aside = aside(place);
                }
            }
        }
        if let Some(rows) = self.fill(pane, &others, wants) {
            self.room = Some(rows);
        }
        self.found = Some((among, wants.count));
    }

    /// The most rows the panel can show where it stands, clear of `others`;
    /// `None` when it is not even clear with one.
    fn fill(&self, pane: Rect, others: &[Rect], wants: &Wants) -> Option<usize> {
        let head = wants.home.height() - wants.rows as f32 * wants.row;
        let x = wants.home.min.x + self.aside.x;
        (1..=wants.most.max(1)).rev().find(|rows| {
            let height = head + wants.row * wants.count.clamp(1, *rows) as f32;
            // The gap is kept on the side the list grows to.
            let (top, bottom) = if wants.hangs {
                let top = wants.home.min.y + self.aside.y;
                (top, top + height + GAP)
            } else {
                let bottom = wants.home.max.y + self.aside.y;
                (bottom - height - GAP, bottom)
            };
            let place = Rect::from_xywh(x, top, wants.home.width(), bottom - top);
            top >= pane.min.y - 0.5
                && bottom <= pane.max.y + 0.5
                && others.iter().all(|other| shared(&place, other) < 0.5)
        })
    }
}

/// The strip of the pane the undo, redo and camera pucks are in.
pub(crate) fn pucks(viewport: &Viewport) -> Rect {
    let left = viewport.history_pucks()[0].1;
    let right = viewport.pucks()[2].1;
    Rect {
        min: Vec2::new(left.x - PUCK_RADIUS, left.y - PUCK_RADIUS),
        max: Vec2::new(right.x + PUCK_RADIUS, right.y + PUCK_RADIUS),
    }
}

/// How much two rectangles share.
fn shared(a: &Rect, b: &Rect) -> f32 {
    let w = a.max.x.min(b.max.x) - a.min.x.max(b.min.x);
    let h = a.max.y.min(b.max.y) - a.min.y.max(b.min.y);
    w.max(0.0) * h.max(0.0)
}

/// The place nearest `want` in the pane that covers least of `others`: at
/// home, or beside, over or under one of them.
pub(crate) fn settle(want: Rect, pane: Rect, others: &[Rect]) -> Rect {
    let (w, h) = (want.width(), want.height());
    let mut xs = vec![want.min.x];
    let mut ys = vec![want.min.y];
    for other in others {
        xs.extend([other.min.x - GAP - w, other.max.x + GAP]);
        ys.extend([other.min.y - GAP - h, other.max.y + GAP]);
    }
    let mut best: Option<(f32, f32, Rect)> = None;
    for x in &xs {
        for y in &ys {
            let place = Rect::from_xywh(
                x.min(pane.max.x - w).max(pane.min.x),
                y.min(pane.max.y - h).max(pane.min.y),
                w,
                h,
            );
            let covers: f32 = others.iter().map(|other| shared(&place, other)).sum();
            let far = place.min.distance(want.min);
            let better = best.as_ref().is_none_or(|(least, near, _)| {
                covers + 0.5 < *least || (covers < *least + 0.5 && far < *near)
            });
            if better {
                best = Some((covers, far, place));
            }
        }
    }
    best.map_or(want, |(_, _, place)| place)
}

/// What tells one rig from the rest: its prim's name, with as much of the
/// path above it as it takes when others are called the same. Every asset
/// may call its rig "Rig".
pub(crate) fn rig_name(scene: &dyn Scene, rig: PathId, rigs: &[PathId]) -> String {
    let path = scene.path_text(rig).unwrap_or_default();
    let others: Vec<String> = rigs
        .iter()
        .filter(|other| **other != rig)
        .filter_map(|other| scene.path_text(*other).ok())
        .collect();
    distinct(&path, &others)
}

fn distinct(path: &str, others: &[String]) -> String {
    let starts = path.match_indices('/').rev().map(|(at, _)| at);
    for at in starts {
        let end = &path[at..];
        if !others.iter().any(|other| other.ends_with(end)) {
            return end[1..].to_string();
        }
    }
    path.trim_start_matches('/').to_string()
}

/// The whole rows a wheel's motion scrolls a list that shows `shown` of
/// them, down the list when positive. A trackpad sends fractions of a line,
/// which add up in `carry`.
pub(crate) fn wheel_rows(carry: &mut f32, lines: f32, shown: usize) -> i64 {
    *carry -= lines * wheel_step(shown);
    let whole = carry.trunc();
    *carry -= whole;
    whole as i64
}

/// Moves a list's first row by `rows` and keeps it in the list.
pub(crate) fn scrolled(top: usize, rows: i64, count: usize, shown: usize) -> usize {
    ((top as i64 + rows).max(0) as usize).min(count.saturating_sub(shown))
}

/// Where the rows shown sit in the whole list, at the right edge of `rows`.
/// Nothing when they are all of it.
pub(crate) fn bar(
    list: &mut DrawList,
    rows: Rect,
    top: usize,
    shown: usize,
    count: usize,
    layer: u32,
) {
    if shown >= count || shown == 0 {
        return;
    }
    let track = Rect::from_xywh(rows.max.x - 6.0, rows.min.y, 3.0, rows.height());
    list.rect(track, 1.5, TRACK, theme::NONE, layer);
    let share = track.height() / count as f32;
    let height = (share * shown as f32).max(10.0);
    let y = track.min.y + (share * top as f32).min(track.height() - height);
    list.rect(
        Rect::from_xywh(track.min.x, y, track.width(), height),
        1.5,
        THUMB,
        theme::NONE,
        layer + 1,
    );
}

/// `text` over at most `most` lines of `width`, broken at spaces, a word
/// wider than a line inside it, and the last line cut short when there is
/// more.
pub(crate) fn wrapped(text: &str, width: f32, size: f32, most: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut rest = text.trim();
    while !rest.is_empty() && lines.len() < most {
        if lines.len() + 1 == most {
            lines.push(font::fit(rest, width, size));
            break;
        }
        let fits = font::fitting(rest, width, size).max(1);
        let end = rest
            .char_indices()
            .nth(fits)
            .map_or(rest.len(), |(byte, _)| byte);
        let cut = if end == rest.len() || rest[end..].starts_with(' ') {
            end
        } else {
            rest[..end]
                .rfind(' ')
                .filter(|at| *at > 0)
                // A path breaks after a slash rather than anywhere.
                .or_else(|| rest[..end].rfind('/').filter(|at| *at > 0))
                .unwrap_or(end)
        };
        lines.push(rest[..cut].trim_end().to_string());
        rest = rest[cut..].trim_start();
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_render::NullRenderer;

    const PANE: Rect = Rect {
        min: Vec2 { x: 0.0, y: 0.0 },
        max: Vec2 {
            x: 1000.0,
            y: 500.0,
        },
    };

    fn wants(count: usize) -> Wants {
        let rows = count.min(14);
        let height = 46.0 + rows as f32 * 20.0;
        Wants {
            home: Rect::from_xywh(464.0, 484.0 - height, 520.0, height),
            rows,
            count,
            most: 14,
            row: 20.0,
            spare: 0.0,
            hangs: false,
        }
    }

    fn viewport() -> Viewport {
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(1000, 500)), 1000, 500);
        viewport.rect = PANE;
        viewport
    }

    fn stood(dock: &Dock, wants: &Wants) -> Rect {
        let rows = wants.count.min(dock.rows(wants.most));
        let height = 46.0 + rows as f32 * 20.0;
        Rect::from_xywh(
            wants.home.min.x + dock.aside.x,
            wants.home.max.y + dock.aside.y - height,
            wants.home.width(),
            height,
        )
    }

    #[test]
    fn a_panel_stands_over_the_pucks_and_stops_under_what_is_above_it() {
        let mut viewport = viewport();
        let mut dock = Dock::default();
        let long = wants(40);
        dock.find(&viewport, None, &long);
        let free = stood(&dock, &long);
        assert!(free.max.y < viewport.pucks()[0].1.y - PUCK_RADIUS);
        assert!(free.min.y >= 0.0);
        // Another panel over the home shortens the list.
        let above = Rect::from_xywh(600.0, 60.0, 380.0, 200.0);
        viewport.claims.push(above);
        dock.find(&viewport, None, &long);
        let short = stood(&dock, &long);
        assert!(short.min.y >= above.max.y && dock.rows(14) < 14);
        assert_eq!(shared(&short, &above), 0.0);
        // One that leaves no room there is stood beside.
        viewport.claims = vec![Rect::from_xywh(600.0, 60.0, 380.0, 400.0)];
        dock.find(&viewport, None, &long);
        let beside = stood(&dock, &long);
        assert_eq!(shared(&beside, &viewport.claims[0]), 0.0);
        assert_eq!(beside.min.x, 72.0);
        // And where the room beside is low as well, it is shorter there.
        viewport
            .claims
            .push(Rect::from_xywh(0.0, 0.0, 590.0, 300.0));
        dock.find(&viewport, None, &long);
        let low = stood(&dock, &long);
        assert!(dock.rows(14) < 14 && low.min.y >= 300.0);
        assert!(viewport.claims.iter().all(|c| shared(c, &low) == 0.0));
    }

    #[test]
    fn a_panel_keeps_its_place_while_its_list_and_its_find_box_change() {
        let mut viewport = viewport();
        // Under the home there is room for three rows with the find box closed
        // and not with it open.
        let mesh = Rect::from_xywh(500.0, 140.0, 480.0, 300.0);
        viewport.claims.push(mesh);
        // As the shape editor: hung from the top, its find box 22 taller
        // when it is open.
        let hung = |count: usize, open: bool| {
            let rows = count.min(14);
            let height = 46.0 + rows as f32 * 20.0 + if open { 22.0 } else { 0.0 };
            Wants {
                home: Rect::from_xywh(464.0, 16.0, 520.0, height),
                rows,
                count,
                most: 14,
                row: 20.0,
                spare: if open { 0.0 } else { 22.0 },
                hangs: true,
            }
        };
        let place = |dock: &Dock, wants: &Wants| {
            let rows = wants.count.min(dock.rows(14));
            let head = wants.home.height() - wants.rows as f32 * 20.0;
            Rect::from_xywh(
                wants.home.min.x + dock.aside.x,
                wants.home.min.y + dock.aside.y,
                wants.home.width(),
                head + rows as f32 * 20.0,
            )
        };
        for most in [1, 2, 3, 4, 20] {
            let mut dock = Dock::default();
            dock.find(&viewport, Some(mesh), &hung(most, false));
            let first = place(&dock, &hung(most, false));
            assert_eq!(shared(&first, &mesh), 0.0);
            for (count, open) in [
                (most, true),
                (1, true),
                (0, true),
                (most, true),
                (most, false),
            ] {
                let wants = hung(count, open);
                dock.find(&viewport, Some(mesh), &wants);
                let now = place(&dock, &wants);
                assert_eq!(now.min, first.min, "{count} of {most} rows, open {open}");
                assert_eq!(shared(&now, &mesh), 0.0);
                assert!(count == 0 || dock.rows(14) >= 1);
            }
        }
        // The other panel gone, it is home.
        let mut dock = Dock::default();
        dock.find(&viewport, Some(mesh), &hung(20, false));
        assert_ne!(dock.aside, Vec2::default());
        viewport.claims.clear();
        dock.find(&viewport, None, &hung(20, false));
        assert_eq!(dock.aside, Vec2::default());
    }

    #[test]
    fn a_panel_stays_while_one_beside_it_grows_and_shrinks() {
        let mut viewport = viewport();
        let mut dock = Dock::default();
        let list = wants(6);
        // Tall enough to be stood beside, then so short that the home has
        // room again: the panel fits where it is all along.
        let mesh = |height: f32| Rect::from_xywh(600.0, 460.0 - height, 380.0, height);
        viewport.claims.push(mesh(400.0));
        dock.find(&viewport, Some(mesh(400.0)), &list);
        let first = stood(&dock, &list);
        assert_ne!(dock.aside, Vec2::default());
        for height in [300.0, 60.0, 400.0] {
            viewport.claims[0] = mesh(height);
            for _ in 0..3 {
                dock.find(&viewport, Some(mesh(height)), &list);
                assert_eq!(stood(&dock, &list), first, "{height} high");
            }
        }
        // One that grows over it moves it.
        viewport.claims[0] = Rect::from_xywh(0.0, 60.0, 300.0, 400.0);
        dock.find(&viewport, None, &list);
        assert_eq!(shared(&stood(&dock, &list), &viewport.claims[0]), 0.0);
    }

    #[test]
    fn a_panel_grown_over_moves_no_further_than_it_has_to() {
        // As the shape editor under the weights, which get a field under
        // them: from home beside them would be nearer, from there it is not.
        let mut viewport = viewport();
        let mut dock = Dock::default();
        let list = Wants {
            home: Rect::from_xywh(664.0, 16.0, 320.0, 86.0),
            hangs: true,
            ..wants(2)
        };
        let mesh = |height: f32| Rect::from_xywh(680.0, 16.0, 304.0, height);
        viewport.claims.push(mesh(270.0));
        dock.find(&viewport, None, &list);
        assert_eq!(dock.aside, Vec2::new(0.0, 270.0 + GAP));
        viewport.claims[0] = mesh(310.0);
        dock.find(&viewport, None, &list);
        assert_eq!(dock.aside, Vec2::new(0.0, 310.0 + GAP));
    }

    #[test]
    fn a_panel_stays_out_from_under_the_edits_box() {
        // The mesh's panel is under the home, so the list is lifted, and
        // the Edits box, which is drawn later, is over it.
        let mut viewport = viewport();
        let notch = Rect::from_xywh(800.0, 0.0, 200.0, 90.0);
        let mesh = Rect::from_xywh(500.0, 330.0, 480.0, 160.0);
        viewport.notch = Some(notch);
        viewport.claims.push(mesh);
        let mut dock = Dock::default();
        let long = wants(40);
        dock.find(&viewport, None, &long);
        let place = stood(&dock, &long);
        assert_eq!(shared(&place, &notch), 0.0, "{place:?}");
        assert_eq!(shared(&place, &mesh), 0.0, "{place:?}");
    }

    #[test]
    fn a_mesh_panel_on_the_move_pushes_nothing_until_it_rests() {
        let mut viewport = viewport();
        let mut dock = Dock::default();
        let list = wants(4);
        dock.find(&viewport, None, &list);
        let before = dock.aside;
        let mesh = Rect::from_xywh(600.0, 300.0, 300.0, 150.0);
        viewport.claims.push(mesh);
        dock.find(&viewport, Some(mesh), &list);
        assert_eq!(dock.aside, before);
        dock.find(&viewport, Some(mesh), &list);
        assert_eq!(shared(&stood(&dock, &list), &mesh), 0.0);
    }

    #[test]
    fn a_rig_is_named_by_as_much_of_its_path_as_tells_it_apart() {
        let others = ["/B/Rig".to_string(), "/Set/Lamp".to_string()];
        assert_eq!(distinct("/A/Rig", &others), "A/Rig");
        assert_eq!(distinct("/A/Rig", &others[1..]), "Rig");
        assert_eq!(distinct("/Rig", &others), "Rig");
    }

    #[test]
    fn text_wraps_at_spaces_and_inside_a_long_word() {
        let lines = wrapped("one two three four", 60.0, 12.0, 5);
        assert!(lines.len() > 1);
        assert_eq!(lines.join(" "), "one two three four");
        let path = "/A/very/long/path/with/no/space/in/it/at/all";
        let lines = wrapped(path, 80.0, 12.0, 9);
        assert_eq!(lines.concat(), path);
        assert!(lines.iter().all(|l| font::width(l, 12.0) <= 80.0));
        let lines = wrapped(path, 80.0, 12.0, 2);
        assert_eq!(lines.len(), 2);
        assert!(lines[1].ends_with('…'));
    }

    #[test]
    fn a_wheel_adds_up_and_stops_at_the_ends() {
        let mut carry = 0.0;
        assert_eq!(wheel_rows(&mut carry, 0.2, 5), 0);
        assert_eq!(wheel_rows(&mut carry, 0.2, 5), -1);
        // Where three rows show, the last of them is still there after.
        assert_eq!(wheel_rows(&mut 0.0, -1.0, 3), 2);
        assert_eq!(scrolled(0, -3, 20, 5), 0);
        assert_eq!(scrolled(2, 3, 20, 5), 5);
        assert_eq!(scrolled(14, 9, 20, 5), 15);
    }
}
