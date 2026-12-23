//! The in-viewport UI.
//!
//! ovRig has two panes, the viewport and the timeline. Everything else is an
//! overlay drawn into a [`DrawList`] that the renderer composites over the
//! scene: [`MarkingMenu`]s (radial, flick-selectable, nested), contextual
//! [`Hud`]s that follow the selection, one-line [`TextField`]s with
//! suggestions, and full-viewport editors over a dimmed scene. Nothing here
//! opens a window.

use ovrig_input::Gesture;
use ovrig_types::{font, Rect, Vec2};
use std::borrow::Cow;
use std::f32::consts::{PI, TAU};

pub use ovrig_types::draw::{DrawList, Prim, PrimKind};

pub mod code;
pub mod grip;
pub mod icons;
pub mod text;
pub mod usda;
pub use icons::Icon;
pub use text::{FieldHit, TextField, TextFieldLayout, TextOutcome};

/// Theme colours. One theme, tuned for an animation viewport: low chrome,
/// high contrast on the active item.
pub mod theme {
    use ovrig_types::Rgba;
    /// Panel fill.
    pub const PANEL: Rgba = Rgba::new(0.08, 0.09, 0.1, 0.82);
    /// Highlighted item.
    pub const ACTIVE: Rgba = Rgba::new(0.95, 0.62, 0.18, 0.95);
    /// Text.
    pub const TEXT: Rgba = Rgba::new(0.92, 0.93, 0.95, 1.0);
    /// Hairlines.
    pub const LINE: Rgba = Rgba::new(1.0, 1.0, 1.0, 0.18);
    /// Nothing.
    pub const NONE: Rgba = Rgba::new(0.0, 0.0, 0.0, 0.0);

    use ovrig_types::draw::Glass;
    /// The marking menu's wheel and rings: a thick clear lens. The scene
    /// shows through, barely hazed, and bends more and more toward the rim;
    /// the bevel reaches most of the way in so the whole body refracts.
    pub const GLASS: Glass = Glass {
        tint: Rgba::new(0.05, 0.06, 0.08, 0.1),
        rim: Rgba::new(1.0, 1.0, 1.0, 0.85),
        bevel: 84.0,
        depth: 30.0,
        frost: 0.12,
        corner: 0.0,
    };
    /// A label's plate: a thin pill of glass, hazed and darkened just
    /// enough to read its text over a busy scene.
    pub const GLASS_PILL: Glass = Glass {
        tint: Rgba::new(0.05, 0.06, 0.08, 0.38),
        rim: Rgba::new(1.0, 1.0, 1.0, 0.45),
        bevel: 9.0,
        depth: 6.0,
        frost: 0.6,
        corner: 0.0,
    };
    /// The wedge under the pointer: a brighter lozenge lit with the accent.
    pub const GLASS_LIT: Glass = Glass {
        tint: Rgba::new(0.98, 0.62, 0.2, 0.42),
        rim: Rgba::new(1.0, 0.95, 0.85, 0.95),
        bevel: 20.0,
        depth: 12.0,
        frost: 0.25,
        corner: 9.0,
    };
    /// The wedge a ring was opened from: the lozenge, dimmer.
    pub const GLASS_TRAIL: Glass = Glass {
        tint: Rgba::new(0.85, 0.55, 0.2, 0.22),
        rim: Rgba::new(1.0, 0.9, 0.75, 0.6),
        ..GLASS_LIT
    };
    /// The hub: a small bead of glass.
    pub const GLASS_HUB: Glass = Glass {
        tint: Rgba::new(1.0, 1.0, 1.0, 0.06),
        rim: Rgba::new(1.0, 1.0, 1.0, 0.8),
        bevel: 16.0,
        depth: 9.0,
        frost: 0.3,
        corner: 0.0,
    };
    /// The halo behind text and icons on clear glass, so they read over
    /// anything without darkening the whole wheel.
    pub const HALO: Rgba = Rgba::new(0.0, 0.0, 0.0, 0.55);
}

/// One marking-menu item. An item with children opens a nested ring.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuItem {
    /// Command id the tool or workspace handles.
    pub id: String,
    /// Label.
    pub label: String,
    /// The picture on its wedge.
    pub icon: Icon,
    /// Nested ring.
    pub children: Vec<MenuItem>,
    /// A setting: choosing it leaves the menu open on its ring.
    pub stays: bool,
}

impl MenuItem {
    /// A leaf item.
    pub fn new(id: &str, label: &str) -> MenuItem {
        MenuItem {
            id: id.to_string(),
            label: label.to_string(),
            icon: Icon::for_command(id),
            children: Vec::new(),
            stays: false,
        }
    }

    /// The item as a setting, whose choice leaves the menu open.
    pub fn staying(mut self) -> MenuItem {
        self.stays = true;
        self
    }

    /// The item with another icon than its command id suggests.
    pub fn with_icon(mut self, icon: Icon) -> MenuItem {
        self.icon = icon;
        self
    }

    /// An item that opens a nested ring.
    pub fn submenu(id: &str, label: &str, children: Vec<MenuItem>) -> MenuItem {
        MenuItem {
            id: id.to_string(),
            label: label.to_string(),
            icon: Icon::for_command(id),
            children,
            stays: false,
        }
    }
}

/// One row of the list under a marking menu: a command the wheel has no
/// wedge for, or a thing the menu is about (an operator on the mesh under
/// the pen) with its state.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuRow {
    /// Command id the tool or workspace handles; empty for a header.
    pub id: String,
    /// Label.
    pub label: String,
    /// Short text at the row's right edge, such as an operator's type.
    pub detail: String,
    /// The picture at its left, when it shows no state.
    pub icon: Icon,
    /// A section title: drawn, never chosen.
    pub header: bool,
    /// On or off, drawn as a dot at the row's left.
    pub state: Option<bool>,
    /// The command a tap on the dot runs; empty when the dot only shows
    /// the state and the whole row is one target.
    pub toggle: String,
    /// Choosing it, or its dot, leaves the menu open.
    pub stays: bool,
    /// Half the list's width: two such rows in a row share a line, which
    /// keeps a handful of short ones from pushing the rest out of sight.
    pub half: bool,
    /// A row that belongs to the one above it, drawn indented under it:
    /// a tool of the operator the list has open.
    pub sub: bool,
    /// Whether the row's own sub-rows are showing, drawn as an arrow at
    /// its right; `None` for a row that has none to show.
    pub open: Option<bool>,
}

impl MenuRow {
    /// A row that runs a command.
    pub fn new(id: &str, label: &str) -> MenuRow {
        MenuRow {
            id: id.to_string(),
            label: label.to_string(),
            detail: String::new(),
            icon: Icon::for_command(id),
            header: false,
            state: None,
            toggle: String::new(),
            stays: false,
            half: false,
            sub: false,
            open: None,
        }
    }

    /// A section title.
    pub fn header(label: &str) -> MenuRow {
        MenuRow {
            header: true,
            ..MenuRow::new("", label)
        }
    }

    /// The row with text at its right edge.
    pub fn detail(mut self, detail: &str) -> MenuRow {
        self.detail = detail.to_string();
        self
    }

    /// The row with an on/off dot.
    pub fn state(mut self, on: bool) -> MenuRow {
        self.state = Some(on);
        self
    }

    /// The row with a dot of its own to tap, which runs `command` and
    /// leaves the menu open.
    pub fn toggling(mut self, command: &str) -> MenuRow {
        self.toggle = command.to_string();
        self
    }

    /// The row as a setting, whose choice leaves the menu open.
    pub fn staying(mut self) -> MenuRow {
        self.stays = true;
        self
    }

    /// The row at half the list's width, sharing its line with the next
    /// such row.
    pub fn half(mut self) -> MenuRow {
        self.half = true;
        self
    }

    /// The row with another icon than its command id suggests.
    pub fn with_icon(mut self, icon: Icon) -> MenuRow {
        self.icon = icon;
        self
    }

    /// The row as one that belongs to the row above it.
    pub fn sub(mut self) -> MenuRow {
        self.sub = true;
        self
    }

    /// The row with an arrow that says whether its sub-rows are showing.
    pub fn opening(mut self, open: bool) -> MenuRow {
        self.open = Some(open);
        self
    }
}

/// What a marking menu shows: the wheel's items and the list under it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MenuContent {
    /// The wheel's items.
    pub items: Vec<MenuItem>,
    /// The list's rows; empty for a menu with no list.
    pub rows: Vec<MenuRow>,
}

impl From<Vec<MenuItem>> for MenuContent {
    fn from(items: Vec<MenuItem>) -> MenuContent {
        MenuContent {
            items,
            rows: Vec::new(),
        }
    }
}

/// What a marking menu did with a gesture.
#[derive(Clone, Debug, PartialEq)]
pub enum MenuOutcome {
    /// Still open.
    Open,
    /// An item was chosen.
    Chosen(String),
    /// A setting was chosen: the menu is still open, pinned, and its labels
    /// are due a [`MarkingMenu::relabel`].
    Applied(String),
    /// Closed without a choice (released in the dead zone).
    Dismissed,
}

/// The most wedges a ring shows. A longer one shows its items a page at a
/// time, with the last wedge, "More", for the next page.
pub const MAX_WEDGES: usize = 8;
/// The items on each page of such a ring.
const PAGE: usize = MAX_WEDGES - 1;

/// How wide a ring past the first is, in pixels.
pub const RING_BAND: f32 = 62.0;
/// The gap between a ring and the one round it.
const RING_GAP: f32 = 4.0;

/// The height of a list row in pixels: a finger's worth.
pub const LIST_ROW: f32 = 28.0;
/// The most rows the list shows before it scrolls.
pub const LIST_ROWS: usize = 10;
/// The list's width in pixels.
pub const LIST_WIDTH: f32 = 320.0;
/// The width of a row's dot, a target of its own when the dot toggles.
pub const LIST_DOT: f32 = 40.0;
/// The gap from the wheel's rim down to the list, clear of the bottom
/// wedge's label.
pub const LIST_BELOW: f32 = 46.0;
/// The gap from the wheel's rim up to the list, clear of the title.
const LIST_ABOVE: f32 = 86.0;
/// The margin inside the list's panel.
pub const LIST_PAD: f32 = 4.0;
/// How far a sub-row sits in from its row.
pub const LIST_SUB: f32 = 18.0;
/// The gap kept between the list and the pane's edge.
const LIST_EDGE: f32 = 8.0;
/// Room kept beside the wheel for the labels at its sides, or what they
/// take when that is more.
const SIDE_ROOM: f32 = 84.0;
/// The gap between the outermost ring and its labels.
const LABEL_GAP: f32 = 14.0;
/// The margin round a label's text, on its plate.
const LABEL_PAD: f32 = 7.0;
/// The size of a label's text.
const LABEL_SIZE: f32 = 13.0;
/// The gap kept between a label's plate and the pane's edge.
const LABEL_EDGE: f32 = 4.0;
/// The smallest the rings are drawn to fit a small pane, as a part of their
/// full size.
const LEAST_SCALE: f32 = 0.55;
/// How far a pointer may drift, in pixels, and still count as still.
const STILL: f32 = 4.0;
/// The longest between the two clicks of a double click.
const DOUBLE: std::time::Duration = std::time::Duration::from_millis(500);
/// Room kept over the wheel for a label and the menu's title.
const TITLE_ROOM: f32 = 62.0;
/// Room kept under the wheel for a label.
const LABEL_ROOM: f32 = 34.0;
/// Rows a wheel notch scrolls where the list shows more than that.
const LIST_WHEEL_ROWS: usize = 3;
/// Fewest lines of a longer list that show in a small pane.
const LIST_LEAST: usize = 3;

/// The rows a wheel's notch moves a list that shows `shown` of them: never
/// so many that a row is gone past without having been seen.
pub fn wheel_step(shown: usize) -> f32 {
    LIST_WHEEL_ROWS.min(shown.saturating_sub(1)).max(1) as f32
}

/// A wedge a ring shows: one of its items, the way to its next page, or
/// nothing.
struct Wedge<'a> {
    /// The item, by its place among the ring's items; `None` for "More".
    item: Option<usize>,
    /// Nothing at all: a place on the last page past the last item.
    blank: bool,
    id: &'a str,
    label: Cow<'a, str>,
    icon: Icon,
    /// Whether it has a ring of its own.
    opens: bool,
    stays: bool,
}

/// The height of a list that shows `lines`.
fn list_height(lines: usize) -> f32 {
    lines as f32 * LIST_ROW + 2.0 * LIST_PAD
}

/// The lines a list that is `room` high shows.
fn list_fits(room: f32) -> usize {
    ((room - 2.0 * LIST_PAD) / LIST_ROW).floor().max(0.0) as usize
}

/// How many pages `count` items take.
fn pages(count: usize) -> usize {
    if count <= MAX_WEDGES {
        1
    } else {
        count.div_ceil(PAGE)
    }
}

/// The wedges of page `page` of a ring of `items`. Every page of a ring
/// has as many, blank ones past the last item, so "More" stays under a
/// pointer that goes through them.
fn page_of(items: &[MenuItem], page: usize) -> Vec<Wedge<'_>> {
    let wedge = |at: usize| Wedge {
        item: Some(at),
        blank: false,
        id: &items[at].id,
        label: Cow::Borrowed(items[at].label.as_str()),
        icon: items[at].icon,
        opens: !items[at].children.is_empty(),
        stays: items[at].stays,
    };
    let count = pages(items.len());
    if count == 1 {
        return (0..items.len()).map(wedge).collect();
    }
    let page = page.min(count - 1);
    let first = page * PAGE;
    let last = items.len().min(first + PAGE);
    let other = |id: &'static str, label: String| Wedge {
        item: None,
        blank: id.is_empty(),
        id,
        label: Cow::Owned(label),
        icon: Icon::More,
        opens: false,
        stays: false,
    };
    let mut wedges: Vec<Wedge> = (first..last).map(wedge).collect();
    wedges.resize_with(PAGE, || other("", String::new()));
    wedges.push(other("more", format!("More {}/{count}", page + 1)));
    wedges
}

/// Where the text of a label `width` wide starts, across from the wheel's
/// centre: past the ring on the side its wedge points to, or centred on a
/// wedge that points up or down.
fn label_start(cos: f32, reach: f32, width: f32) -> f32 {
    cos * reach
        - if cos > 0.3 {
            0.0
        } else if cos < -0.3 {
            width
        } else {
            width * 0.5
        }
}

