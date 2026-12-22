#!/usr/bin/env python3
"""Sheets of every node graph connection in the recorded lessons, at the
size the course page plays them, to look at before the videos go up:

    python tutorial/rigging/tools/wire_frames.py --script build/rig.script \
        --track build/track.json --frames D:/ovrig_rig_frames --out build/wires

For each wire the run script draws (a `presson noodles out:...` and its
`releaseon`), it takes three saved frames: the press, the middle of the drag
and the drop. Each is drawn as assemble.py draws it into the video, pointer
and caption included, cut to the node graph (the viewport left of the
outliner, above the timeline) and scaled as the page plays the video: the
whole frame 1200 px across. The three go side by side on one sheet per wire,
named by lesson, number and wire. Look at every sheet: both nodes' titles,
the pin the drag starts on and the spot it ends on should all be whole and
readable in each of the three.

Prints one line per sheet, and the count."""
import argparse
import json
import os
import sys
import tempfile

from PIL import Image, ImageDraw

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "..", "tools"))
import assemble  # noqa: E402

PAGE_WIDTH = 1200       # a lesson video's width on the course page
GRAPH = 876 / 1600      # the node graph's share of the viewport's width


def wires(script):
    """(lesson, start, end, [frame files]) for each wire, in run order."""
    out, current, saves = [], None, []
    with open(script, encoding="utf-8") as f:
        for line in f:
            words = line.split()
            if not words:
                continue
            if words[0] == "presson" and words[1] == "noodles" and words[2].startswith("out:"):
                current, saves = [words[2][4:], None], []
            elif current and words[0] == "releaseon" and words[1] == "noodles":
                current[1] = words[2]
            elif current and words[0] == "save":
                saves.append(words[1])
                if current[1] is not None:
                    lesson = os.path.basename(os.path.dirname(saves[0]))
                    out.append((lesson, current[0], current[1], saves))
                    current = None
    return out


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--script", required=True)
    p.add_argument("--track", required=True)
    p.add_argument("--frames", required=True)
    p.add_argument("--out", required=True)
    a = p.parse_args()
    os.makedirs(a.out, exist_ok=True)
    track = json.load(open(a.track, encoding="utf-8"))
    recs = {rec["file"]: rec for lesson in track.values() for rec in lesson}
    big, small = assemble.font(30), assemble.font(22)
    count = {}
    found = wires(a.script)
    for lesson, start, end, saves in found:
        count[lesson] = count.get(lesson, 0) + 1
        picks = [saves[0], saves[len(saves) // 2], saves[-1]]
        panels = []
        for save in picks:
            name = f"{lesson}/{os.path.basename(save)}"
            rec = recs.get(name, {"file": name})
            with tempfile.TemporaryDirectory() as tmp:
                drawn = os.path.join(tmp, "f.png")
                assemble.draw_frame(os.path.join(a.frames, name), drawn, rec, None, big, small)
                im = Image.open(drawn).convert("RGB")
            w, h = im.size
            scale = PAGE_WIDTH / w
            graph = im.crop((0, 0, round(w * GRAPH), h - assemble.TIMELINE_HEIGHT))
            panels.append(graph.resize((round(graph.width * scale), round(graph.height * scale)),
                                       Image.LANCZOS))
        pw, ph = panels[0].size
        sheet = Image.new("RGB", (pw * 3 + 24, ph + 40), (24, 26, 30))
        d = ImageDraw.Draw(sheet)
        d.text((8, 8), f"{lesson}  wire {count[lesson]}: {start} -> {end}   (press, drag, drop at page size)",
               font=small, fill=(230, 230, 230))
        for i, panel in enumerate(panels):
            sheet.paste(panel, (i * (pw + 12), 40))
        dst = os.path.join(a.out, f"{lesson}_w{count[lesson]:02d}.png")
        sheet.save(dst)
        print(dst, start, "->", end)
    print(f"{len(found)} wires")


if __name__ == "__main__":
    main()
