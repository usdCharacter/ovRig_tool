#!/usr/bin/env python3
"""Writes the ball-with-tail course's page, OUT/index.html, from the
storyboards' narration and, once assemble.py has run, the lesson videos
beside it.

    python tutorial/balltail/tools/make_page.py --build tutorial/balltail/build --out tutorial/balltail/site

Without OUT/lessons.json the page shows the lessons with their narration and
a note where each video will go, so it can be published as a draft. It looks
like the animation course's page (tutorial/tools/make_page.py).
"""
import argparse
import html
import importlib.util
import json
import math
import os

MISSING = [
    ("Modelling", "ovRig rigs and animates; it doesn't build geometry. The ball, its eyes and the four pieces of its tail come in the starter file, already rigged to their controls."),
]
KEYS = [("Alt + drag", "Turn the camera"), ("F", "Frame the selection, or everything"),
        ("Scroll", "Zoom in and out"), ("Click", "Select a control"),
        ("Shift + click", "Add to the selection"), ("Enter", "Finish typing a value"),
        ("Home", "First frame"), ("Right arrow", "Step a frame"), ("Space", "Play and stop"),
        ("G", "Open or close the graph editor"), ("A", "Fit every curve in the graph editor"),
        ("E", "Rotate gizmo"), ("Shift + P", "Gizmo pivot: Centre, Lead, Individual"),
        ("Q", "Put the gizmo away, to just select")]


def esc(s):
    return html.escape(s, quote=True)


def lesson_html(lesson, video):
    cues = "".join(f"<li>{esc(c['text'])}</li>" for c in lesson["cues"])
    if video:
        media = (f'<video controls preload="metadata" playsinline poster="{esc(video["poster"])}" '
                 f'src="{esc(video["video"])}"></video>'
                 f'<p class="len">{video["seconds"]:.0f} seconds, narrated</p>')
    else:
        media = ('<div class="todo"><b>Video to come.</b> It is recorded from the real app '
                 'on the RTX PC and narrated there, from the script on the right.</div>')
    return f"""
<section class="lesson" id="{esc(lesson['id'])}">
  <h2>{esc(lesson.get('title', lesson['id']))}</h2>
  <p class="sum">{esc(lesson.get('summary', ''))}</p>
  <div class="two">
    <div class="media">{media}</div>
    <div><h3>Narration</h3><ol class="say">{cues}</ol></div>
  </div>
</section>"""