/// A pie menu. Items sit on wedges, each with its icon, the first at the
/// top, going clockwise. Pointing past the hub highlights a wedge; releasing
/// picks it. A wedge that holds more opens its items as a second ring round
/// the first, which stays where it is with that wedge marked; a wedge of
/// the second ring that holds more opens a third round that. Flicking out
/// of a ring through such a wedge opens its ring under the pointer, so
/// expert flicks chain, and coming back onto another wedge of an inner ring
/// closes what was open past it.
///
/// A ring with more than [`MAX_WEDGES`] items turns its page in place: its
/// last wedge, "More", brings the next items onto the same ring, the first
/// after the last, and says which page it is. A tap on the hub goes back a
/// page before it goes back a ring.
///
/// A wheel opened by an edge is moved to fit the pane, away from the
/// pointer. While the pointer is held it is measured from where it was
/// pressed, so the direction flicked chooses and a pointer that has not
/// moved is on the hub. Once the menu is pinned, a pointer the wheel has
/// moved under lights nothing until it moves.
///
/// Releasing on the hub without moving pins the menu open, for a pen or a
/// finger that would rather look first: hovering highlights, a tap on a
/// wedge picks it or opens its ring, a tap on the wedge whose ring is open
/// closes that ring, a tap on the hub goes back a ring and then closes, and
/// a tap outside closes.
///
/// The first ring can carry a list under the wheel ([`MenuRow`]), like a
/// context menu: dragging from the hub down onto a row and letting go
/// chooses it, and pinned, hovering lights a row and a tap chooses it. A
/// list longer than [`LIST_ROWS`] scrolls with the wheel, or with a drag
/// once pinned.
#[derive(Clone, Debug)]
pub struct MarkingMenu {
    root: Vec<MenuItem>,
    /// The item whose ring is open on each ring but the outermost.
    path: Vec<usize>,
    /// The page each ring shows; the first where there is no entry.
    pages: Vec<usize>,
    /// A held pointer has turned the page and is past the ring still: it
    /// turns the next one after it has been back on the ring.
    turned: bool,
    center: Vec2,
    pointer: Vec2,
    pinned: bool,
    rows: Vec<MenuRow>,
    /// The first row the list shows.
    top: usize,
    /// The wheel's motion not yet a whole row.
    wheel: f32,
    /// A drag pulling the list: where it began and the first row then.
    pull: Option<(f32, usize)>,
    /// The pane the wheel and the list are kept inside; anywhere when
    /// `None`.
    pub bounds: Option<Rect>,
    /// How far the wheel was moved from under a held pointer to fit the
    /// pane.
    slip: Vec2,
    /// The wheel was moved or drawn at another size since the pointer was
    /// last let go of.
    moved: bool,
    /// Where the pointer was when the wheel moved under it with the menu
    /// pinned: there it counts as on the hub.
    still: Option<Vec2>,
    /// Where the pointer was, and when, as the list put another row under
    /// it: the second click of a double click is for the row that went.
    swapped: Option<(Vec2, std::time::Instant)>,
    /// The size the rings are drawn at, as a part of their full size.
    scale: f32,
    /// What the menu is about, shown over the wheel: the control under the
    /// pen, or the scene.
    pub title: String,
    /// Radius of the dead zone in pixels.
    pub dead_zone: f32,
    /// Outer radius of the ring in pixels.
    pub radius: f32,
}

impl MarkingMenu {
    /// A menu opened at `center`.
    pub fn open(items: Vec<MenuItem>, center: Vec2) -> MarkingMenu {
        MarkingMenu {
            root: items,
            path: Vec::new(),
            pages: Vec::new(),
            turned: false,
            center,
            pointer: center,
            pinned: false,
            rows: Vec::new(),
            top: 0,
            wheel: 0.0,
            pull: None,
            bounds: None,
            slip: Vec2::default(),
            moved: false,
            still: None,
            swapped: None,
            scale: 1.0,
            title: String::new(),
            dead_zone: 18.0,
            radius: 110.0,
        }
    }

    /// Moves the wheel so its open rings and their labels are inside the
    /// pane, as near the pointer as that allows. Rings that are too tall or
    /// too wide for the pane are drawn smaller, and labels too long for it
    /// share what room there is. A list under or over the wheel gets room
    /// for a few of its lines too.
    pub fn fit(&mut self) {
        let Some(pane) = self.bounds else {
            return;
        };
        let was = (self.center, self.scale);
        self.settle_in(pane, 1.0);
        if !self.listed_well() {
            self.make_room(pane);
        }
        let by = self.center - was.0;
        let along = |at: Vec2| Vec2::new(at.x + by.x, at.y + by.y);
        self.pointer = along(self.pointer);
        self.slip = along(self.slip);
        self.moved |= (self.center, self.scale) != was;
    }

    /// Moves the wheel into the pane, drawn no larger than `most` of its
    /// full size.
    fn settle_in(&mut self, pane: Rect, most: f32) {
        self.scale = 1.0;
        let rim = self.rim();
        let across = (pane.width() - 2.0 * SIDE_ROOM) / (2.0 * rim);
        let down = (pane.height() - TITLE_ROOM - LABEL_ROOM) / (2.0 * rim);
        self.scale = across.min(down).min(most).clamp(LEAST_SCALE, 1.0);
        let rim = self.rim();
        let (left, right) = self.side_room(pane);
        let place = |at: f32, lo: f32, hi: f32, before: f32, after: f32| {
            let (lo, hi) = (lo + rim + before, hi - rim - after);
            if lo > hi {
                (lo + hi) * 0.5
            } else {
                at.clamp(lo, hi)
            }
        };
        self.center = Vec2::new(
            place(self.center.x, pane.min.x, pane.max.x, left, right),
            place(
                self.center.y,
                pane.min.y,
                pane.max.y,
                TITLE_ROOM,
                LABEL_ROOM,
            ),
        );
    }

    /// Fewest lines the list is to show: all of a short one. A list with a
    /// row that opens may grow, and is given the room beforehand, so it
    /// stays where it is when it does.
    fn least_lines(&self) -> usize {
        if self.rows.iter().any(|row| row.open.is_some()) {
            LIST_LEAST
        } else {
            self.list_lines().min(LIST_LEAST)
        }
    }

    /// Whether the list, if there is one, has room for its fewest lines.
    fn listed_well(&self) -> bool {
        let Some((least, pane)) = self.list_needs() else {
            return true;
        };
        let (under, over) = self.list_room(pane);
        under.max(over) >= least || self.list_beside(pane).is_some()
    }

    /// The fewest lines of the list and the pane it is in; `None` where it
    /// has all the room it wants or does not show.
    fn list_needs(&self) -> Option<(usize, Rect)> {
        if !self.path.is_empty() || self.rows.is_empty() {
            return None;
        }
        Some((self.least_lines(), self.bounds?))
    }

    /// Moves the wheel up or down as little as gives the list its fewest
    /// lines under or over it. Where the pane is too low for that the wheel
    /// goes aside and the list stands beside it, and where it is too narrow
    /// as well the wheel is drawn smaller.
    fn make_room(&mut self, pane: Rect) {
        let least = self.least_lines();
        let before = self.center;
        let up_or_down = |menu: &MarkingMenu| {
            let rim = menu.rim();
            let list = list_height(least) + LIST_EDGE;
            let highest = pane.min.y + rim + TITLE_ROOM;
            let lowest = pane.max.y - rim - LABEL_ROOM;
            let under = pane.max.y - list - LIST_BELOW - rim;
            let over = pane.min.y + list + LIST_ABOVE + rim;
            // Half a pixel, so the room is not a rounding short of it.
            let near = |y: f32| (y - before.y).abs();
            let under = (under >= highest).then(|| under.min(before.y).max(highest) - 0.5);
            let over = (over <= lowest).then(|| over.max(before.y).min(lowest) + 0.5);
            match (under, over) {
                (Some(a), Some(b)) => Some(if near(a) <= near(b) { a } else { b }),
                (a, b) => a.or(b),
            }
        };
        if let Some(y) = up_or_down(self) {
            self.center.y = y;
            return;
        }
        let rim = self.rim();
        let (left, right) = self.side_room(pane);
        let beside = LIST_WIDTH + LIST_EDGE;
        if 2.0 * rim + left + right + beside <= pane.width() {
            // The list goes to the side the wheel has to move least for.
            let first = pane.max.x - beside - right - rim;
            let last = pane.min.x + beside + left + rim;
            let x = self.center.x;
            self.center.x = if (x - first).max(0.0) <= (last - x).max(0.0) {
                x.min(first)
            } else {
                x.max(last)
            };
            return;
        }
        let list = list_height(least) + LIST_EDGE;
        let room = pane.height() - TITLE_ROOM - LIST_BELOW - list - 1.0;
        self.settle_in(pane, room / (2.0 * self.radius));
        if let Some(y) = up_or_down(self) {
            self.center.y = y;
        }
    }

    /// The room for labels at the wheel's left and right: what neither side
    /// can have whole is shared.
    fn side_room(&self, pane: Rect) -> (f32, f32) {
        let (left, right) = self.label_room();
        let spare = (pane.width() - 2.0 * self.rim()).max(0.0);
        let half = spare * 0.5;
        (
            left.min(half.max(spare - right)),
            right.min(half.max(spare - left)),
        )
    }

    /// How many lines of the list there is room for under the wheel, and
    /// over it.
    fn list_room(&self, pane: Rect) -> (usize, usize) {
        let below = self.center.y + self.span(0).1 + LIST_BELOW;
        let above = self.center.y - self.span(0).1 - LIST_ABOVE;
        (
            list_fits(pane.max.y - LIST_EDGE - below),
            list_fits(above - pane.min.y - LIST_EDGE),
        )
    }

    /// Where the list stands beside the wheel, clear of the labels there,
    /// and how many lines it shows; `None` without the room.
    fn list_beside(&self, pane: Rect) -> Option<(Rect, usize)> {
        let rim = self.span(0).1;
        let (left, right) = self.side_room(pane);
        let after = self.center.x + rim + right;
        let before = self.center.x - rim - left - LIST_WIDTH;
        // A hair of play: the wheel was put just far enough aside.
        let x = if after + LIST_WIDTH + LIST_EDGE <= pane.max.x + 0.5 {
            after
        } else if before >= pane.min.x + LIST_EDGE - 0.5 {
            before
        } else {
            return None;
        };
        let shown = list_fits(pane.height() - 2.0 * LIST_EDGE)
            .min(self.list_lines())
            .clamp(1, LIST_ROWS);
        // It stands as it is with every row closed, and high enough to have
        // room for one that opens: the rows stay under the pointer then.
        let lines = self.lines();
        let closed = lines.iter().filter(|(row, _)| !self.rows[*row].sub).count();
        let most = if self.rows.iter().any(|row| row.open.is_some()) {
            LIST_ROWS
        } else {
            shown
        };
        let y = (self.center.y - list_height(closed.min(LIST_ROWS)) * 0.5)
            .min(pane.max.y - LIST_EDGE - list_height(most))
            .max(pane.min.y + LIST_EDGE);
        Some((Rect::from_xywh(x, y, LIST_WIDTH, list_height(shown)), shown))
    }

    /// The room the outermost ring's labels need past its rim, at its left
    /// and at its right, on whichever of its pages needs the most.
    fn label_room(&self) -> (f32, f32) {
        let items = self.items_at(self.path.len());
        let rim = self.rim();
        let mut room = (SIDE_ROOM, SIDE_ROOM);
        for page in 0..pages(items.len()) {
            let wedges = page_of(items, page);
            let wedge = TAU / wedges.len().max(1) as f32;
            for (index, each) in wedges.iter().enumerate() {
                let cos = (index as f32 * wedge - PI * 0.5).cos();
                let width = font::width(&each.label, LABEL_SIZE);
                let start = label_start(cos, rim + LABEL_GAP, width);
                let edge = LABEL_PAD + LABEL_EDGE;
                room.0 = room.0.max(edge - start - rim);
                room.1 = room.1.max(start + width + edge - rim);
            }
        }
        room
    }

    /// The pointer moved to `position`: measured from the press while it is
    /// held, and on the hub while it is where the wheel moved under it.
    fn point_at(&mut self, position: Vec2) {
        if !self.pinned {
            let along = Vec2::new(position.x + self.slip.x, position.y + self.slip.y);
            let moved = self.slip != Vec2::default();
            self.pointer = if moved && self.list_hit(position).is_some() {
                // A row is aimed at by sight, not by a direction: the one
                // chosen is the one under the pointer.
                position
            } else if moved && (self.list_hit(along).is_some() || self.toward_list(position)) {
                // Not on the list yet, so still on the wedge it went over.
                let d = along - self.center;
                let far = d.length().max(1.0);
                let by = far.min(self.rim()) / far;
                Vec2::new(self.center.x + d.x * by, self.center.y + d.y * by)
            } else {
                along
            };
        } else if self.still.is_some_and(|at| at.distance(position) < STILL) {
            self.pointer = self.center;
        } else {
            self.still = None;
            self.pointer = position;
        }
    }

    /// The menu stays open with nothing held, the pointer at `position`.
    /// The wheel may have moved under it, and then it is on the hub until
    /// it moves: what is under it was not what it pointed at.
    fn settle(&mut self, position: Vec2) {
        self.turned = false;
        if self.pinned && !self.listed_well() {
            // Back from a ring that had moved the wheel to where the list
            // has no room.
            self.fit();
        }
        if self.pinned && std::mem::take(&mut self.moved) {
            self.slip = Vec2::default();
            // On a row it is on what it chose.
            if self.list_hit(position).is_none() {
                self.still = Some(position);
                self.pointer = self.center;
            }
        }
    }

    /// The list under the wheel as it now reads. The scroll is kept, so a
    /// row that changed state stays where the pointer is.
    ///
    /// When a row has opened, the list moves just far enough to show its
    /// sub-rows, and never so far that the row itself leaves the top.
    pub fn set_rows(&mut self, rows: Vec<MenuRow>) {
        let opened = |rows: &[MenuRow]| -> Option<String> {
            let at = rows.iter().position(|r| r.open == Some(true))?;
            Some(rows[at].id.clone())
        };
        let fresh = opened(&rows).filter(|id| opened(&self.rows).as_ref() != Some(id));
        let was = self.row_at(self.pointer);
        self.rows = rows;
        if fresh.is_some() {
            self.reveal_open();
        }
        if was.is_some() && self.row_at(self.pointer) != was {
            self.swapped = Some((self.pointer, std::time::Instant::now()));
        }
    }

    /// The id of the list's row at `point`.
    fn row_at(&self, point: Vec2) -> Option<String> {
        match self.list_hit(point)? {
            ListHit::Row(index) | ListHit::Dot(index) => Some(self.rows[index].id.clone()),
            ListHit::Panel => None,
        }
    }

