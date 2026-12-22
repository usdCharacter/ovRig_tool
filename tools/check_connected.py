#!/usr/bin/env python3
"""Hold every interaction to a connection the assistant and its panels have.

What a user can do in ovRig the assistant can do, and a panel it builds can be
wired to; and the UI it finds there it can change. Five rules, each stated in docs/architecture.md:

* Stage edits. Every variant of ovrig-core's `Command`, and of each `*Edit`
  enum in ovrig-types, is made by an op of `edit_stage`
  (crates/ovrig-tools/src/assistant/{toolbox,ops}.rs), which a panel's
  button takes too.
* Input. Every public `App` method that takes input from the platform, and
  every `PanelInput`, is played by the assistant's hand
  (crates/ovrig-app/src/hand.rs), so `use_ui` reaches whatever is behind it.
* Commands. Every command a tool's `on_command` takes is listed where
  `list_ui` reads: a menu item or row, a hotkey, or `UNLISTED` in
  crates/ovrig-tools/src/lib.rs.
* The app's own UI. What draws a panel, the timeline, the menu or one of the
  viewport's buttons puts the assistant's changes in it (`changed.drew`,
  `drew_window` or `remodel`), hotkeys are read as changed, and every field of
  a change is one of `change_ui`.
* Panes. What a tool puts over the viewport has the frame every pane has: a
  `Panel` of ovrig-core that the tool gives in `windows`, shows docked with
  `show_docked` (its grip, which pulls it out, and its x) and has in the slot
  it is docked in with `placed`. `frameless` in connections.json names those
  that go without.

connections.json names what is left out on purpose, each with its reason. One
that no longer leaves anything out is an error.

Stdlib only, no build tree needed.

Usage:
  check_connected.py              audit the checkout
  check_connected.py --self-test  run synthetic fixtures
"""
from __future__ import annotations

import argparse
import json
import re
import sys
import tempfile
from pathlib import Path

OVRIG = Path(__file__).resolve().parents[1]

CORE = "crates/ovrig-core/src/lib.rs"
TYPES = "crates/ovrig-types/src/lib.rs"
OPS = ("crates/ovrig-tools/src/assistant/toolbox.rs", "crates/ovrig-tools/src/assistant/ops.rs")
APP = ("crates/ovrig-app/src/lib.rs", "crates/ovrig-app/src/panels.rs")
HAND = "crates/ovrig-app/src/hand.rs"
TOOLS = "crates/ovrig-tools/src"
LISTS = ("crates/ovrig-input/src/lib.rs", "crates/ovrig-workspace/src/lib.rs", "crates/ovrig-viewport/src/lib.rs")

REMODEL = "crates/ovrig-overlay/src/remodel.rs"
GIVEN = "crates/ovrig-tools/src/remodel.rs"
HOST = "crates/ovrig-workspace/src/lib.rs"
VIEW = "crates/ovrig-viewport/src/lib.rs"

# A draw call on anything but the host, which puts the changes in itself.
DRAW_RE = re.compile(r"(?<!host)(?<!\s)\s*\.draw(?:_window)?\(")
FN_RE = re.compile(r"(?m)^    (?:pub(?:\(crate\))? )?fn (\w+)")
CHANGED_RE = re.compile(r"\.drew(?:_window)?\(|\bremodel\b")
KEYS_RE = re.compile(r"(?<!keys: )InputMap::default\(\)")

COMMENT_RE = re.compile(r"(?m)^\s*//[^\n]*|\s//[^\n]*$")
TESTS_RE = re.compile(r"(?m)^#\[cfg\(test\)\]\s*\nmod ")
ENUM_RE = re.compile(r"pub enum (\w+) \{")
VARIANT_RE = re.compile(r"(?m)^    ([A-Z]\w*)")
METHOD_RE = re.compile(r"(?m)^    pub fn (\w+)\s*\(([^{;]*?)\)\s*(?:->[^{;]*)?\{")
INPUT_RE = re.compile(r"\b(PointerSample|KeyChord|TextInput|PanelInput|Gesture)\b|\blines: f32")
COMMAND_RE = re.compile(r'"([a-z_]+(?:\.[a-z_0-9]+)+)(\.?)"')
CLAIM_RE = re.compile(r"\bclaims\.(?:push|extend)\(")
FRAME = ("fn windows(", ".show_docked(", ".placed(")
ON_COMMAND_RE = re.compile(r"(?m)^    fn on_command\b")