# The hero's tail: the starter's own outline (make_starter.py's traced
# edges), at rest behind the ball, the way it settles at the end of the shot.
def _starter():
    spec = importlib.util.spec_from_file_location(
        "make_starter", os.path.join(os.path.dirname(os.path.abspath(__file__)), "make_starter.py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def tail_outline(centre=(458.0, 224.0), unit=44.0, steps=90):
    """The tail's outline as SVG points, at rest: the ball's middle is at
    CENTRE and its radius, one unit of the starter, is UNIT px."""
    ms = _starter()
    root = ms.tail_root()
    at = (centre[0] + unit * root[0], centre[1] - unit * (root[1] - ms.CENTRE[1]))
    a = math.radians(ms.PITCH)
    along = (-math.cos(a), -math.sin(a))          # toward the tip, a touch up
    up = (math.sin(a), -math.cos(a))              # the tail's top edge
    end = ms.tail_end()
    top, bottom = [], []
    for i in range(steps + 1):
        s = end * i / steps
        mid, half, _ = ms.section(s)
        for h, out in ((mid + half, top), (mid - half, bottom)):
            out.append((at[0] + unit * (s * along[0] + h * up[0]),
                        at[1] + unit * (s * along[1] + h * up[1])))
    return top + bottom[::-1]


def hop(x0, x1, top, ground=224, step=22):
    """The dots of one hop of the ball's middle, from x0 to x1."""
    n = max(2, round((x1 - x0) / step))
    return [(x0 + (x1 - x0) * i / n, ground - (ground - top) * (1 - (2 * i / n - 1) ** 2))
            for i in range(n)]


def hero():
    """The ball's two hops across the floor as dotted arcs, and the ball at
    the end of its skid with its tail settled behind it, the path drawn
    over the tail."""
    path = hop(40, 300, 60) + hop(300, 420, 172) + [(420 + 12 * i, 224) for i in range(3)]
    dots = "".join(f'<circle cx="{x:.0f}" cy="{y:.0f}" r="3"/>' for x, y in path)
    tail = " ".join(f"{x:.1f},{y:.1f}" for x, y in tail_outline())
    return f"""<svg class="tl" viewBox="0 0 520 300" role="img" aria-label="Dotted arcs of a big hop and a small hop across the floor, ending at a red ball with a long tail that swells out behind it and tapers to a point">
  <rect x="0" y="0" width="520" height="300" rx="14" fill="#0c3242"/>
  <g stroke="#174a5e">{''.join(f'<line x1="0" y1="{y}" x2="520" y2="{y}"/>' for y in range(40, 300, 40))}</g>
  <line x1="20" y1="268" x2="500" y2="268" stroke="#9fbac4" stroke-width="3"/>
  <polygon points="{tail}" fill="#c8140e"/>
  <g fill="#ff9a2e" opacity="0.8">{dots}</g>
  <circle cx="458" cy="224" r="44" fill="#d4170f"/>
  <clipPath id="ball"><circle cx="458" cy="224" r="44"/></clipPath>
  <rect x="410" y="232" width="96" height="13" fill="#f2eee4" clip-path="url(#ball)"/>
  <circle cx="444" cy="212" r="14" fill="#a40f0a" opacity="0.25"/>
  <ellipse cx="470" cy="208" rx="10" ry="13" fill="#ffffff"/><ellipse cx="492" cy="208" rx="9" ry="13" fill="#ffffff"/>
  <circle cx="475" cy="210" r="5.5" fill="#06222e"/><circle cx="496" cy="210" r="5.5" fill="#06222e"/>
  <circle cx="473" cy="207" r="1.8" fill="#ffffff"/><circle cx="494" cy="207" r="1.8" fill="#ffffff"/>
  <g stroke="#2a0705" stroke-width="3.5" stroke-linecap="round"><line x1="462" y1="191" x2="477" y2="189"/><line x1="486" y1="189" x2="499" y2="191"/></g>
  <circle cx="458" cy="224" r="54" fill="none" stroke="#ff2e7e" stroke-width="3"/>
</svg>"""


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--build", default="build")
    ap.add_argument("--out", default="site")
    a = ap.parse_args()
    lessons = json.load(open(os.path.join(a.build, "narration.json"), encoding="utf-8"))
    videos = {}
    vpath = os.path.join(a.out, "lessons.json")
    if os.path.exists(vpath):
        videos = {v["id"]: v for v in json.load(open(vpath, encoding="utf-8"))}
    draft = len(videos) < len(lessons)
    nav = "".join(f'<a href="#{esc(l["id"])}">{esc(l.get("title", l["id"]).split(":")[0])}</a>' for l in lessons)
    missing = "".join(f"<li><b>{esc(b)}.</b> {esc(n)}</li>" for b, n in MISSING)
    keys = "".join(f"<div><kbd>{esc(k)}</kbd><span>{esc(v)}</span></div>" for k, v in KEYS)
    body = "".join(lesson_html(l, videos.get(l["id"])) for l in lessons)
    total = sum(v["seconds"] for v in videos.values())
    length = f"{round(total / 60)} minutes of narrated video" if videos else "five narrated lessons"
    note = ('<p class="note">Draft: the written course is complete; the lesson videos are recorded next, '
            'on the RTX PC that runs ovRig.</p>' if draft else "")
    page = f"""<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Animate a ball with a tail in ovRig</title>
<meta name="claude:search" content="A narrated animation course for ovRig, a standalone USD animation and rigging app. Five lessons animate a ball with a tail hopping across the floor and skidding to a stop: block the hops with keys typed in the avar panel, sharpen the bounces and steady the travel in the graph editor, add squash, stretch and a lean, make the tail drag and follow through with the rotate gizmo, then offset the tail keys for overlap.">
<link rel="preconnect" href="https://fonts.googleapis.com">
<link href="https://fonts.googleapis.com/css2?family=Space+Grotesk:wght@500;600&family=Inter:wght@400;600&display=swap" rel="stylesheet">
<style>
:root{{color-scheme:light dark;--bg:light-dark(#dff1f7,#06222e);--ink:light-dark(#06222e,#dff1f7);--soft:light-dark(#4b6570,#9fbac4);--card:light-dark(#ffffff,#0c3242);--line:light-dark(#b9d8e3,#174a5e);--hot:#ff2e7e}}
:root[data-theme=light]{{color-scheme:light}}:root[data-theme=dark]{{color-scheme:dark}}
*{{box-sizing:border-box;min-width:0}}
body{{margin:0;background:var(--bg);color:var(--ink);font:16px/1.55 Inter,system-ui,sans-serif;overflow-x:clip}}
h1,h2,h3{{font-family:"Space Grotesk",Inter,sans-serif;font-weight:600;line-height:1.08;margin:0 0 .4em}}
h1{{font-size:clamp(34px,5vw,52px)}}h2{{font-size:clamp(26px,3.4vw,36px)}}h3{{font-size:18px}}
main,header>div,footer{{max-width:1240px;margin:0 auto;padding:0 20px}}
header{{background:var(--ink);color:var(--bg);padding:44px 0 36px}}
header p{{font-size:18px;max-width:62ch;margin:.4em 0}}header .note{{color:var(--hot);font-size:15px}}
.hero{{display:grid;grid-template-columns:minmax(0,1.1fr) minmax(0,1fr);gap:28px;align-items:center}}
@media(max-width:820px){{.hero,.two{{grid-template-columns:minmax(0,1fr)!important}}}}
svg.tl{{width:100%;height:auto;display:block}}
nav{{position:sticky;top:0;z-index:2;background:var(--bg);border-bottom:1px solid var(--line)}}
nav .scroll{{display:flex;gap:6px;max-width:1240px;margin:0 auto;padding:8px 16px;overflow-x:auto}}
nav a{{flex:none;color:var(--ink);text-decoration:none;padding:10px 12px;border-radius:8px;font-weight:600;font-size:15px}}
nav a:hover,nav a:focus-visible{{background:var(--card);outline:2px solid var(--hot)}}
section{{padding:44px 0;border-bottom:1px solid var(--line)}}
.sum{{color:var(--soft);font-size:18px;margin-top:0}}
.two{{display:grid;grid-template-columns:minmax(0,1.25fr) minmax(0,1fr);gap:28px;align-items:start}}
video{{width:100%;border-radius:10px;background:#000;display:block}}
.len{{color:var(--soft);font-size:14px;margin:.4em 0}}
.todo{{aspect-ratio:16/9;border:2px dashed var(--line);border-radius:10px;display:grid;place-content:center;text-align:center;padding:20px;background:var(--card)}}
ol.say{{padding-left:1.3em;margin:0}}ol.say li{{margin:0 0 .7em}}
table{{width:100%;border-collapse:collapse;background:var(--card);border-radius:10px;overflow:hidden}}
th,td{{text-align:left;padding:10px 12px;border-bottom:1px solid var(--line);vertical-align:top}}
th{{font-family:"Space Grotesk",sans-serif}}td:nth-child(2){{font-weight:600}}td:nth-child(3){{color:var(--soft)}}
.keys{{display:grid;grid-template-columns:repeat(auto-fill,minmax(210px,1fr));gap:10px}}
.keys div{{display:flex;gap:12px;align-items:center;background:var(--card);padding:10px 12px;border-radius:8px}}
kbd{{font:600 14px "Space Grotesk",sans-serif;background:var(--ink);color:var(--bg);padding:4px 8px;border-radius:6px;white-space:nowrap}}
ul.miss li{{margin-bottom:.6em}}code{{overflow-wrap:anywhere;background:var(--card);padding:2px 5px;border-radius:4px}}
footer{{padding:28px 20px 48px;color:var(--soft);font-size:14px}}
@media(max-width:600px){{table{{font-size:13px}}.stack thead{{display:none}}.stack tr{{display:grid;padding-block:10px}}.stack td{{display:flow-root;border:0;padding:3px 0;padding-inline-start:8em;text-align:start}}.stack td::before{{content:attr(data-l);float:inline-start;width:7.5em;margin-inline-start:-8em;white-space:normal;font-weight:400;color:var(--soft)}}}}
</style></head><body>
<header><div class="hero">
 <div><h1>Animate a ball with a tail in ovRig</h1>
 <p>Make a ball crouch, hop across the floor, bounce and skid to a stop, then give it a big, swooping tail that drags behind it and, when the ball stops, keeps going and flips over its back, in {length}. Block the hops with keys typed in the avar panel, sharpen the bounces and steady the travel in the graph editor, add squash, stretch and a lean, turn the tail with the rotate gizmo and offset its keys so every swing rolls down to the tip. It's told by an animator new to ovRig, learning it as they go.</p>
 <p>The rigged ball comes in the starter file: a circle that moves it, a diamond that squashes it, and a circle on each of the four pieces of its tail. It's the classic ball with a tail: a glossy red rubber ball with a white band and big eyes, and a long red tail, pinched thin where it leaves the ball, that swells out fatter than the ball and tapers to a fine point. Nothing in it is animated.</p>{note}</div>
 {hero()}
</div></header>
<nav><div class="scroll"><a href="#setup">Setup</a>{nav}<a href="#keys">Keys</a><a href="#missing">Not yet in ovRig</a></div></nav>
<main>
<section id="setup"><h2>Open the ball</h2>
<p>The course comes with a starter shot in the <code>ovrig/ball-tail-tutorial</code> branch of ovRig. Copy <code>tutorial/balltail/starter</code> somewhere to work in, so the starter stays clean, and open the copy in ovRig's Animate workspace:</p>
<p><code>ovrig --layer BallTailShot.usda --workspace animate</code></p>
<p>The shot runs from frame 1 to 70 at 24 frames a second, with Y up. The ball sits on a wide floor in front of a wall, facing you and glancing right, the way it will hop, with its tail pointing left. Its controls are Ball, which moves it; Squash, inside Ball, which squashes and stretches the body and eyes; and Tail1 to Tail4, each inside the one before, from the root of the tail to its tip.</p></section>
{body}
<section id="keys"><h2>The keys you used</h2><div class="keys">{keys}</div></section>
<section id="missing"><h2>Not yet in ovRig</h2><ul class="miss">{missing}</ul></section>
</main>
<footer>Based on ovRig's ovrig/ball-tail-tutorial branch (21 December 2026).</footer>
</body></html>"""
    os.makedirs(a.out, exist_ok=True)
    with open(os.path.join(a.out, "index.html"), "w", encoding="utf-8") as f:
        f.write(page)
    print(os.path.join(a.out, "index.html"), "draft" if draft else "with videos")


if __name__ == "__main__":
    main()