    /// Scrolls so the open row and its sub-rows show.
    fn reveal_open(&mut self) {
        let Some((_, shown)) = self.list_rect() else {
            return;
        };
        let Some(row) = self.rows.iter().position(|r| r.open == Some(true)) else {
            return;
        };
        let subs = self.rows[row + 1..].iter().take_while(|r| r.sub).count();
        let lines = self.lines();
        let line_of = |index: usize| {
            lines
                .iter()
                .position(|&(a, b)| a == index || b == Some(index))
                .unwrap_or(0)
        };
        let (first, last) = (line_of(row), line_of(row + subs));
        let top = self.list_top();
        if last >= top + shown {
            self.top = (last + 1 - shown).min(first);
        } else if first < top {
            self.top = first;
        }
    }

    /// The list's rows.
    pub fn rows(&self) -> &[MenuRow] {
        &self.rows
    }

    /// The ids of the wedges the first ring shows.
    pub fn wedges(&self) -> Vec<&str> {
        self.ring_at(0)
            .iter()
            .filter(|wedge| !wedge.blank)
            .map(|wedge| wedge.id)
            .collect()
    }

    /// The list's lines: each a row, or two half-width rows side by side.
    fn lines(&self) -> Vec<(usize, Option<usize>)> {
        let half = |i: usize| self.rows.get(i).is_some_and(|r| r.half && !r.header);
        let mut lines = Vec::new();
        let mut i = 0;
        while i < self.rows.len() {
            if half(i) && half(i + 1) {
                lines.push((i, Some(i + 1)));
                i += 2;
            } else {
                lines.push((i, None));
                i += 1;
            }
        }
        lines
    }

    /// How many lines the list has; no more than its rows.
    pub fn list_lines(&self) -> usize {
        self.lines().len()
    }

    /// The first line the list shows.
    pub fn list_top(&self) -> usize {
        match self.list_rect() {
            Some((_, shown)) => self.top.min(self.list_lines() - shown),
            None => 0,
        }
    }

    /// Where the list is drawn and how many lines it shows: under the
    /// wheel, above it when the pane has no room below, beside it when there
    /// is next to none above either, and never off the pane. `None` when
    /// there is no list or a nested ring is open.
    pub fn list_rect(&self) -> Option<(Rect, usize)> {
        if !self.path.is_empty() || self.rows.is_empty() {
            return None;
        }
        let want = self.list_lines().min(LIST_ROWS);
        let height = list_height;
        let below = self.center.y + self.span(0).1 + LIST_BELOW;
        let above = self.center.y - self.span(0).1 - LIST_ABOVE;
        let mut x = self.center.x - LIST_WIDTH * 0.5;
        let (y, shown) = match self.bounds {
            None => (below, want),
            Some(pane) => {
                x = x
                    .min(pane.max.x - LIST_WIDTH - LIST_EDGE)
                    .max(pane.min.x + LIST_EDGE);
                let (under, over) = self.list_room(pane);
                if under.max(over) < self.least_lines() {
                    if let Some(beside) = self.list_beside(pane) {
                        return Some(beside);
                    }
                }
                if under >= want {
                    (below, want)
                } else if over >= want {
                    (above - height(want), want)
                } else if under >= over {
                    (below, under.max(1))
                } else {
                    (above - height(over), over)
                }
            }
        };
        Some((Rect::from_xywh(x, y, LIST_WIDTH, height(shown)), shown))
    }

    /// What of the list is at `point`. The wheel keeps a pointer that is
    /// still inside its radius.
    fn list_hit(&self, point: Vec2) -> Option<ListHit> {
        let (rect, shown) = self.list_rect()?;
        if point.distance(self.center) <= self.span(0).1 || !rect.contains(point) {
            return None;
        }
        let line = ((point.y - rect.min.y - LIST_PAD) / LIST_ROW).floor();
        if line < 0.0 || line as usize >= shown {
            return Some(ListHit::Panel);
        }
        let (first, second) = self.lines()[self.list_top() + line as usize];
        let middle = rect.min.x + LIST_WIDTH * 0.5;
        let (index, left) = match second {
            Some(second) if point.x >= middle => (second, middle),
            _ => (first, rect.min.x + LIST_PAD),
        };
        let row = &self.rows[index];
        if row.header {
            Some(ListHit::Panel)
        } else if row.state.is_some() && !row.toggle.is_empty() && point.x < left + LIST_DOT {
            Some(ListHit::Dot(index))
        } else {
            Some(ListHit::Row(index))
        }
    }

    /// The list row under the pointer, and whether the pointer is on its
    /// dot.
    pub fn highlighted_row(&self) -> Option<(usize, bool)> {
        match self.list_hit(self.pointer)? {
            ListHit::Row(index) => Some((index, false)),
            ListHit::Dot(index) => Some((index, true)),
            ListHit::Panel => None,
        }
    }

    /// Whether `point` is between the wheel and the list, where a drag
    /// from the hub to a row passes: a wedge with a ring behind it must not
    /// open there.
    fn toward_list(&self, point: Vec2) -> bool {
        let Some((rect, _)) = self.list_rect() else {
            return false;
        };
        if rect.min.x > self.center.x || rect.max.x < self.center.x {
            // Beside the wheel, the way there is across.
            let (left, right) = if rect.min.x > self.center.x {
                (self.center.x, rect.max.x)
            } else {
                (rect.min.x, self.center.x)
            };
            let (top, foot) = (rect.min.y.min(self.center.y), rect.max.y.max(self.center.y));
            return point.x >= left && point.x <= right && point.y >= top && point.y <= foot;
        }
        let (lo, hi) = if rect.min.y > self.center.y {
            (self.center.y, rect.max.y)
        } else {
            (rect.min.y, self.center.y)
        };
        point.x >= rect.min.x && point.x <= rect.max.x && point.y >= lo && point.y <= hi
    }

    /// Moves the list by `by` rows, down it when positive.
    fn scroll_list(&mut self, by: i64) {
        let Some((_, shown)) = self.list_rect() else {
            return;
        };
        let last = (self.list_lines() - shown) as i64;
        self.top = (self.list_top() as i64 + by).clamp(0, last) as usize;
    }

    /// Chooses what of the list was let go of or tapped.
    fn choose(&mut self, hit: ListHit) -> MenuOutcome {
        match hit {
            ListHit::Panel => {
                self.pinned = true;
                MenuOutcome::Open
            }
            ListHit::Dot(index) => {
                self.pinned = true;
                MenuOutcome::Applied(self.rows[index].toggle.clone())
            }
            ListHit::Row(index) if self.rows[index].stays => {
                self.pinned = true;
                MenuOutcome::Applied(self.rows[index].id.clone())
            }
            ListHit::Row(index) => MenuOutcome::Chosen(self.rows[index].id.clone()),
        }
    }

    /// Where a hand would tap for something the menu shows, for a script:
    /// `wedge:ID` in the open ring, `row:LABEL` for a list row and
    /// `dot:LABEL` for its dot, the label with spaces as underscores. A
    /// row scrolled out of the list is scrolled into it first, as a hand
    /// turns the wheel to reach it. `None` for what is not there.
    pub fn target(&mut self, what: &str) -> Option<Vec2> {
        let (kind, name) = what.split_once(':')?;
        // A row asked for by its name is meant, wherever it stands.
        self.swapped = None;
        if kind == "wedge" {
            // The outermost ring first: it is the one that was just opened.
            let (level, index) = (0..=self.path.len()).rev().find_map(|level| {
                let at = self.ring_at(level).iter().position(|i| i.id == name)?;
                Some((level, at))
            })?;
            let mid = index as f32 * TAU / self.ring_at(level).len() as f32 - PI * 0.5;
            let (lo, hi) = self.span(level);
            let reach = (lo + hi) * 0.5;
            return Some(Vec2::new(
                self.center.x + mid.cos() * reach,
                self.center.y + mid.sin() * reach,
            ));
        }
        let (rect, shown) = self.list_rect()?;
        let index = self
            .rows
            .iter()
            .position(|r| !r.header && r.label.replace(' ', "_") == name)?;
        let lines = self.lines();
        let line = lines
            .iter()
            .position(|&(a, b)| a == index || b == Some(index))?;
        let mut top = self.list_top();
        if line < top || line >= top + shown {
            let to = if line < top { line } else { line + 1 - shown };
            self.scroll_list(to as i64 - top as i64);
            top = self.list_top();
        }
        let left = match lines[line].1 {
            Some(second) if second == index => rect.min.x + LIST_WIDTH * 0.5,
            _ => rect.min.x + LIST_PAD,
        };
        let x = match kind {
            "dot" => left + LIST_DOT * 0.5,
            "row" => left + LIST_WIDTH * 0.25,
            _ => return None,
        };
        let y = rect.min.y + LIST_PAD + ((line - top) as f32 + 0.5) * LIST_ROW;
        Some(Vec2::new(x, y))
    }

    /// Whether the menu stays open with nothing held.
    pub fn pinned(&self) -> bool {
        self.pinned
    }