def source(root: Path, rel: str) -> str:
    """A Rust file without its comments and its tests."""
    text = (root / rel).read_text(encoding="utf-8")
    tests = TESTS_RE.search(text)
    return COMMENT_RE.sub("", text[:tests.start()] if tests else text)


def block(text: str, at: int) -> str:
    """The braces that open at or after `at`, with what is in them."""
    start = text.index("{", at)
    depth = 0
    for i in range(start, len(text)):
        depth += {"{": 1, "}": -1}.get(text[i], 0)
        if depth == 0:
            return text[start:i + 1]
    return text[start:]


def variants(text: str) -> dict[str, list[str]]:
    return {m.group(1): VARIANT_RE.findall(block(text, m.start())) for m in ENUM_RE.finditer(text)}


def check_edits(root: Path) -> list[tuple[str, str]]:
    edits = {"Command": variants(source(root, CORE))["Command"]}
    edits.update((n, v) for n, v in variants(source(root, TYPES)).items() if n.endswith("Edit"))
    ops = "".join(source(root, rel) for rel in OPS)
    return [(f"{enum}::{variant}", "no op of edit_stage makes this edit: add one in assistant/ops.rs")
            for enum, names in edits.items() for variant in names
            if not re.search(rf"\b{enum}::{variant}\b", ops)]


def check_input(root: Path) -> list[tuple[str, str]]:
    hand = source(root, HAND)
    errors = []
    for rel in APP:
        text = source(root, rel)
        for name, takes in METHOD_RE.findall(text):
            if INPUT_RE.search(takes) and not re.search(rf"\.{name}\(", hand):
                errors.append((f"App::{name}", "takes input the assistant's hand does not play: add it to ovrig-app's hand.rs"))
        for variant in variants(text).get("PanelInput", []):
            if f"PanelInput::{variant}" not in hand:
                errors.append((f"PanelInput::{variant}", "is input the assistant's hand does not play: add it to ovrig-app's hand.rs"))
    return errors


def check_commands(root: Path) -> list[tuple[str, str]]:
    taken: dict[str, str] = {}
    listed = "".join(source(root, rel) for rel in LISTS)
    for path in sorted((root / TOOLS).rglob("*.rs")):
        rel = path.relative_to(root).as_posix()
        text = source(root, rel)
        for match in reversed(list(ON_COMMAND_RE.finditer(text))):
            body = block(text, match.start())
            for command, more in COMMAND_RE.findall(body):
                taken.setdefault(command + more, rel)
            at = text.index(body, match.start())
            text = text[:at] + text[at + len(body):]
        listed += text
    # A tool may take its own prefix off first: "onion_skin." and the rest.
    return [(command, f"{rel} takes this command, and no menu, hotkey or UNLISTED names it")
            for command, rel in taken.items() if not re.search(rf'[".]{re.escape(command)}', listed)]


