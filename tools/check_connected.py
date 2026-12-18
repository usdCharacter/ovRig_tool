#!/usr/bin/env python3
"""Hold every interaction to a connection the assistant and its panels have.

What a user can do in ovRig the assistant can do, and a panel it builds can be
wired to. Three rules, each stated in docs/architecture.md:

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

COMMENT_RE = re.compile(r"(?m)^\s*//[^\n]*|\s//[^\n]*$")
TESTS_RE = re.compile(r"(?m)^#\[cfg\(test\)\]\s*\nmod ")
ENUM_RE = re.compile(r"pub enum (\w+) \{")
VARIANT_RE = re.compile(r"(?m)^    ([A-Z]\w*)")
METHOD_RE = re.compile(r"(?m)^    pub fn (\w+)\s*\(([^{;]*?)\)\s*(?:->[^{;]*)?\{")
INPUT_RE = re.compile(r"\b(PointerSample|KeyChord|TextInput|PanelInput|Gesture)\b|\blines: f32")
COMMAND_RE = re.compile(r'"([a-z_]+(?:\.[a-z_0-9]+)+)(\.?)"')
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


def audit(root: Path) -> list[str]:
    exempt = json.loads((root / "connections.json").read_text(encoding="utf-8"))["exempt"]
    found = check_edits(root) + check_input(root) + check_commands(root)
    errors = [f"{name}: {why}" for name, why in found if name not in exempt]
    for name, reason in exempt.items():
        if not reason.strip():
            errors.append(f"connections.json leaves out {name} without a reason")
        if name not in dict(found):
            errors.append(f"connections.json leaves out {name}, which is connected or gone")
    return errors


def self_test() -> int:
    base = {
        "connections.json": '{"exempt": {}}',
        CORE: "pub enum Command {\n    /// Sets.\n    Set {\n        a: u32,\n    },\n    Cut,\n}\n",
        TYPES: "pub enum CurveEdit {\n    Move(f64),\n}\npub enum Other {\n    Thing,\n}\n",
        OPS[0]: "fn f() { Command::Set { a: 1 }; }\n",
        OPS[1]: "fn g() { Command::Cut; CurveEdit::Move(1.0); }\n",
        APP[0]: "impl App {\n    pub fn pointer(&mut self, s: &PointerSample) -> Result<()> {\n    }\n    pub fn size(&self) -> u32 {\n    }\n}\n",
        APP[1]: "pub enum PanelInput {\n    Scroll(f32),\n}\n",
        HAND: "fn h() { self.pointer(&s); PanelInput::Scroll(1.0); }\n",
        f"{TOOLS}/a.rs": 'fn menu() { item("a.go"); }\nimpl Tool for A {\n    fn on_command(&mut self, c: &str) -> bool {\n        match c { "a.go" => {} "a.key" => {} _ => {} }\n    }\n}\n',
        LISTS[0]: 'fn keys() { bind("a.key"); }\n',
        LISTS[1]: "",
        LISTS[2]: "",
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