    /// The wedges of the outermost ring: the one last opened.
    fn ring(&self) -> Vec<Wedge<'_>> {
        self.ring_at(self.path.len())
    }

    /// The wedges ring `level` shows, on the page it is on.
    fn ring_at(&self, level: usize) -> Vec<Wedge<'_>> {
        page_of(self.items_at(level), self.page(level))
    }

    /// The items of ring `level`, on all its pages: 0 is the first, round
    /// the hub, and each one after it is what the open wedge of the ring
    /// before holds.
    fn items_at(&self, level: usize) -> &[MenuItem] {
        let mut items: &[MenuItem] = &self.root;
        for index in self.path.iter().take(level) {
            items = &items[*index].children;
        }
        items
    }

    /// The page ring `level` is on, from 0.
    fn page(&self, level: usize) -> usize {
        self.pages.get(level).copied().unwrap_or(0)
    }

    /// Closes the rings past `level`, which stays on its page.
    fn close_past(&mut self, level: usize) {
        self.path.truncate(level);
        self.pages.truncate(level + 1);
    }

    /// Opens the ring of item `index` of the outermost ring round it.
    fn open_ring(&mut self, index: usize) {
        self.pages.resize(self.path.len() + 1, 0);
        self.path.push(index);
        self.fit();
    }

    /// Turns the outermost ring to its next page, after the last to the
    /// first. The wheel stays where it is.
    fn next_page(&mut self) {
        let level = self.path.len();
        let count = pages(self.items_at(level).len());
        self.pages.resize(level + 1, 0);
        self.pages[level] = (self.pages[level] + 1) % count;
    }

    /// Goes back a page of the outermost ring, else closes that ring.
    /// Returns whether there was anything to go back from.
    fn go_back(&mut self) -> bool {
        let level = self.path.len();
        if self.page(level) > 0 {
            self.pages[level] -= 1;
            true
        } else if level > 0 {
            self.close_past(level - 1);
            true
        } else {
            false
        }
    }

    /// How many rings are showing.
    pub fn rings(&self) -> usize {
        self.path.len() + 1
    }

    /// The radii ring `level` lies between.
    fn span(&self, level: usize) -> (f32, f32) {
        let rim = |level: usize| (self.radius + level as f32 * RING_BAND) * self.scale;
        match level {
            0 => (self.dead_zone, rim(0)),
            _ => (rim(level - 1), rim(level)),
        }
    }

    /// The outer radius of the outermost ring.
    fn rim(&self) -> f32 {
        self.span(self.path.len()).1
    }

    /// The ring and the wedge under the pointer, if it is past the dead
    /// zone. Past the outermost ring it is still on that ring's wedge.
    fn hot(&self) -> Option<(usize, usize)> {
        let d = self.pointer - self.center;
        let far = d.length();
        if far < self.dead_zone || self.list_hit(self.pointer).is_some() {
            return None;
        }
        let last = self.path.len();
        let level = (0..last)
            .find(|level| far <= self.span(*level).1)
            .unwrap_or(last);
        let items = self.ring_at(level);
        if items.is_empty() {
            return None;
        }
        // Angle clockwise from straight up.
        let angle = (d.x.atan2(-d.y) + TAU) % TAU;
        let wedge = TAU / items.len() as f32;
        let index = (((angle + wedge * 0.5) / wedge) as usize) % items.len();
        Some((level, index))
    }

    /// The wedge of the outermost ring under the pointer, if it is past the
    /// dead zone and on no ring inside that one.
    pub fn highlighted(&self) -> Option<usize> {
        let (level, index) = self.hot()?;
        (level == self.path.len() && !self.ring()[index].blank).then_some(index)
    }

    /// Whether the pointer is well outside the wheel and its labels.
    fn beyond(&self) -> bool {
        self.pointer.distance(self.center) > self.rim() + 40.0
    }

    /// The items again, as they read after a setting changed. The menu stays
    /// on its ring while that ring is still there.
    pub fn relabel(&mut self, items: Vec<MenuItem>) {
        // The ring is found again by its items' ids: a changed setting can
        // add or take wedges before it.
        let mut ids = Vec::new();
        let mut ring: &[MenuItem] = &self.root;
        for index in &self.path {
            ids.push(ring[*index].id.clone());
            ring = &ring[*index].children;
        }
        self.root = items;
        let mut ring: &[MenuItem] = &self.root;
        let mut path = Vec::new();
        for id in &ids {
            let found = ring
                .iter()
                .position(|item| item.id == *id && !item.children.is_empty());
            let Some(index) = found else {
                break;
            };
            path.push(index);
            ring = &ring[index].children;
        }
        self.close_past(path.len());
        self.path = path;
        // A ring that has got shorter shows its last page.
        for level in 0..self.pages.len() {
            let last = pages(self.items_at(level).len()) - 1;
            self.pages[level] = self.pages[level].min(last);
        }
    }

    /// Picks a wedge of ring `level`. The rings past that one close first;
    /// the wedge whose ring was open only closes it.
    fn pick_at(&mut self, level: usize, index: usize) -> MenuOutcome {
        let item = self.ring_at(level)[index].item;
        let was_open = item.is_some() && self.path.get(level).copied() == item;
        self.close_past(level);
        if was_open {
            self.pointer = self.center;
            return MenuOutcome::Open;
        }
        self.pick(index)
    }

    /// Picks a wedge of the outermost ring: turns its page, or opens the
    /// wedge's ring round it.
    fn pick(&mut self, index: usize) -> MenuOutcome {
        let ring = self.ring();
        let wedge = &ring[index];
        let id = wedge.id.to_string();
        match wedge.item {
            None if wedge.blank => MenuOutcome::Open,
            None => {
                self.next_page();
                MenuOutcome::Open
            }
            Some(_) if wedge.stays => {
                self.pinned = true;
                MenuOutcome::Applied(id)
            }
            Some(_) if !wedge.opens => MenuOutcome::Chosen(id),
            Some(item) => {
                self.open_ring(item);
                self.pointer = self.center;
                MenuOutcome::Open
            }
        }
    }

    /// Follows a held pointer over the rings: back on another wedge of an
    /// inner ring, what was open past it closes, and out through a wedge
    /// that holds more, its ring opens or the page turns.
    fn track(&mut self) {
        let Some((level, index)) = self.hot() else {
            self.turned = false;
            return;
        };
        let wedge = &self.ring_at(level)[index];
        let (item, opens, blank) = (wedge.item, wedge.opens, wedge.blank);
        if self.path.get(level).is_some_and(|open| Some(*open) != item) {
            self.close_past(level);
        }
        let flicked_out = self.pointer.distance(self.center) > self.span(level).1;
        if !flicked_out {
            self.turned = false;
        } else if level == self.path.len() && !self.toward_list(self.pointer) {
            match item {
                Some(item) if opens => self.open_ring(item),
                None if !self.turned && !blank => {
                    self.next_page();
                    self.turned = true;
                }
                _ => {}
            }
        }
    }

    /// The held pointer was let go of.
    fn release(&mut self) -> MenuOutcome {
        if let Some(hit) = self.list_hit(self.pointer) {
            return self.choose(hit);
        }
        match self.hot() {
            Some(_) if self.pinned && self.beyond() => MenuOutcome::Dismissed,
            Some((level, index)) => {
                let wedge = &self.ring_at(level)[index];
                let (item, opens, blank) = (wedge.item, wedge.opens, wedge.blank);
                if !self.pinned && (opens || item.is_none()) {
                    // Let go on a wedge with a ring or a page behind it:
                    // that opens and waits for a tap.
                    self.pinned = true;
                    self.close_past(level);
                    match item {
                        Some(item) => self.open_ring(item),
                        None if !self.turned && !blank => self.next_page(),
                        None => {}
                    }
                    return MenuOutcome::Open;
                }
                self.pick_at(level, index)
            }
            None if self.still.is_some() => MenuOutcome::Open,
            // Let go on the hub of the first ring: stay open.
            None if self.path.is_empty() && !self.pinned => {
                self.pinned = true;
                MenuOutcome::Open
            }
            None => MenuOutcome::Dismissed,
        }
    }

    /// Feeds a menu gesture.
    pub fn handle(&mut self, gesture: &Gesture) -> MenuOutcome {
        match gesture {
            Gesture::MenuTrack { position } => {
                self.point_at(*position);
                self.track();
                MenuOutcome::Open
            }
            Gesture::MenuRelease { position } => {
                self.point_at(*position);
                let outcome = self.release();
                self.settle(*position);
                outcome
            }
            Gesture::Hover { position, .. } if self.pinned => {
                self.point_at(*position);
                MenuOutcome::Open
            }
            Gesture::Tap { position, .. } if self.pinned => {
                self.point_at(*position);
                if self.still.take().is_some() {
                    // On what the wheel moved there, which nothing has lit
                    // yet: this tap lights it, and the next one picks it.
                    self.pointer = *position;
                    return MenuOutcome::Open;
                }
                if self.swapped.is_some_and(|(at, since)| {
                    at.distance(*position) < STILL && since.elapsed() < DOUBLE
                }) {
                    return MenuOutcome::Open;
                }
                if let Some(hit) = self.list_hit(*position) {
                    return self.choose(hit);
                }
                let outcome = match self.hot() {
                    Some(_) if self.beyond() => MenuOutcome::Dismissed,
                    Some((level, index)) => self.pick_at(level, index),
                    None if self.go_back() => MenuOutcome::Open,
                    None => MenuOutcome::Dismissed,
                };
                self.settle(*position);
                outcome
            }
            Gesture::Scroll { lines, .. } => {
                // Wheel up brings the rows above into view. A trackpad
                // sends fractions of a line, which add up to rows.
                let shown = self.list_rect().map_or(0, |(_, shown)| shown);
                self.wheel -= lines * wheel_step(shown);
                let whole = self.wheel.trunc();
                self.wheel -= whole;
                self.scroll_list(whole as i64);
                MenuOutcome::Open
            }
            Gesture::DragBegin { point, .. }
                if self.pinned && self.list_hit(point.position).is_some() =>
            {
                self.still = None;
                self.pointer = point.position;
                self.pull = Some((point.position.y, self.list_top()));
                MenuOutcome::Open
            }
            Gesture::Drag { point, .. } | Gesture::DragEnd { point, .. } if self.pull.is_some() => {
                if let Some((from, top)) = self.pull {
                    // The list follows the pointer: dragging up moves down it.
                    let by = ((from - point.position.y) / LIST_ROW).round() as i64;
                    self.top = top;
                    self.scroll_list(by);
                }
                self.pointer = point.position;
                if matches!(gesture, Gesture::DragEnd { .. }) {
                    self.pull = None;
                }
                MenuOutcome::Open
            }
            Gesture::Cancel => MenuOutcome::Dismissed,
            _ => MenuOutcome::Open,
        }
    }

    /// Draws the list: a header in the accent colour, and for each row its
    /// dot or icon, its label and its detail, the one under the pointer lit
    /// as a wedge is.
    fn draw_list(&self, list: &mut DrawList, layer: u32) {
        const INK: ovrig_types::Rgba = ovrig_types::Rgba::new(0.08, 0.09, 0.1, 1.0);
        const BACK: ovrig_types::Rgba = ovrig_types::Rgba::new(0.1, 0.11, 0.13, 0.94);
        const DIM: ovrig_types::Rgba = ovrig_types::Rgba::new(0.6, 0.61, 0.65, 1.0);
        const ON: ovrig_types::Rgba = ovrig_types::Rgba::new(0.35, 0.75, 0.45, 1.0);
        let Some((rect, shown)) = self.list_rect() else {
            return;
        };
        let top = self.list_top();
        let hot = self.highlighted_row();
        let lines = self.lines();
        // A list of rows is read, not looked through: frosted and darker
        // than the wheel.
        let pane = ovrig_types::draw::Glass {
            tint: ovrig_types::Rgba::new(0.05, 0.06, 0.08, 0.55),
            bevel: 16.0,
            depth: 12.0,
            frost: 1.0,
            ..theme::GLASS
        };
        list.glass_rect(rect, 12.0, &pane, layer);
        let inner = LIST_WIDTH - 2.0 * LIST_PAD;
        let cells =
            lines[top..top + shown]
                .iter()
                .enumerate()
                .flat_map(|(line, &(first, second))| {
                    let y = rect.min.y + LIST_PAD + line as f32 * LIST_ROW;
                    let x = rect.min.x + LIST_PAD;
                    let cell = |x: f32, width: f32| Rect::from_xywh(x, y, width, LIST_ROW);
                    match second {
                        Some(second) => vec![
                            (line, first, cell(x, inner * 0.5)),
                            (line, second, cell(x + inner * 0.5, inner * 0.5)),
                        ],
                        None => vec![(line, first, cell(x, inner))],
                    }
                });
        for (line, index, at) in cells {
            let row = &self.rows[index];
            let mid = at.min.y + LIST_ROW * 0.5;
            if row.header {
                if line > 0 {
                    let rule =
                        Rect::from_xywh(at.min.x + 6.0, at.min.y + 1.0, at.width() - 12.0, 1.0);
                    list.rect(rule, 0.0, theme::LINE, theme::NONE, layer + 1);
                }
                let label = font::fit(&row.label, at.width() - 20.0, 12.0);
                let origin = Vec2::new(at.min.x + 10.0, mid - 7.0);
                list.text(origin, 12.0, theme::ACTIVE, &label, layer + 2);
                continue;
            }
            let lit = hot.filter(|(i, _)| *i == index);
            match lit {
                // On the dot only the dot's own target lights, so it reads
                // as the other thing a tap can do.
                Some((_, true)) => {
                    let cell = Rect::from_xywh(at.min.x, at.min.y + 1.0, LIST_DOT, LIST_ROW - 2.0);
                    list.rect(cell, 5.0, theme::ACTIVE, theme::NONE, layer + 1);
                }
                Some((_, false)) => {
                    let cell =
                        Rect::from_xywh(at.min.x, at.min.y + 1.0, at.width(), LIST_ROW - 2.0);
                    list.rect(cell, 5.0, theme::ACTIVE, theme::NONE, layer + 1);
                }
                None => {}
            }
            let ink = |over: bool, plain: ovrig_types::Rgba| if over { INK } else { plain };
            let whole = matches!(lit, Some((_, false)));
            let indent = if row.sub { LIST_SUB } else { 0.0 };
            if row.sub {
                // A rail down the left ties the sub-rows to their row.
                let rail =
                    Rect::from_xywh(at.min.x + LIST_DOT * 0.5 - 0.5, at.min.y, 1.0, LIST_ROW);
                list.rect(rail, 0.0, theme::LINE, theme::NONE, layer + 1);
            }
            let marker = Vec2::new(at.min.x + indent + LIST_DOT * 0.5, mid);
            match row.state {
                Some(true) => list.disc(marker, 6.0, ink(lit.is_some(), ON), layer + 2),
                Some(false) => list.arc(
                    marker,
                    4.5,
                    6.0,
                    0.0,
                    TAU,
                    ink(lit.is_some(), DIM),
                    layer + 2,
                ),
                None => row
                    .icon
                    .draw(list, marker, 14.0, ink(whole, theme::TEXT), layer + 2),
            }
            let detail = font::fit(&row.detail, at.width() * 0.4, 12.0);
            let detail_width = font::width(&detail, 12.0);
            let mut right = at.max.x - 12.0;
            if let Some(open) = row.open {
                // An arrow: down when the sub-rows show, sideways when not.
                let c = Vec2::new(right - 4.0, mid);
                let mark = if open {
                    [
                        Vec2::new(c.x - 4.0, c.y - 2.0),
                        Vec2::new(c.x, c.y + 2.5),
                        Vec2::new(c.x + 4.0, c.y - 2.0),
                    ]
                } else {
                    [
                        Vec2::new(c.x - 2.0, c.y - 4.0),
                        Vec2::new(c.x + 2.5, c.y),
                        Vec2::new(c.x - 2.0, c.y + 4.0),
                    ]
                };
                list.polyline(&mark, 1.6, ink(whole, DIM), layer + 2);
                right -= 14.0;
            }
            if !detail.is_empty() {
                let origin = Vec2::new(right - detail_width, mid - 7.0);
                list.text(origin, 12.0, ink(whole, DIM), &detail, layer + 2);
            }
            let left = at.min.x + indent + LIST_DOT + 2.0;
            let room = right - detail_width - 10.0 - left;
            let label = font::fit(&row.label, room, 13.0);
            let colour = match row.state {
                Some(false) => DIM,
                _ => theme::TEXT,
            };
            let origin = Vec2::new(left, mid - 8.0);
            list.text(origin, 13.0, ink(whole, colour), &label, layer + 2);
        }
        if shown < lines.len() {
            // Where the lines shown sit in the whole list, and an arrow at
            // each end that has more.
            let track = Rect::from_xywh(
                rect.max.x - 6.0,
                rect.min.y + LIST_PAD + 4.0,
                3.0,
                rect.height() - 2.0 * LIST_PAD - 8.0,
            );
            let per_row = track.height() / lines.len() as f32;
            let thumb = Rect::from_xywh(
                track.min.x,
                track.min.y + per_row * top as f32,
                track.width(),
                per_row * shown as f32,
            );
            list.rect(track, 1.5, theme::LINE, theme::NONE, layer + 2);
            list.rect(thumb, 1.5, DIM, theme::NONE, layer + 3);
            let x = rect.min.x + LIST_WIDTH * 0.5;
            let mut arrow = |y: f32, tip: f32| {
                let plate = Rect::from_xywh(x - 16.0, y - 7.0, 32.0, 14.0);
                list.rect(plate, 7.0, BACK, theme::LINE, layer + 3);
                let mark = [
                    Vec2::new(x - 6.0, y - tip),
                    Vec2::new(x, y + tip),
                    Vec2::new(x + 6.0, y - tip),
                ];
                list.polyline(&mark, 1.8, theme::ACTIVE, layer + 4);
            };
            if top > 0 {
                arrow(rect.min.y, -2.5);
            }
            if top + shown < lines.len() {
                arrow(rect.max.y, 2.5);
            }
        }
    }

    /// A label at `reach` from the centre towards `cos`, and where it
    /// starts: inside the pane, and shortened where even that has no room
    /// for all of it.
    fn label_at(&self, cos: f32, reach: f32, label: &str) -> (String, f32) {
        let start =
            |label: &str| self.center.x + label_start(cos, reach, font::width(label, LABEL_SIZE));
        let Some(pane) = self.bounds else {
            return (label.to_string(), start(label));
        };
        let edge = LABEL_PAD + LABEL_EDGE;
        let (lo, hi) = (pane.min.x + edge, pane.max.x - edge);
        let anchor = self.center.x + cos * reach;
        let room = if cos > 0.3 {
            hi - anchor
        } else if cos < -0.3 {
            anchor - lo
        } else {
            hi - lo
        };
        // The wheel is placed to leave a label just the room it needs, so
        // what rounding takes from that must not cut it.
        let label = font::fit(label, room.max(0.0) + 0.5, LABEL_SIZE);
        let most = (hi - font::width(&label, LABEL_SIZE)).max(lo);
        let x = start(&label).clamp(lo, most);
        (label, x)
    }

    /// The top of a line of text `size` high, moved from `y` into the pane.
    fn inside(&self, y: f32, size: f32) -> f32 {
        match self.bounds {
            Some(pane) => y
                .min(pane.max.y - size - 2.0 * LABEL_EDGE)
                .max(pane.min.y + 2.0 * LABEL_EDGE),
            None => y,
        }
    }

    /// Draws the rings: a wedge and an icon for each item, the outermost
    /// ring's labels outside the wheel on their sides, and what the menu is
    /// about above it. A ring with another round it keeps its icons and
    /// marks the wedge that ring came from.
    pub fn draw(&self, list: &mut DrawList, layer: u32) {
        /// A wedge: a breath of light, so the glass shows each one.
        const WEDGE: ovrig_types::Rgba = ovrig_types::Rgba::new(1.0, 1.0, 1.0, 0.035);
        /// The hairlines round a wedge.
        const EDGE: ovrig_types::Rgba = ovrig_types::Rgba::new(1.0, 1.0, 1.0, 0.1);
        if self.root.is_empty() {
            return;
        }
        let hot = self.hot();
        let last = self.path.len();
        // The wheel is one lens, and each ring round it another.
        list.glass_disc(self.center, self.span(0).1, &theme::GLASS, layer);
        for level in 1..=last {
            let (lo, outer) = self.span(level);
            let inner = lo + RING_GAP;
            list.glass_arc(self.center, inner, outer, 0.0, TAU, &theme::GLASS, layer);
        }
        list.glass_disc(self.center, self.dead_zone, &theme::GLASS_HUB, layer);
        if self.path.is_empty() && self.page(0) == 0 {
            list.disc(self.center, 3.0, theme::LINE, layer + 1);
        } else {
            // A way back, on the hub once a ring is open or a page turned.
            let c = self.center;
            let back = [
                Vec2::new(c.x + 3.0, c.y - 6.0),
                Vec2::new(c.x - 4.0, c.y),
                Vec2::new(c.x + 3.0, c.y + 6.0),
            ];
            list.polyline(&back, 1.8, theme::TEXT, layer + 1);
        }
        for level in 0..=last {
            let items = self.ring_at(level);
            if items.is_empty() {
                continue;
            }
            let wedge = TAU / items.len() as f32;
            // A sliver between wedges, none when there is only one.
            let gap = if items.len() > 1 {
                0.025 * self.span(0).1 / self.span(level).1
            } else {
                0.0
            };
            let (lo, outer) = self.span(level);
            let inner = lo + if level == 0 { 5.0 } else { RING_GAP };
            let icon_at = (inner + outer) * 0.5 + if level == 0 { 6.0 } else { 0.0 };
            let most = if level == 0 { 26.0 } else { 22.0 };
            let icon_size = (wedge * icon_at * 0.5).clamp(14.0, most);
            for (index, item) in items.iter().enumerate() {
                let mid = index as f32 * wedge - PI * 0.5;
                let lit = hot == Some((level, index));
                let open = item.item.is_some() && self.path.get(level).copied() == item.item;
                let (a0, a1) = (mid - wedge * 0.5 + gap, mid + wedge * 0.5 - gap);
                list.arc(self.center, inner, outer, a0, a1, WEDGE, layer);
                if let Some(arc) = list.prims.last_mut() {
                    arc.stroke = EDGE;
                }
                if item.blank {
                    continue;
                }
                if lit || open {
                    // A lozenge of brighter glass, inset from the wedge.
                    let glass = if lit {
                        &theme::GLASS_LIT
                    } else {
                        &theme::GLASS_TRAIL
                    };
                    let inset = 3.0 / outer.max(1.0);
                    let (g0, g1) = (a0 + inset, a1 - inset);
                    list.glass_arc(self.center, inner + 2.0, outer - 2.0, g0, g1, glass, layer);
                }
                if (item.opens || item.item.is_none()) && level == last {
                    // A rim marks a wedge with a ring behind it.
                    let rim = if lit { theme::ACTIVE } else { theme::LINE };
                    list.arc(self.center, outer + 3.0, outer + 6.0, a0, a1, rim, layer);
                }
                let (cos, sin) = (mid.cos(), mid.sin());
                let at = Vec2::new(self.center.x + cos * icon_at, self.center.y + sin * icon_at);
                let shade = Vec2::new(at.x + 1.0, at.y + 1.5);
                item.icon
                    .draw(list, shade, icon_size, theme::HALO, layer + 1);
                item.icon.draw(list, at, icon_size, theme::TEXT, layer + 1);
                if level < last {
                    continue;
                }
                // The label sits outside the wheel, growing away from it as
                // far as the pane goes.
                let size = LABEL_SIZE;
                let reach = outer + LABEL_GAP;
                let (label, x) = self.label_at(cos, reach, &item.label);
                let width = font::width(&label, size);
                let y = self.inside(
                    self.center.y + sin * reach - size * 0.5 + sin * size * 0.6,
                    size,
                );
                let colour = if lit { theme::ACTIVE } else { theme::TEXT };
                let plate =
                    Rect::from_xywh(x - LABEL_PAD, y - 3.0, width + 2.0 * LABEL_PAD, size + 7.0);
                list.glass_rect(plate, plate.height() * 0.5, &theme::GLASS_PILL, layer);
                list.text(
                    Vec2::new(x + 1.0, y + 1.0),
                    size,
                    theme::HALO,
                    &label,
                    layer + 1,
                );
                list.text(Vec2::new(x, y), size, colour, &label, layer + 1);
            }
        }
        // Over the wheel: the wedge of an inner ring under the pointer, whose
        // own label gave way to the ring round it; else the wedge the
        // outermost ring came from; else what the menu is about.
        let named = |level: usize, item: usize| self.items_at(level)[item].label.clone();
        let heading = match hot.filter(|(level, _)| *level < last) {
            Some((level, index)) => self.ring_at(level)[index].label.to_string(),
            None => match self.path.last() {
                Some(item) => named(last - 1, *item),
                None => self.title.clone(),
            },
        };
        if !heading.is_empty() {
            let size = LABEL_SIZE;
            // Clear of the top wedge's own label.
            let lift = 58.0;
            let (heading, x) = self.label_at(0.0, 0.0, &heading);
            let width = font::width(&heading, size);
            let at = Vec2::new(x, self.inside(self.center.y - self.rim() - lift, size));
            let plate = Rect::from_xywh(at.x - 9.0, at.y - 3.0, width + 18.0, size + 7.0);
            list.glass_rect(plate, plate.height() * 0.5, &theme::GLASS_PILL, layer);
            let shade = Vec2::new(at.x + 1.0, at.y + 1.0);
            list.text(shade, size, theme::HALO, &heading, layer + 1);
            list.text(at, size, theme::ACTIVE, &heading, layer + 1);
        }
        if !self.pinned {
            list.polyline(&[self.center, self.pointer], 1.5, theme::ACTIVE, layer + 1);
        }
        self.draw_list(list, layer);
    }
}