def check_ui(root: Path) -> list[tuple[str, str]]:
    errors = []
    for rel in (HOST, VIEW, *APP):
        text = source(root, rel)
        for match in FN_RE.finditer(text):
            # A trait's method may have no body.
            if text.find("{", match.start()) < 0:
                continue
            body, name = block(text, match.start()), match.group(1)
            where = f"{rel.split('/')[1]}::{name}"
            if DRAW_RE.search(body) and not CHANGED_RE.search(body):
                errors.append((where, "draws UI that change_ui cannot change: put the remodel in what it draws"))
            if name.endswith("pucks") and not name.startswith(("draw", "show")) and "self.piece(" not in body:
                errors.append((where, "places buttons that change_ui cannot change: place them with Viewport::piece"))
        if KEYS_RE.search(text):
            errors.append((rel, "reads the hotkeys as they were made: read Host::input_map"))
    view = re.search(r"VIEW: \[&str; \d+\] = \[(.*?)\]", source(root, REMODEL), re.S)
    for mode in variants(source(root, VIEW)).get("NavMode", []):
        if not view or f'"{mode.lower()}"' not in view.group(1):
            errors.append((f"NavMode::{mode}", "is a button of the viewport's that is not in remodel::VIEW"))
    toolbox = source(root, OPS[0])
    at = toolbox.find('"change_ui"')
    tool = toolbox[at:toolbox.find("&[]", at)] if at >= 0 else ""
    given = source(root, GIVEN)
    for field in re.findall(r"(?m)^    pub (\w+):", block(given, given.index("pub struct Given"))):
        if f'"{field}"' not in tool:
            errors.append((f"Given::{field}", "is a change that change_ui does not take"))
    return errors


def check_panes(root: Path) -> list[tuple[str, str]]:
    """The tools that take room over the viewport without the frame of a pane."""
    errors = []
    base = root / TOOLS
    for path in sorted(base.glob("*.rs")):
        # A tool's own files are part of it.
        parts = [path, *sorted((base / path.stem).glob("*.rs"))]
        text = "\n".join(source(root, p.relative_to(root).as_posix()) for p in parts)
        if not CLAIM_RE.search(text) or not re.search(r"(?m)^impl Tool for", text):
            continue
        missing = [word for word in FRAME if word not in text]
        if missing:
            errors.append((path.stem, "is a pane without the frame of the others: it has no " + ", ".join(missing)))
    return errors


def audit(root: Path) -> list[str]:
    left_out = json.loads((root / "connections.json").read_text(encoding="utf-8"))
    exempt = {**left_out["exempt"], **left_out.get("frameless", {})}
    found = check_panes(root) + check_edits(root) + check_input(root) + check_commands(root) + check_ui(root)
    errors = [f"{name}: {why}" for name, why in found if name not in exempt]
    for name, reason in exempt.items():
        if not reason.strip():
            errors.append(f"connections.json leaves out {name} without a reason")
        if name not in dict(found):
            errors.append(f"connections.json leaves out {name}, which is connected or gone")
    return errors


PANE = "impl Tool for B {\n    fn draw(&mut self) { viewport.claims.push(r); }\n}\n"