/// What of the list a point is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ListHit {
    /// A row that can be chosen.
    Row(usize),
    /// A row's on/off dot.
    Dot(usize),
    /// A header or the panel's edge: nothing to choose.
    Panel,
}

/// Where a HUD sits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Anchor {
    /// Beside a point in the viewport (a control, a prim's screen position).
    Beside(Vec2),
    /// In a viewport corner: 0 top-left, 1 top-right, 2 bottom-right, 3 bottom-left.
    Corner(u8),
    /// A notch hanging from the window's strip over the viewport's top
    /// right corner, in the strip's colour: square against the window's
    /// side, its other lower corner round and that side curving back up
    /// into the strip, as the tabs the strip hangs over the viewport.
    Notch,
}

/// A small contextual panel: rows of label and value, drawn beside what it
/// is about. The avar HUD, the space chip and the layer badge are HUDs.
#[derive(Clone, Debug, PartialEq)]
pub struct Hud {
    /// Title row.
    pub title: String,
    /// Label and value rows.
    pub rows: Vec<(String, String)>,
    /// Placement.
    pub anchor: Anchor,
}

impl Hud {
    const ROW: f32 = 18.0;
    const WIDTH: f32 = 200.0;

    /// Where the HUD lands in a viewport of the given size, kept on screen.
    pub fn rect(&self, viewport: Rect) -> Rect {
        let h = Self::ROW * (self.rows.len() as f32 + 1.0) + 8.0;
        let (x, y) = match self.anchor {
            Anchor::Beside(p) => (p.x + 16.0, p.y - h * 0.5),
            Anchor::Corner(0) => (viewport.min.x + 8.0, viewport.min.y + 8.0),
            Anchor::Corner(1) => (viewport.max.x - Self::WIDTH - 8.0, viewport.min.y + 8.0),
            Anchor::Corner(2) => (viewport.max.x - Self::WIDTH - 8.0, viewport.max.y - h - 8.0),
            Anchor::Corner(_) => (viewport.min.x + 8.0, viewport.max.y - h - 8.0),
            Anchor::Notch => (viewport.max.x - Self::WIDTH, viewport.min.y),
        };
        let x = x.max(viewport.min.x).min(viewport.max.x - Self::WIDTH);
        let y = y.max(viewport.min.y).min(viewport.max.y - h);
        Rect::from_xywh(x, y, Self::WIDTH, h)
    }

    /// Draws the HUD.
    pub fn draw(&self, list: &mut DrawList, viewport: Rect, layer: u32) {
        let rect = self.rect(viewport);
        if self.anchor == Anchor::Notch {
            list.polygon(&notch(rect), grip::colour(grip::BACK), theme::NONE, layer);
        } else {
            list.rect(rect, 6.0, theme::PANEL, theme::LINE, layer);
        }
        let x = rect.min.x + 8.0;
        let mut y = rect.min.y + 4.0;
        // Each text is cut to its column, so a long layer or control name
        // stays inside the card.
        let split = Self::WIDTH * 0.45;
        let title = font::fit(&self.title, Self::WIDTH - 16.0, 13.0);
        list.text(Vec2::new(x, y), 13.0, theme::ACTIVE, &title, layer + 1);
        for (label, value) in &self.rows {
            y += Self::ROW;
            let label = font::fit(label, split - 6.0, 12.0);
            let value = font::fit(value, Self::WIDTH - split - 16.0, 12.0);
            list.text(Vec2::new(x, y), 12.0, theme::TEXT, &label, layer + 1);
            list.text(
                Vec2::new(x + split, y),
                12.0,
                theme::TEXT,
                &value,
                layer + 1,
            );
        }
    }
}

/// The outline of a notch over `rect`: hanging from its top edge, square
/// at the right, round at the lower left, and curving at the top left back
/// into what it hangs from.
fn notch(rect: Rect) -> Vec<Vec2> {
    const CORNER: f32 = 8.0;
    const FILLET: f32 = 5.0;
    const STEPS: usize = 6;
    let arc = |centre: Vec2, radius: f32, from: f32, to: f32| {
        (0..=STEPS).map(move |i| {
            let a = from + (to - from) * i as f32 / STEPS as f32;
            Vec2::new(centre.x + radius * a.cos(), centre.y + radius * a.sin())
        })
    };
    let (left, top, right, bottom) = (rect.min.x, rect.min.y, rect.max.x, rect.max.y);
    let mut outline = vec![
        Vec2::new(right, top - 1.0),
        Vec2::new(left - FILLET, top - 1.0),
    ];
    // Down from the strip into the left side, then round the lower left.
    outline.extend(arc(
        Vec2::new(left - FILLET, top + FILLET),
        FILLET,
        -PI / 2.0,
        0.0,
    ));
    outline.extend(arc(
        Vec2::new(left + CORNER, bottom - CORNER),
        CORNER,
        PI,
        PI / 2.0,
    ));
    outline.push(Vec2::new(right, bottom));
    outline
}

/// Draw layers, low to high.
pub mod layers {
    /// Gizmos and in-scene handles.
    pub const HANDLES: u32 = 10;
    /// HUDs.
    pub const HUD: u32 = 20;
    /// Full-viewport editors.
    pub const EDITOR: u32 = 30;
    /// Marking menus, always on top.
    pub const MENU: u32 = 40;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn menu() -> MarkingMenu {
        MarkingMenu::open(
            vec![
                MenuItem::new("key", "Key"),
                MenuItem::submenu(
                    "space",
                    "Space",
                    vec![
                        MenuItem::new("space.world", "World"),
                        MenuItem::new("space.parent", "Parent"),
                    ],
                ),
                MenuItem::new("select", "Select"),
                MenuItem::new("frame", "Frame"),
            ],
            Vec2::new(200.0, 200.0),
        )
    }

    #[test]
    fn the_wheel_stays_in_the_pane_and_waits_for_the_pointer() {
        let pane = Rect::from_xywh(0.0, 0.0, 1000.0, 700.0);
        let mut m = menu();
        m.center = Vec2::new(4.0, 4.0);
        m.pointer = m.center;
        m.bounds = Some(pane);
        m.fit();
        let at = m.center;
        assert!(at.x - m.radius >= SIDE_ROOM && at.y - m.radius >= TITLE_ROOM);
        // Still by the corner: on the hub, whatever lies that way.
        m.handle(&Gesture::MenuTrack {
            position: Vec2::new(10.0, 14.0),
        });
        assert_eq!(m.highlighted(), None);
        assert_eq!(m.rings(), 1);
        // Let go there and it stays open.
        let mut left = m.clone();
        let release = Gesture::MenuRelease {
            position: Vec2::new(10.0, 14.0),
        };
        assert_eq!(left.handle(&release), MenuOutcome::Open);
        assert!(left.pinned());
        // Dragged down from where it was pressed, the wedge below is lit.
        m.handle(&Gesture::MenuTrack {
            position: Vec2::new(4.0, 64.0),
        });
        assert_eq!(m.highlighted(), Some(2));
        // A ring opened by an edge moves the wheel to fit it.
        let mut m = menu();
        m.center = Vec2::new(990.0, 350.0);
        m.pointer = m.center;
        m.bounds = Some(pane);
        m.fit();
        m.pinned = true;
        let space = m.target("wedge:space").unwrap();
        let tap = Gesture::Tap {
            device: ovrig_types::PointerDevice::Mouse,
            position: space,
            modifiers: Default::default(),
        };
        assert_eq!(m.handle(&tap), MenuOutcome::Open);
        assert_eq!(m.rings(), 2);
        assert!(m.center.x + m.rim() + SIDE_ROOM <= pane.max.x);
    }

    #[test]
    fn letting_go_on_a_wedge_with_a_ring_opens_it() {
        let mut m = menu();
        let space = m.target("wedge:space").unwrap();
        m.handle(&Gesture::MenuTrack { position: space });
        assert_eq!(m.rings(), 1);
        let up = Gesture::MenuRelease { position: space };
        assert_eq!(m.handle(&up), MenuOutcome::Open);
        assert!(m.pinned() && m.rings() == 2);
    }

    #[test]
    fn wedges_go_clockwise_from_the_top() {
        let mut m = menu();
        m.handle(&Gesture::MenuTrack {
            position: Vec2::new(200.0, 150.0),
        });
        assert_eq!(m.highlighted(), Some(0));
        m.handle(&Gesture::MenuTrack {
            position: Vec2::new(250.0, 200.0),
        });
        assert_eq!(m.highlighted(), Some(1));
        m.handle(&Gesture::MenuTrack {
            position: Vec2::new(200.0, 250.0),
        });
        assert_eq!(m.highlighted(), Some(2));
        m.handle(&Gesture::MenuTrack {
            position: Vec2::new(205.0, 205.0),
        });
        assert_eq!(m.highlighted(), None);
    }

    #[test]
    fn release_picks_and_dead_zone_dismisses() {
        let mut m = menu();
        assert_eq!(
            m.handle(&Gesture::MenuRelease {
                position: Vec2::new(200.0, 140.0)
            }),
            MenuOutcome::Chosen("key".into())
        );
    }

    fn tap(m: &mut MarkingMenu, x: f32, y: f32) -> MenuOutcome {
        m.handle(&Gesture::Tap {
            device: ovrig_types::PointerDevice::Pen,
            position: Vec2::new(x, y),
            modifiers: Default::default(),
        })
    }

    #[test]
    fn letting_go_on_the_hub_pins_the_menu_for_taps() {
        let mut m = menu();
        let hub = Gesture::MenuRelease {
            position: Vec2::new(201.0, 201.0),
        };
        assert_eq!(m.handle(&hub), MenuOutcome::Open);
        assert!(m.pinned());
        // Hovering highlights; a tap on a wedge with a ring opens it in place.
        m.handle(&Gesture::Hover {
            device: ovrig_types::PointerDevice::Pen,
            position: Vec2::new(250.0, 200.0),
        });
        assert_eq!(m.highlighted(), Some(1));
        assert_eq!(tap(&mut m, 250.0, 200.0), MenuOutcome::Open);
        // Its items are a second ring round the first, which is still there.
        assert_eq!(m.rings(), 2);
        assert_eq!(
            tap(&mut m, 200.0, 60.0),
            MenuOutcome::Chosen("space.world".into())
        );
        // A tap on the hub goes back a ring, then closes.
        let mut m = menu();
        m.handle(&hub);
        tap(&mut m, 250.0, 200.0);
        assert_eq!(tap(&mut m, 200.0, 200.0), MenuOutcome::Open);
        assert_eq!(m.rings(), 1);
        assert_eq!(tap(&mut m, 200.0, 150.0), MenuOutcome::Chosen("key".into()));
        let mut m = menu();
        m.handle(&hub);
        assert_eq!(tap(&mut m, 200.0, 200.0), MenuOutcome::Dismissed);
        let mut m = menu();
        m.handle(&hub);
        assert_eq!(
            tap(&mut m, 600.0, 200.0),
            MenuOutcome::Dismissed,
            "a tap far outside closes"
        );
    }

    fn long(count: usize) -> MarkingMenu {
        let items: Vec<MenuItem> = (0..count)
            .map(|i| MenuItem::new(&format!("tool.{i}"), &format!("Tool {i}")))
            .collect();
        MarkingMenu::open(items, Vec2::new(200.0, 200.0))
    }

    #[test]
    fn more_turns_the_page_of_a_long_ring_in_place() {
        let mut m = long(46);
        pin(&mut m);
        let more = m.target("wedge:more").unwrap();
        let mut seen = std::collections::BTreeSet::new();
        let mut labels = Vec::new();
        for _ in 0..7 {
            assert_eq!(m.rings(), 1, "no page is a ring of its own");
            assert_eq!(m.ring().len(), MAX_WEDGES, "every page has as many");
            seen.extend(m.wedges().iter().map(|id| id.to_string()));
            labels.push(m.ring()[PAGE].label.to_string());
            // The same tap again and again: More is where it was.
            assert_eq!(m.target("wedge:more").unwrap(), more);
            assert_eq!(tap(&mut m, more.x, more.y), MenuOutcome::Open);
        }
        assert_eq!(seen.len(), 47, "every item and More");
        assert_eq!(
            (labels[0].as_str(), labels[6].as_str()),
            ("More 1/7", "More 7/7")
        );
        assert_eq!(m.page(0), 0, "after the last page comes the first");
        // The last page's empty places are nothing to light or to choose.
        m.pages[0] = 6;
        assert_eq!(
            m.wedges(),
            ["tool.42", "tool.43", "tool.44", "tool.45", "more"]
        );
        assert_eq!(tap(&mut m, 140.0, 200.0), MenuOutcome::Open);
        assert_eq!((m.page(0), m.highlighted()), (6, None));
        m.pages[0] = 0;
        // The hub goes back a page, and from the first one closes.
        tap(&mut m, more.x, more.y);
        tap(&mut m, more.x, more.y);
        let third = m.target("wedge:tool.14").unwrap();
        assert_eq!(tap(&mut m, 200.0, 200.0), MenuOutcome::Open);
        assert_eq!(m.page(0), 1);
        tap(&mut m, more.x, more.y);
        assert_eq!(
            tap(&mut m, third.x, third.y),
            MenuOutcome::Chosen("tool.14".into())
        );
        assert_eq!(long(8).wedges().len(), 8, "eight fit on one page");
        assert!(!long(8).wedges().contains(&"more"));
    }

    #[test]
    fn a_held_pointer_turns_one_page_each_time_it_goes_out_through_more() {
        let mut m = long(20);
        let more = m.target("wedge:more").unwrap();
        let out = Vec2::new(
            200.0 + (more.x - 200.0) * 2.5,
            200.0 + (more.y - 200.0) * 2.5,
        );
        let track = |m: &mut MarkingMenu, position: Vec2| {
            m.handle(&Gesture::MenuTrack { position });
        };
        track(&mut m, more);
        assert_eq!(m.page(0), 0);
        track(&mut m, out);
        track(&mut m, Vec2::new(out.x - 3.0, out.y));
        assert_eq!(m.page(0), 1, "past the ring it turns once");
        track(&mut m, more);
        track(&mut m, out);
        assert_eq!(m.page(0), 2);
        // Let go on the wheel, More turns the page and waits for a tap.
        let mut m = long(20);
        track(&mut m, more);
        let up = Gesture::MenuRelease { position: more };
        assert_eq!(m.handle(&up), MenuOutcome::Open);
        assert!(m.pinned() && m.page(0) == 1);
    }

    #[test]
    fn a_pointer_that_has_not_moved_chooses_nothing_wherever_it_is_pressed() {
        let pane = Rect::from_xywh(0.0, 0.0, 900.0, 560.0);
        for x in (0..=900).step_by(20) {
            for y in (0..=560).step_by(20) {
                let press = Vec2::new(x as f32, y as f32);
                let open = || {
                    let mut m = menu();
                    m.center = press;
                    m.pointer = press;
                    m.bounds = Some(pane);
                    m.fit();
                    m
                };
                let mut m = open();
                m.handle(&Gesture::MenuTrack { position: press });
                assert_eq!(m.highlighted(), None);
                let up = Gesture::MenuRelease { position: press };
                assert_eq!(m.handle(&up), MenuOutcome::Open);
                assert!(m.pinned());
                m.handle(&Gesture::Hover {
                    device: ovrig_types::PointerDevice::Mouse,
                    position: Vec2::new(press.x + 1.0, press.y),
                });
                assert_eq!(m.highlighted(), None);
                // A tap there only lights what the wheel put under it.
                if press.distance(m.center) > m.dead_zone {
                    assert_eq!(tap(&mut m, press.x, press.y), MenuOutcome::Open);
                }
                // A flick chooses by its direction from the press.
                let mut m = open();
                let down = Vec2::new(press.x + 5.0, press.y + 70.0);
                m.handle(&Gesture::MenuTrack { position: down });
                assert_eq!(
                    m.handle(&Gesture::MenuRelease { position: down }),
                    MenuOutcome::Chosen("select".into())
                );
                // So does one on through the ring that opens.
                let mut m = open();
                let right = Vec2::new(press.x + 125.0, press.y);
                m.handle(&Gesture::MenuTrack { position: right });
                assert_eq!(m.rings(), 2);
                let up = Vec2::new(press.x + 10.0, press.y - 150.0);
                assert_eq!(
                    m.handle(&Gesture::MenuRelease { position: up }),
                    MenuOutcome::Chosen("space.world".into())
                );
            }
        }
    }

    #[test]
    fn a_ring_that_moves_the_wheel_waits_for_the_pointer_to_move() {
        let mut m = menu();
        m.center = Vec2::new(690.0, 300.0);
        m.pointer = m.center;
        m.bounds = Some(Rect::from_xywh(0.0, 0.0, 900.0, 560.0));
        m.fit();
        pin_at(&mut m, 690.0, 300.0);
        let space = m.target("wedge:space").unwrap();
        assert_eq!(tap(&mut m, space.x, space.y), MenuOutcome::Open);
        assert!(m.rings() == 2 && m.center.x < 690.0);
        m.handle(&Gesture::Hover {
            device: ovrig_types::PointerDevice::Mouse,
            position: space,
        });
        assert_eq!(m.hot(), None, "the second press of a double click is idle");
        m.handle(&Gesture::Hover {
            device: ovrig_types::PointerDevice::Mouse,
            position: Vec2::new(space.x + 8.0, space.y),
        });
        assert!(m.hot().is_some());
    }

    #[test]
    fn a_wheel_moved_from_the_side_leaves_its_labels_whole() {
        let pane = Rect::from_xywh(0.3, 27.0, 1599.7, 780.0);
        for n in 1..40 {
            let long = "Replace with Wave"[..1 + n % 17].to_string() + &"i".repeat(n / 17);
            let items: Vec<MenuItem> = (0..8)
                .map(|i| MenuItem::new(&i.to_string(), &long))
                .collect();
            for x in [3.0 + n as f32 * 0.37, 1598.0 - n as f32 * 0.37] {
                let mut m = MarkingMenu::open(items.clone(), Vec2::new(x, 300.0));
                m.bounds = Some(pane);
                m.fit();
                for cos in [-1.0, 0.0, 1.0] {
                    let (label, _) = m.label_at(cos, m.rim() + LABEL_GAP, &long);
                    assert_eq!(label, long, "pressed at {x}, towards {cos}");
                }
            }
        }
    }

    #[test]
    fn three_rings_and_their_labels_fit_a_small_pane() {
        let leaf = |i: usize| MenuItem::new(&format!("l{i}"), &format!("A rather long name {i}"));
        let third = MenuItem::submenu("third", "Third", (0..12).map(leaf).collect());
        let mut second: Vec<MenuItem> = (0..5).map(leaf).collect();
        second.insert(2, third);
        let items = vec![
            MenuItem::new("a", "A"),
            MenuItem::submenu("second", "Second", second),
            MenuItem::new("b", "B"),
        ];
        let pane = Rect::from_xywh(0.0, 40.0, 900.0, 420.0);
        for press in [
            Vec2::new(2.0, 42.0),
            Vec2::new(898.0, 458.0),
            Vec2::new(450.0, 250.0),
        ] {
            let mut m = MarkingMenu::open(items.clone(), press);
            m.title = "A control with a name".into();
            m.bounds = Some(pane);
            m.fit();
            pin_at(&mut m, press.x, press.y);
            for wedge in ["", "wedge:second", "wedge:third"] {
                if !wedge.is_empty() {
                    let at = m.target(wedge).unwrap();
                    m.still = None;
                    assert_eq!(tap(&mut m, at.x, at.y), MenuOutcome::Open);
                }
                let mut list = DrawList::default();
                m.draw(&mut list, 30);
                for prim in list.prims.iter().filter(|p| p.kind == PrimKind::GlassRect) {
                    let [x, y, w, h] = prim.bounds;
                    let rect = Rect::from_xywh(x, y, w, h);
                    assert!(
                        rect.min.x >= pane.min.x
                            && rect.max.x <= pane.max.x
                            && rect.min.y >= pane.min.y
                            && rect.max.y <= pane.max.y,
                        "{wedge}: {rect:?}"
                    );
                }
                assert!(m.center.x - m.rim() >= pane.min.x && m.center.x + m.rim() <= pane.max.x);
                assert!(m.center.y - m.rim() >= pane.min.y && m.center.y + m.rim() <= pane.max.y);
                assert!(
                    !list.text.contains('\u{2026}'),
                    "there is room for every label whole"
                );
            }
        }
        // A name wider than the pane leaves room for is cut, and says so.
        let mut m = MarkingMenu::open(
            vec![
                MenuItem::new("a", "A"),
                MenuItem::new("n", &"name ".repeat(40)),
            ],
            Vec2::new(450.0, 250.0),
        );
        m.bounds = Some(pane);
        m.fit();
        let mut list = DrawList::default();
        m.draw(&mut list, 30);
        assert!(list.text.contains('\u{2026}'));
    }

    #[test]
    fn the_wheel_draws_an_icon_and_a_label_for_every_wedge() {
        let mut m = menu();
        m.title = "L_ArmIK".into();
        let mut list = DrawList::default();
        m.draw(&mut list, 30);
        for label in ["Key", "Space", "Select", "Frame", "L_ArmIK"] {
            assert!(list.text.contains(label), "{label} is drawn");
        }
        let wedges = list
            .prims
            .iter()
            .filter(|p| p.kind == PrimKind::Arc)
            .count();
        assert_eq!(wedges, 5, "four wedges and the rim of the one with a ring");
        assert_eq!(MenuItem::new("gizmo.rotate", "Rotate").icon, Icon::Rotate);
        assert_eq!(
            MenuItem::new("x", "X").with_icon(Icon::Lock).icon,
            Icon::Lock
        );
    }

    #[test]
    fn the_wheel_is_glass_and_the_wedge_under_the_pointer_a_lozenge_of_it() {
        let mut m = menu();
        pin(&mut m);
        let panes =
            |list: &DrawList, kind: PrimKind| list.prims.iter().filter(|p| p.kind == kind).count();
        let mut list = DrawList::default();
        m.draw(&mut list, 30);
        assert!(list.has_glass());
        // The wheel and the hub, and a plate under each label and the title.
        assert_eq!(panes(&list, PrimKind::GlassArc), 0);
        assert!(panes(&list, PrimKind::GlassRect) >= 2 + 4);
        let key = m.target("wedge:key").unwrap();
        m.handle(&Gesture::Hover {
            device: ovrig_types::PointerDevice::Pen,
            position: key,
        });
        let mut list = DrawList::default();
        m.draw(&mut list, 30);
        assert_eq!(panes(&list, PrimKind::GlassArc), 1, "the lit wedge");
    }

    #[test]
    fn flicking_through_a_submenu_chains() {
        let mut m = menu();
        // Flick right past the outer radius onto "Space", then up onto "World".
        m.handle(&Gesture::MenuTrack {
            position: Vec2::new(330.0, 200.0),
        });
        let outcome = m.handle(&Gesture::MenuRelease {
            position: Vec2::new(330.0, 150.0),
        });
        assert_eq!(outcome, MenuOutcome::Chosen("space.world".into()));
    }