def self_test() -> int:
    base = {
        "connections.json": '{"exempt": {}}',
        CORE: "pub enum Command {\n    /// Sets.\n    Set {\n        a: u32,\n    },\n    Cut,\n}\n",
        TYPES: "pub enum CurveEdit {\n    Move(f64),\n}\npub enum Other {\n    Thing,\n}\n",
        OPS[0]: 'fn f() { Command::Set { a: 1 }; tool("change_ui", ("hide", 1), &[]); }\n',
        OPS[1]: "fn g() { Command::Cut; CurveEdit::Move(1.0); }\n",
        APP[0]: "impl App {\n    pub fn pointer(&mut self, s: &PointerSample) -> Result<()> {\n    }\n    pub fn size(&self) -> u32 {\n    }\n}\n",
        APP[1]: "pub enum PanelInput {\n    Scroll(f32),\n}\n",
        HAND: "fn h() { self.pointer(&s); PanelInput::Scroll(1.0); }\n",
        f"{TOOLS}/a.rs": 'fn menu() { item("a.go"); }\nimpl Tool for A {\n    fn on_command(&mut self, c: &str) -> bool {\n        match c { "a.go" => {} "a.key" => {} _ => {} }\n    }\n}\n',
        LISTS[0]: 'fn keys() { bind("a.key"); }\n',
        HOST: "impl Host {\n    fn draw(&mut self) {\n        tool.draw(&mut ctx, v); self.changed.drew(id);\n    }\n}\n",
        VIEW: "pub enum NavMode {\n    Orbit,\n}\nimpl V {\n    fn pucks(&self) { self.piece(a); }\n    fn frame(&self) { menu.draw(o); self.remodel.paint(o); }\n}\n",
        REMODEL: 'pub const VIEW: [&str; 1] = ["orbit"];\n',
        GIVEN: "pub struct Given {\n    pub hide: bool,\n}\n",
    }
    cases = {
        "clean": ({}, 0),
        "edit without an op": ({CORE: "pub enum Command {\n    Set,\n    Cut,\n    Glue,\n}\n"}, 1),
        "op only in a comment": ({OPS[1]: "// Command::Cut\nfn g() { CurveEdit::Move(1.0); }\n"}, 1),
        "op only in a test": ({OPS[1]: "fn g() { CurveEdit::Move(1.0); }\n#[cfg(test)]\nmod tests { fn t() { Command::Cut; } }\n"}, 1),
        "input not played": ({APP[0]: "impl App {\n    pub fn pointer(&mut self, s: &PointerSample) {\n    }\n    pub fn pinch(\n        &mut self,\n        g: Gesture,\n    ) -> Result<()> {\n    }\n}\n"}, 1),
        "panel input not played": ({APP[1]: "pub enum PanelInput {\n    Scroll(f32),\n    Pinch(f32),\n}\n"}, 1),
        "command listed nowhere": ({LISTS[0]: ""}, 1),
        "left out with a reason": ({LISTS[0]: "", "connections.json": '{"exempt": {"a.key": "why"}}'}, 0),
        "left out without a reason": ({LISTS[0]: "", "connections.json": '{"exempt": {"a.key": ""}}'}, 1),
        "panel drawn past the changes": ({HOST: "impl Host {\n    fn draw(&mut self) {\n        tool\n            .draw(&mut ctx, v);\n    }\n}\n"}, 1),
        "the host draws with them": ({APP[1]: "pub enum PanelInput {\n    Scroll(f32),\n}\nimpl App {\n    fn f(&self) { self.host.draw(a); }\n}\n"}, 0),
        "timeline drawn past the changes": ({APP[1]: "pub enum PanelInput {\n    Scroll(f32),\n}\nimpl App {\n    fn f(&self) { self.timeline.draw(a); }\n}\n"}, 1),
        "button placed past the changes": ({VIEW: "pub enum NavMode {\n    Orbit,\n}\nimpl V {\n    fn pucks(&self) { at(a); }\n}\n"}, 1),
        "button without a name": ({REMODEL: 'pub const VIEW: [&str; 1] = ["undo"];\n'}, 1),
        "hotkeys as made": ({HOST: "impl Host {\n    fn k(&self) { InputMap::default(); }\n}\n"}, 1),
        "change not taken": ({GIVEN: "pub struct Given {\n    pub hide: bool,\n    pub font: u32,\n}\n"}, 1),
        "pane without the frame": ({f"{TOOLS}/b.rs": PANE}, 1),
        "pane without it for a reason": ({f"{TOOLS}/b.rs": PANE, "connections.json": '{"exempt": {}, "frameless": {"b": "why"}}'}, 0),
        "pane with the frame": ({f"{TOOLS}/b.rs": PANE + "impl B {\n    fn windows(&self) { p.placed(b); p.show_docked(b); }\n}\n"}, 0),
        "left out for nothing": ({"connections.json": '{"exempt": {"a.key": "why"}}'}, 1),
    }
    failures = 0
    for name, (overrides, expected) in cases.items():
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for rel, text in {**base, **overrides}.items():
                (root / rel).parent.mkdir(parents=True, exist_ok=True)
                (root / rel).write_text(text, encoding="utf-8")
            got = audit(root)
            if len(got) != expected:
                failures += 1
                print(f"self-test {name}: expected {expected} error(s), got {len(got)}: {got}")
    print("check_connected self-test", "failed" if failures else "passed")
    return 1 if failures else 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        return self_test()
    errors = audit(OVRIG)
    for error in errors:
        print(error)
    if errors:
        return 1
    print("ovRig interactions are connected")
    return 0


if __name__ == "__main__":
    sys.exit(main())