    #[test]
    fn a_second_ring_opens_round_the_first_which_still_takes_the_pointer() {
        let mut m = menu();
        pin(&mut m);
        // "Space" is the wedge on the right; its two items open round it.
        assert_eq!(tap(&mut m, 250.0, 200.0), MenuOutcome::Open);
        assert_eq!(m.rings(), 2);
        let mut list = DrawList::default();
        m.draw(&mut list, 30);
        for label in ["World", "Parent", "Space"] {
            assert!(list.text.contains(label), "{label} is drawn");
        }
        assert!(
            !list.text.contains("Key"),
            "an inner ring keeps its icons only"
        );
        let arcs = |list: &DrawList| {
            list.prims
                .iter()
                .filter(|p| p.kind == PrimKind::Arc)
                .count()
        };
        assert_eq!(arcs(&list), 6, "four wedges and the two round them");
        // Where a script would tap for each ring's wedges.
        let world = m.target("wedge:space.world").unwrap();
        let far = world.distance(Vec2::new(200.0, 200.0));
        assert!(far > m.radius && far < m.radius + RING_BAND);
        let key = m.target("wedge:key").unwrap();
        assert!(key.distance(Vec2::new(200.0, 200.0)) < m.radius);
        // Over the first ring the pointer is on that ring, and its label
        // is shown over the wheel.
        m.handle(&Gesture::Hover {
            device: ovrig_types::PointerDevice::Pen,
            position: key,
        });
        assert_eq!(m.highlighted(), None);
        let mut list = DrawList::default();
        m.draw(&mut list, 30);
        assert!(list.text.contains("Key"));
        // A tap on the wedge whose ring is open closes that ring; a tap on
        // another wedge of the first ring picks it.
        assert_eq!(tap(&mut m, 250.0, 200.0), MenuOutcome::Open);
        assert_eq!(m.rings(), 1);
        tap(&mut m, 250.0, 200.0);
        assert_eq!(m.rings(), 2);
        assert_eq!(tap(&mut m, key.x, key.y), MenuOutcome::Chosen("key".into()));
        // Held, coming back onto another wedge of the first ring closes
        // the second, and going out through "Space" again opens it.
        let mut m = menu();
        let track = |m: &mut MarkingMenu, x: f32, y: f32| {
            m.handle(&Gesture::MenuTrack {
                position: Vec2::new(x, y),
            });
        };
        track(&mut m, 330.0, 190.0);
        assert_eq!((m.rings(), m.highlighted()), (2, Some(0)));
        track(&mut m, 260.0, 200.0);
        assert_eq!(m.rings(), 2, "still on Space");
        track(&mut m, 200.0, 260.0);
        assert_eq!(m.rings(), 1);
        assert_eq!(m.highlighted(), Some(2));
        track(&mut m, 330.0, 200.0);
        let down = Gesture::MenuRelease {
            position: Vec2::new(200.0, 340.0),
        };
        assert_eq!(m.handle(&down), MenuOutcome::Chosen("space.parent".into()));
    }

    #[test]
    fn a_ring_is_kept_when_its_wedge_moves_on_the_ring_before_it() {
        let items = |on: bool| {
            let trail = MenuItem::submenu(
                "trail",
                "Trail",
                vec![
                    MenuItem::new("trail.on", if on { "On" } else { "Off" }).staying(),
                    MenuItem::new("trail.whole", "Whole").staying(),
                ],
            );
            let other = MenuItem::submenu("other", "Other", vec![MenuItem::new("o", "O")]);
            let mut root = vec![MenuItem::new("key", "Key"), trail, other];
            if on {
                root.insert(0, MenuItem::new("knot", "Knot"));
            }
            root
        };
        let mut m = MarkingMenu::open(items(false), Vec2::new(200.0, 200.0));
        m.path = vec![1];
        m.pinned = true;
        m.relabel(items(true));
        assert_eq!(m.path, vec![2]);
        assert_eq!(m.ring()[0].label, "On");
        // Gone altogether, the menu falls back to the ring before.
        m.relabel(vec![MenuItem::new("key", "Key")]);
        assert!(m.path.is_empty());
    }

    #[test]
    fn a_setting_leaves_the_menu_open_and_takes_new_labels() {
        let items = |on: bool| {
            vec![
                MenuItem::new("key", "Key"),
                MenuItem::new("whole", if on { "Whole: on" } else { "Whole: off" }).staying(),
            ]
        };
        let mut m = MarkingMenu::open(items(false), Vec2::new(200.0, 200.0));
        // Two wedges: the second is straight down.
        let down = Vec2::new(200.0, 260.0);
        m.handle(&Gesture::MenuTrack { position: down });
        assert_eq!(
            m.handle(&Gesture::MenuRelease { position: down }),
            MenuOutcome::Applied("whole".into())
        );
        assert!(m.pinned());
        m.relabel(items(true));
        let mut list = DrawList::default();
        m.draw(&mut list, 0);
        assert!(list.text.contains("Whole: on"));
        // Still open: a tap on the other wedge chooses it and closes.
        let up = Gesture::Tap {
            device: ovrig_types::PointerDevice::Mouse,
            position: Vec2::new(200.0, 150.0),
            modifiers: Default::default(),
        };
        assert_eq!(m.handle(&up), MenuOutcome::Chosen("key".into()));
    }

    fn rows(count: usize) -> Vec<MenuRow> {
        let mut rows = vec![MenuRow::header("Operators on Body")];
        rows.extend((0..count).map(|i| {
            MenuRow::new(&format!("op.select.{i}"), &format!("op{i}"))
                .detail("Wire")
                .state(i % 2 == 0)
                .toggling(&format!("op.toggle.{i}"))
                .staying()
        }));
        rows.push(MenuRow::header("Tools"));
        rows.push(MenuRow::new("weights.paint", "Paint weights"));
        rows
    }

    fn listed(count: usize) -> MarkingMenu {
        let mut m = menu();
        m.set_rows(rows(count));
        m
    }

    /// The middle of list line `line`, `dx` from the panel's left edge.
    fn on_line(m: &MarkingMenu, line: usize, dx: f32) -> Vec2 {
        let (rect, _) = m.list_rect().unwrap();
        Vec2::new(
            rect.min.x + dx,
            rect.min.y + LIST_PAD + (line as f32 + 0.5) * LIST_ROW,
        )
    }

    fn pin(m: &mut MarkingMenu) {
        pin_at(m, 201.0, 201.0);
    }

    fn pin_at(m: &mut MarkingMenu, x: f32, y: f32) {
        m.handle(&Gesture::MenuRelease {
            position: Vec2::new(x, y),
        });
        assert!(m.pinned());
    }

    #[test]
    fn the_list_sits_under_the_wheel_and_the_wheel_keeps_its_own_radius() {
        let mut m = listed(3);
        let (rect, shown) = m.list_rect().unwrap();
        assert_eq!(shown, 6);
        assert!(rect.min.y > 200.0 + m.radius, "clear of the wheel");
        assert_eq!((rect.min.x + rect.max.x) * 0.5, 200.0);
        // Over a row no wedge is lit, and the row is.
        let row = on_line(&m, 1, 150.0);
        m.handle(&Gesture::MenuTrack { position: row });
        assert_eq!(m.highlighted(), None);
        assert_eq!(m.highlighted_row(), Some((1, false)));
        // Inside the wheel the wedge is lit and no row.
        m.handle(&Gesture::MenuTrack {
            position: Vec2::new(200.0, 290.0),
        });
        assert_eq!(m.highlighted(), Some(2));
        assert_eq!(m.highlighted_row(), None);
        // A pane with no room below puts the list above the title.
        m.bounds = Some(Rect::from_xywh(0.0, -400.0, 800.0, 760.0));
        let (above, shown) = m.list_rect().unwrap();
        assert_eq!(shown, 6);
        assert!(above.max.y < 200.0 - m.radius);
        // At the pane's corner it stays on the pane.
        let mut corner = MarkingMenu::open(Vec::new(), Vec2::new(790.0, 20.0));
        corner.set_rows(rows(3));
        corner.bounds = Some(Rect::from_xywh(0.0, 0.0, 800.0, 600.0));
        let (rect, _) = corner.list_rect().unwrap();
        assert!(rect.max.x <= 800.0 && rect.min.x >= 0.0 && rect.max.y <= 600.0);
    }

    #[test]
    fn a_list_shows_three_rows_and_the_wheel_shows_each_row_in_a_small_pane() {
        // The panes of windows 760x520, 900x560 and 760x600 or so, and one
        // that is only narrow.
        for (width, height) in [
            (760.0, 330.0),
            (760.0, 372.0),
            (900.0, 400.0),
            (600.0, 372.0),
            (600.0, 460.0),
            (420.0, 700.0),
        ] {
            let pane = Rect::from_xywh(0.0, 27.0, width, height);
            for (u, v) in [(0.5, 0.5), (0.02, 0.98), (0.98, 0.02), (0.3, 0.7)] {
                let press = Vec2::new(pane.min.x + u * width, pane.min.y + v * height);
                let mut m = MarkingMenu::open(menu().root, press);
                m.set_rows(rows(9));
                m.bounds = Some(pane);
                m.fit();
                let what = format!("{width}x{height} at {press:?}");
                let (rect, shown) = m.list_rect().unwrap();
                assert!(shown >= 3, "{what}: {shown} rows");
                assert!(
                    rect.min.x >= pane.min.x
                        && rect.max.x <= pane.max.x
                        && rect.min.y >= pane.min.y
                        && rect.max.y <= pane.max.y,
                    "{what}: {rect:?}"
                );
                let rim = m.rim();
                assert!(m.center.x - rim >= pane.min.x && m.center.x + rim <= pane.max.x);
                assert!(m.center.y - rim >= pane.min.y && m.center.y + rim <= pane.max.y);
                let near = Vec2::new(
                    m.center.x.clamp(rect.min.x, rect.max.x),
                    m.center.y.clamp(rect.min.y, rect.max.y),
                );
                assert!(near.distance(m.center) > rim, "{what}: over the wheel");
                // A held pointer reaches a row without opening a ring.
                let to = m.target("row:op0").unwrap();
                let slip = m.center - press;
                for step in 1..=40 {
                    let t = step as f32 / 40.0;
                    let at = Vec2::new(
                        press.x + (to.x - press.x) * t,
                        press.y + (to.y - press.y) * t,
                    );
                    m.handle(&Gesture::MenuTrack { position: at });
                    assert!(m.path.is_empty(), "{what}, moved {slip:?}, opened a ring");
                }
                // Each notch leaves a row of what showed before in view.
                pin_at(&mut m, to.x, to.y);
                let last = m.list_lines() - shown;
                for _ in 0..40 {
                    let top = m.list_top();
                    m.handle(&Gesture::Scroll {
                        position: to,
                        lines: -1.0,
                    });
                    let by = m.list_top() - top;
                    assert!(by < shown && (by >= 1 || top == last), "{what}: {by}");
                }
                assert_eq!(m.list_top(), last);
            }
        }
        assert_eq!(
            [0, 1, 2, 3, 4, 10].map(wheel_step),
            [1.0, 1.0, 1.0, 2.0, 3.0, 3.0]
        );
    }

    #[test]
    fn dragging_from_the_hub_onto_a_row_and_letting_go_chooses_it() {
        let mut m = listed(3);
        // The last row is a plain command: it closes the menu.
        let paint = on_line(&m, 5, 150.0);
        // On the way down the pointer leaves the wheel through the bottom
        // wedge, which opens nothing.
        m.handle(&Gesture::MenuTrack {
            position: Vec2::new(200.0, 330.0),
        });
        assert!(m.list_rect().is_some());
        m.handle(&Gesture::MenuTrack { position: paint });
        assert_eq!(
            m.handle(&Gesture::MenuRelease { position: paint }),
            MenuOutcome::Chosen("weights.paint".into())
        );
        // A row that stays applies and pins the menu.
        let mut m = listed(3);
        let op = on_line(&m, 2, 150.0);
        assert_eq!(
            m.handle(&Gesture::MenuRelease { position: op }),
            MenuOutcome::Applied("op.select.1".into())
        );
        assert!(m.pinned());
    }

    #[test]
    fn the_row_chosen_is_the_one_under_the_pointer_also_where_the_wheel_moved() {
        let pane = Rect::from_xywh(0.0, 0.0, 900.0, 700.0);
        for press in [
            Vec2::new(4.0, 300.0),
            Vec2::new(896.0, 4.0),
            Vec2::new(450.0, 690.0),
            Vec2::new(4.0, 696.0),
        ] {
            for name in ["row:row2", "row:row4", "dot:row0"] {
                let mut m = MarkingMenu::open(
                    vec![
                        MenuItem::submenu("up", "Up", vec![MenuItem::new("a", "A")]),
                        MenuItem::submenu("down", "Down", vec![MenuItem::new("b", "B")]),
                    ],
                    press,
                );
                m.bounds = Some(pane);
                let mut rows: Vec<MenuRow> = (0..5)
                    .map(|i| MenuRow::new(&format!("id{i}"), &format!("row{i}")))
                    .collect();
                rows[0] = rows[0].clone().state(true).toggling("dot").staying();
                m.set_rows(rows);
                m.fit();
                assert!(m.slip != Vec2::default(), "{press:?} moves the wheel");
                let to = m.target(name).unwrap();
                for step in 1..=40 {
                    let t = step as f32 / 40.0;
                    let at = Vec2::new(
                        press.x + (to.x - press.x) * t,
                        press.y + (to.y - press.y) * t,
                    );
                    m.handle(&Gesture::MenuTrack { position: at });
                    assert!(m.path.is_empty(), "{press:?} to {name} opened a ring");
                    let on = m.highlighted_row().is_some();
                    assert!(!on || m.list_hit(at).is_some(), "lit from afar");
                }
                let outcome = m.handle(&Gesture::MenuRelease { position: to });
                if name.starts_with("dot") {
                    assert_eq!(outcome, MenuOutcome::Applied("dot".into()));
                    // And a tap without moving flips it again.
                    assert_eq!(tap(&mut m, to.x, to.y), MenuOutcome::Applied("dot".into()));
                } else {
                    let id = name.replace("row:row", "id");
                    assert_eq!(outcome, MenuOutcome::Chosen(id), "{press:?}");
                }
            }
        }
    }

    #[test]
    fn a_wedge_with_a_ring_does_not_open_on_the_way_to_the_list() {
        let ring = |id: &str| MenuItem::submenu(id, id, vec![MenuItem::new("x", "X")]);
        let mut m = MarkingMenu::open(vec![ring("up"), ring("down")], Vec2::new(200.0, 200.0));
        m.set_rows(rows(2));
        m.handle(&Gesture::MenuTrack {
            position: Vec2::new(200.0, 330.0),
        });
        assert!(m.path.is_empty(), "the list is still there to reach");
        // Sideways out of the same wedge its ring opens, and hides the list.
        m.handle(&Gesture::MenuTrack {
            position: Vec2::new(420.0, 330.0),
        });
        assert_eq!(m.path, vec![1]);
        assert_eq!(m.list_rect(), None);
    }

    #[test]
    fn a_double_click_on_a_folded_row_is_not_for_what_unfolds_under_it() {
        let list = |open: bool| {
            let mut rows: Vec<MenuRow> = (0..8)
                .map(|i| {
                    MenuRow::new(&format!("select.{i}"), "op")
                        .staying()
                        .opening(false)
                })
                .collect();
            if open {
                rows[7] = MenuRow::new("select.7", "op").staying().opening(true);
                let subs = ["remove", "up", "down"];
                rows.extend(subs.map(|id| MenuRow::new(id, id).sub()));
            }
            rows
        };
        let mut m = MarkingMenu::open(vec![MenuItem::new("a", "A")], Vec2::new(200.0, 200.0));
        m.bounds = Some(Rect::from_xywh(0.0, 0.0, 900.0, 560.0));
        m.set_rows(list(false));
        m.fit();
        pin(&mut m);
        m.scroll_list(20);
        let (rect, shown) = m.list_rect().unwrap();
        let line = (7 - m.list_top()) as f32;
        assert!((line as usize) < shown);
        let at = Vec2::new(
            rect.min.x + 150.0,
            rect.min.y + LIST_PAD + LIST_ROW * (line + 0.5),
        );
        assert_eq!(
            tap(&mut m, at.x, at.y),
            MenuOutcome::Applied("select.7".into())
        );
        m.set_rows(list(true));
        // The list scrolled: another row is there now, and stays as it is.
        let now = m.highlighted_row().map(|(row, _)| m.rows()[row].id.clone());
        assert!(
            now.is_some() && now.as_deref() != Some("select.7"),
            "{now:?}"
        );
        assert_eq!(tap(&mut m, at.x, at.y), MenuOutcome::Open);
        assert_eq!(tap(&mut m, at.x + 1.0, at.y), MenuOutcome::Open);
        // A click somewhere else is for what is there, and so is one later.
        let up = m.target("row:up").unwrap();
        assert_eq!(tap(&mut m, up.x, up.y), MenuOutcome::Chosen("up".into()));
        m.swapped = Some((at, std::time::Instant::now() - DOUBLE));
        assert_eq!(tap(&mut m, at.x, at.y), MenuOutcome::Chosen(now.unwrap()));
    }

    #[test]
    fn pinned_a_tap_chooses_a_row_and_a_tap_on_its_dot_toggles_it() {
        let mut m = listed(3);
        pin(&mut m);
        let label = on_line(&m, 1, 150.0);
        let dot = on_line(&m, 1, LIST_PAD + LIST_DOT * 0.5);
        m.handle(&Gesture::Hover {
            device: ovrig_types::PointerDevice::Pen,
            position: dot,
        });
        assert_eq!(m.highlighted_row(), Some((1, true)));
        assert_eq!(
            tap(&mut m, dot.x, dot.y),
            MenuOutcome::Applied("op.toggle.0".into())
        );
        assert_eq!(
            tap(&mut m, label.x, label.y),
            MenuOutcome::Applied("op.select.0".into())
        );
        // A row with no dot of its own is one target from edge to edge.
        let paint = on_line(&m, 5, LIST_PAD + LIST_DOT * 0.5);
        assert_eq!(
            tap(&mut m, paint.x, paint.y),
            MenuOutcome::Chosen("weights.paint".into())
        );
    }

    /// Six operators, the one at `open` showing two tools of its own.
    fn with_tools(open: Option<usize>) -> Vec<MenuRow> {
        let mut rows = Vec::new();
        for i in 0..6 {
            rows.push(
                MenuRow::new(&format!("op.select.{i}"), &format!("op{i}"))
                    .state(true)
                    .toggling(&format!("op.toggle.{i}"))
                    .staying()
                    .opening(open == Some(i)),
            );
            if open == Some(i) {
                rows.push(MenuRow::new("weights.open", "Weights").sub());
                rows.push(MenuRow::new("shapes.open", "Edit shapes").sub());
            }
        }
        rows
    }

    #[test]
    fn a_list_beside_the_wheel_stays_where_it_is_when_a_row_opens() {
        let mut m = MarkingMenu::open(menu().root, Vec2::new(380.0, 230.0));
        m.bounds = Some(Rect::from_xywh(0.0, 27.0, 760.0, 397.0));
        m.set_rows(with_tools(None));
        m.fit();
        let (closed, _) = m.list_rect().unwrap();
        assert!((closed.min.y..closed.max.y).contains(&m.center.y), "beside");
        for open in 0..6 {
            m.set_rows(with_tools(Some(open)));
            assert_eq!(m.list_rect().unwrap().0.min.y, closed.min.y);
            assert_eq!(m.list_top(), 0);
        }
    }

    #[test]
    fn a_row_that_opens_brings_its_sub_rows_into_view_and_stays_on_screen() {
        let mut m = menu();
        m.bounds = Some(Rect::from_xywh(0.0, 0.0, 400.0, 510.0));
        m.set_rows(with_tools(None));
        let (_, shown) = m.list_rect().unwrap();
        assert_eq!((shown, m.list_top()), (4, 0));
        // The fourth row is the last in view: opened, the list moves on two
        // lines for its tools.
        m.set_rows(with_tools(Some(3)));
        assert_eq!(m.list_top(), 2);
        assert!(m.target("row:op3").is_some() && m.target("row:Edit_shapes").is_some());
        // The same row read again leaves the scroll where the hand put it.
        let position = m.target("row:op3").unwrap();
        m.handle(&Gesture::Scroll {
            position,
            lines: 60.0,
        });
        assert_eq!(m.list_top(), 0);
        m.set_rows(with_tools(Some(3)));
        assert_eq!(m.list_top(), 0);
        // One above the view comes down to the top line.
        m.set_rows(with_tools(Some(5)));
        assert_eq!(m.list_top(), 4);
        m.set_rows(with_tools(Some(0)));
        assert_eq!(m.list_top(), 0);
        // A script reaching for a row out of view turns the list to it.
        assert_eq!(
            m.target("row:op5"),
            Some(on_line(&m, 3, LIST_PAD + LIST_WIDTH * 0.25))
        );
        assert_eq!(m.list_top(), 4);
        assert!(m.target("row:op0").is_some());
        assert_eq!(m.list_top(), 0);
    }

    #[test]
    fn a_sub_row_is_chosen_like_any_row_and_a_script_finds_each_by_name() {
        let mut m = menu();
        m.set_rows(with_tools(Some(1)));
        pin(&mut m);
        let weights = m.target("row:Weights").unwrap();
        assert_eq!(weights, on_line(&m, 2, LIST_PAD + LIST_WIDTH * 0.25));
        assert_eq!(
            tap(&mut m, weights.x, weights.y),
            MenuOutcome::Chosen("weights.open".into())
        );
        let dot = m.target("dot:op1").unwrap();
        assert_eq!(
            tap(&mut m, dot.x, dot.y),
            MenuOutcome::Applied("op.toggle.1".into())
        );
        assert_eq!(m.target("row:nothing"), None);
        let wedge = m.target("wedge:space").unwrap();
        m.handle(&Gesture::Hover {
            device: ovrig_types::PointerDevice::Pen,
            position: wedge,
        });
        assert_eq!(m.highlighted(), Some(1));
        assert_eq!(m.target("wedge:nothing"), None);
    }

    #[test]
    fn a_header_is_never_chosen_and_keeps_the_menu_open() {
        let mut m = listed(3);
        let header = on_line(&m, 0, 150.0);
        m.handle(&Gesture::MenuTrack { position: header });
        assert_eq!(m.highlighted_row(), None);
        assert_eq!(m.highlighted(), None);
        assert_eq!(
            m.handle(&Gesture::MenuRelease { position: header }),
            MenuOutcome::Open
        );
        assert!(m.pinned());
        let tools = on_line(&m, 4, 150.0);
        assert_eq!(tap(&mut m, tools.x, tools.y), MenuOutcome::Open);
    }

    #[test]
    fn a_long_list_scrolls_by_the_wheel_and_by_a_drag_once_pinned() {
        let mut m = listed(30);
        let (_, shown) = m.list_rect().unwrap();
        assert_eq!(shown, LIST_ROWS);
        let over = on_line(&m, 3, 150.0);
        let wheel = |lines: f32| Gesture::Scroll {
            position: over,
            lines,
        };
        m.handle(&wheel(-1.0));
        assert_eq!(m.list_top(), 3);
        m.handle(&wheel(-100.0));
        assert_eq!(m.list_top(), 33 - LIST_ROWS, "never past the end");
        m.handle(&wheel(100.0));
        assert_eq!(m.list_top(), 0);
        // Half lines from a trackpad add up.
        m.handle(&wheel(-0.5));
        m.handle(&wheel(-0.5));
        assert_eq!(m.list_top(), 3);
        m.handle(&wheel(1.0));
        // Held open, a drag is still the menu gesture; pinned, it pulls.
        let stroke = |y: f32| ovrig_input::StrokePoint {
            position: Vec2::new(over.x, y),
            pressure: 1.0,
            tilt: Vec2::new(0.0, 0.0),
            contact_size: 0.0,
            time: 0.0,
        };
        let begin = Gesture::DragBegin {
            device: ovrig_types::PointerDevice::Touch,
            point: stroke(over.y),
            modifiers: Default::default(),
            buttons: Default::default(),
        };
        m.handle(&begin);
        m.handle(&Gesture::Drag {
            device: ovrig_types::PointerDevice::Touch,
            point: stroke(over.y - LIST_ROW * 4.0),
        });
        assert_eq!(m.list_top(), 0);
        pin(&mut m);
        m.handle(&begin);
        m.handle(&Gesture::Drag {
            device: ovrig_types::PointerDevice::Touch,
            point: stroke(over.y - LIST_ROW * 4.0),
        });
        assert_eq!(m.list_top(), 4);
        let end = Gesture::DragEnd {
            device: ovrig_types::PointerDevice::Touch,
            point: stroke(over.y - LIST_ROW * 5.0),
        };
        assert_eq!(m.handle(&end), MenuOutcome::Open);
        assert_eq!(m.list_top(), 5);
        // The tap after it chooses the row now on that line.
        assert_eq!(
            tap(&mut m, over.x, over.y),
            MenuOutcome::Applied("op.select.7".into())
        );
        let mut list = DrawList::default();
        m.draw(&mut list, 0);
        assert!(list.text.contains("op7") && !list.text.contains("op0Wire"));
    }

    #[test]
    fn two_half_rows_share_a_line_and_each_is_its_own_target() {
        let mut m = menu();
        m.set_rows(vec![
            MenuRow::header("Tools"),
            MenuRow::new("paint", "Paint").half(),
            MenuRow::new("show", "Show").half(),
            MenuRow::new("shapes", "Shapes")
                .state(true)
                .staying()
                .half(),
            MenuRow::new("whole", "Whole"),
        ]);
        // The odd half row out has a line to itself.
        assert_eq!(m.list_lines(), 4);
        let (rect, shown) = m.list_rect().unwrap();
        assert_eq!(shown, 4);
        assert_eq!(rect.height(), 4.0 * LIST_ROW + 2.0 * LIST_PAD);
        pin(&mut m);
        m.handle(&Gesture::Hover {
            position: on_line(&m, 1, LIST_WIDTH * 0.75),
            device: ovrig_types::PointerDevice::Mouse,
        });
        assert_eq!(m.highlighted_row(), Some((2, false)));
        let right = m.handle(&Gesture::Tap {
            position: on_line(&m, 1, LIST_WIDTH * 0.75),
            device: ovrig_types::PointerDevice::Mouse,
            modifiers: ovrig_types::Modifiers::default(),
        });
        assert_eq!(right, MenuOutcome::Chosen("show".into()));
        let mut m = menu();
        m.set_rows(vec![
            MenuRow::new("paint", "Paint").half(),
            MenuRow::new("show", "Show").half(),
        ]);
        pin(&mut m);
        let left = m.handle(&Gesture::Tap {
            position: on_line(&m, 0, LIST_WIDTH * 0.25),
            device: ovrig_types::PointerDevice::Mouse,
            modifiers: ovrig_types::Modifiers::default(),
        });
        assert_eq!(left, MenuOutcome::Chosen("paint".into()));
        let mut list = DrawList::default();
        m.draw(&mut list, 0);
        assert!(list.text.contains("Paint") && list.text.contains("Show"));
    }

    #[test]
    fn new_rows_keep_the_scroll_and_a_nested_ring_hides_the_list() {
        let mut m = listed(30);
        m.handle(&Gesture::Scroll {
            position: Vec2::new(0.0, 0.0),
            lines: -2.0,
        });
        assert_eq!(m.list_top(), 6);
        let mut fresh = rows(30);
        fresh[7].state = Some(true);
        m.set_rows(fresh);
        m.relabel(menu().root.clone());
        assert_eq!(m.list_top(), 6);
        assert_eq!(m.rows()[7].state, Some(true));
        // A shorter list pulls the scroll back inside it.
        m.set_rows(rows(10));
        assert_eq!(m.list_top(), 13 - LIST_ROWS);
        pin(&mut m);
        assert_eq!(tap(&mut m, 250.0, 200.0), MenuOutcome::Open);
        assert_eq!(m.list_rect(), None, "the Space ring has no list");
        let mut list = DrawList::default();
        m.draw(&mut list, 0);
        assert!(!list.text.contains("Paint weights"));
    }

    #[test]
    fn the_list_draws_its_headers_rows_details_and_more_marks() {
        let mut m = listed(3);
        let mut list = DrawList::default();
        m.draw(&mut list, 30);
        for text in ["Operators on Body", "op0", "Wire", "Tools", "Paint weights"] {
            assert!(list.text.contains(text), "{text} is drawn");
        }
        let lines = |list: &DrawList| {
            list.prims
                .iter()
                .filter(|p| p.kind == PrimKind::Polyline)
                .count()
        };
        let short = lines(&list);
        m.set_rows(rows(30));
        let mut list = DrawList::default();
        m.draw(&mut list, 30);
        assert!(lines(&list) > short, "an arrow says there is more below");
    }

    #[test]
    fn hud_stays_on_screen() {
        let viewport = Rect::from_xywh(0.0, 0.0, 800.0, 600.0);
        let hud = Hud {
            title: "Arm_L".into(),
            rows: vec![("rx".into(), "12.0".into())],
            anchor: Anchor::Beside(Vec2::new(790.0, 5.0)),
        };
        let rect = hud.rect(viewport);
        assert!(rect.max.x <= 800.0 && rect.min.y >= 0.0);
        let mut list = DrawList::default();
        hud.draw(&mut list, viewport, layers::HUD);
        assert_eq!(list.prims.len(), 4);
        assert_eq!(list.text, "Arm_Lrx12.0");
    }
}
