#!/usr/bin/env python3
"""Writes the rigging course's page, OUT/index.html, from the storyboards'
narration and, once assemble.py has run, the lesson videos over it, each
as wide as the page so the node graph's names and pins can be read.

    python tutorial/rigging/tools/make_page.py --build tutorial/rigging/build --out tutorial/rigging/site

Without OUT/lessons.json the page shows the lessons with their narration and
a note where each video will go, so it can be published as a draft. It looks
like the animation course's page (tutorial/tools/make_page.py).

Under each video are the lesson's written steps, the same words the video
shows at the bottom left (BUILD/track.json, see expand.py), with the names
and numbers of the parts it speeds through, so every step can be followed
at the reader's own pace.
"""
import argparse
import html
import json
import os

MISSING = [
    ("Modelling", "ovRig rigs and animates; it doesn't build geometry. Both kinds of cord come with the starter file: the round tubes you see, and one flat strip inside each for the cloth to simulate. Wrap ties the tubes to the strips."),
    ("Wiring across folders", "The node graph wires the nodes inside one folder. To wire to something that lives elsewhere, bring it in as a guest, as the lessons do with every joint."),
    ("Copying a chain", "The node graph has no copy and paste yet. For the fingers that's no loss: one finger is built once as a class, and each finger is made from it with its own values."),
]
KEYS = [("Tab", "Make a node at the pointer"), ("Right-click", "Marking menu"),
        ("Enter", "Finish typing"), ("Shift + tap", "Add to the selection"),
        ("Ctrl + tap", "Take out of the selection"), ("F", "Frame the selection, or everything"),
        ("Backspace", "Clear a value before typing"), ("Home", "First frame"),
        ("Right arrow", "Step a frame"), ("Space", "Play and stop")]


def esc(s):
    return html.escape(s, quote=True)


def finishes(step, before):
    """Whether `step` is `before` carried on: a menu's row after the menu,
    a typed value after its field, the name typed after Tab, the new name
    typed after the double-click that opens the rename box."""
    if step.startswith(before) and step[len(before):len(before) + 1] in (" ", ":", ","):
        return True
    rename = " to rename it"
    if before.endswith(rename) and step.startswith(before[:-len(rename)] + ","):
        return True
    return before.startswith("Tab:") and step.startswith("Tab, type")


def written_steps(frames, cards):
    """The steps a lesson shows, in order, once each: a step that the next
    one finishes (a menu opened, then its row picked; a value tapped, then
    typed) is left to that one. A card stands for the steps it speeds by."""
    seq = []
    for rec in frames:
        if rec.get("card") is not None and rec["card"] < len(cards):
            item = ("card", rec["card"])
        elif rec.get("step"):
            item = ("step", rec["step"])
        else:
            continue
        if seq and seq[-1] == item:
            continue
        if seq and item[0] == "step" and seq[-1][0] == "step" and finishes(item[1], seq[-1][1]):
            seq[-1] = item
            continue
        seq.append(item)
    out = []
    for kind, what in seq:
        if kind == "step":
            shown = esc(what.replace(" > ", " \u203a "))
            out.append(f"<li>{shown}</li>")
            continue
        card = cards[what]
        rows = "".join("<tr>" + "".join(f"<td>{esc(c.strip())}</td>" for c in line.split(";")) + "</tr>"
                       for line in card[1:])
        out.append(f'<li class="card"><b>{esc(card[0])}</b><table class="vals"><tbody>{rows}</tbody></table></li>')
    return out


def lesson_html(lesson, video, frames):
    cues = "".join(f"<li>{esc(c['text'])}</li>" for c in lesson["cues"])
    steps = written_steps(frames, lesson.get("cards", []))
    written = (f'<details class="steps"><summary>Written steps ({len(steps)})</summary>'
               f'<ol>{"".join(steps)}</ol></details>') if steps else ""
    if video:
        media = (f'<video controls preload="metadata" playsinline poster="{esc(video["poster"])}" '
                 f'src="{esc(video["video"])}"></video>'
                 f'<p class="len">{video["seconds"]:.0f} seconds, narrated. Each step is written at the '
                 f'bottom left as it happens. Watch full screen to read the names and values; on a '
                 f'phone, turn it sideways.</p>')
    else:
        media = ('<div class="todo"><b>Video to come.</b> It is recorded from the real app '
                 'on the RTX PC and narrated there, from the script on the right.</div>')
    return f"""
<section class="lesson" id="{esc(lesson['id'])}">
  <h2>{esc(lesson.get('title', lesson['id']))}</h2>
  <p class="sum">{esc(lesson.get('summary', ''))}</p>
  <div class="two">
    <div class="media">{media}{written}</div>
    <div><h3>Narration</h3><ol class="say">{cues}</ol></div>
  </div>
</section>"""


def hero():
    """An arm of three bones with a control ring at each joint, and a cord
    hanging from two jacks."""
    joints = [(70, 90), (230, 110), (380, 90), (470, 130)]
    bones = "".join(f'<line x1="{a[0]}" y1="{a[1]}" x2="{b[0]}" y2="{b[1]}"/>' for a, b in zip(joints, joints[1:]))
    rings = "".join(f'<ellipse cx="{x}" cy="{y}" rx="26" ry="10" transform="rotate(-70 {x} {y})"/>' for x, y in joints[:3])
    dots = "".join(f'<circle cx="{x}" cy="{y}" r="7"/>' for x, y in joints)
    return f"""<svg class="tl" viewBox="0 0 520 300" role="img" aria-label="An arm of three bones with a control ring at each joint and a cord hanging between two jacks">
  <rect x="0" y="0" width="520" height="300" rx="14" fill="#0c3242"/>
  <g stroke="#174a5e">{''.join(f'<line x1="0" y1="{y}" x2="520" y2="{y}"/>' for y in range(40, 300, 40))}</g>
  <path d="M150 112 C 160 250, 300 250, 310 106" fill="none" stroke="#ff2e7e" stroke-width="5"/>
  <g fill="#dff1f7"><rect x="142" y="100" width="16" height="12" rx="2"/><rect x="302" y="96" width="16" height="12" rx="2"/></g>
  <g stroke="#dff1f7" stroke-width="10" stroke-linecap="round">{bones}</g>
  <g fill="none" stroke="#ff2e7e" stroke-width="3">{rings}</g>
  <g fill="#06222e" stroke="#dff1f7" stroke-width="3">{dots}</g>
</svg>"""


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--build", default="build")
    ap.add_argument("--out", default="site")
    a = ap.parse_args()
    lessons = json.load(open(os.path.join(a.build, "narration.json"), encoding="utf-8"))
    tpath = os.path.join(a.build, "track.json")
    track = json.load(open(tpath, encoding="utf-8")) if os.path.exists(tpath) else {}
    videos = {}
    vpath = os.path.join(a.out, "lessons.json")
    if os.path.exists(vpath):
        videos = {v["id"]: v for v in json.load(open(vpath, encoding="utf-8"))}
    draft = len(videos) < len(lessons)
    nav = "".join(f'<a href="#{esc(l["id"])}">{esc(l.get("title", l["id"]).split(":")[0])}</a>' for l in lessons)
    missing = "".join(f"<li><b>{esc(b)}.</b> {esc(n)}</li>" for b, n in MISSING)
    keys = "".join(f"<div><kbd>{esc(k)}</kbd><span>{esc(v)}</span></div>" for k, v in KEYS)
    body = "".join(lesson_html(l, videos.get(l["id"]), track.get(l["id"], [])) for l in lessons)
    total = sum(v["seconds"] for v in videos.values())
    length = f"{round(total / 60)} minutes of narrated video" if videos else f"{len(lessons)} narrated lessons"
    note = ('<p class="note">Draft: the written course is complete; the lesson videos are recorded next, '
            'on the RTX PC that runs ovRig.</p>' if draft else "")
    page = f"""<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Rig a cyborg arm in ovRig</title>
<meta name="claude:search" content="A narrated rigging course for ovRig, a standalone USD animation and rigging app. Eight lessons rig a cyborg arm with controls and parent constraints in the node graph, keeping the geometry, the rig and the deformers in their own layers of one asset, mark the cord ends with geom subsets, try each matrix mover as it goes on, tune a cloth mover until the cords swing and settle naturally, wrap the round cords onto the cloth strips, give each control a touch group so a tap on the arm picks it, animate the arm, then reference the asset twice and mirror one copy to make a right and a left arm.">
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
.two{{display:grid;grid-template-columns:minmax(0,1fr);gap:18px;align-items:start}}
.two .say{{columns:2 360px;column-gap:36px}}.two .say li{{break-inside:avoid}}
video{{width:100%;border-radius:10px;background:#000;display:block}}
.len{{color:var(--soft);font-size:14px;margin:.4em 0}}
.todo{{aspect-ratio:16/9;border:2px dashed var(--line);border-radius:10px;display:grid;place-content:center;text-align:center;padding:20px;background:var(--card)}}
ol.say{{padding-left:1.3em;margin:0}}ol.say li{{margin:0 0 .7em}}
details.steps{{margin:14px 0 0;background:var(--card);border-radius:10px;padding:12px 16px}}
details.steps summary{{cursor:pointer;font:600 17px "Space Grotesk",sans-serif;padding:4px 0}}
details.steps ol{{padding-left:1.6em;margin:.6em 0 0}}details.steps li{{margin:0 0 .35em}}
details.steps li.card{{margin:.8em 0}}table.vals{{margin-top:.4em;font-size:14px}}table.vals td{{padding:6px 8px}}
@media(max-width:600px){{table.vals td{{display:block;border:0;padding:2px 0}}table.vals tr{{display:block;border-bottom:1px solid var(--line);padding:6px 0}}}}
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
 <div><h1>Rig a cyborg arm in ovRig</h1>
 <p>Build a whole rig in ovRig, step by step: controls and parent constraints for the arm and every finger, geom subsets for the cord ends, a demo of each mover as it goes on, cloth strips tuned until they settle, round cords wrapped onto them, the finished arm in motion, and the one asset referenced twice as a right and a left arm, in {length}. It's told by a rigger new to ovRig, learning it as they go.</p>
 <p>Everything is made with ovRig's own tools: the node graph, the outliner, Subsets, Wrap and the operators. The arm, its round cords and their flat strips come in the starter file; nothing in it is rigged.</p>{note}</div>
 {hero()}
</div></header>
<nav><div class="scroll"><a href="#setup">Setup</a>{nav}<a href="#keys">Keys</a><a href="#missing">Not yet in ovRig</a></div></nav>
<main>
<section id="setup"><h2>Open the cyborg arm</h2>
<p>The course comes with a starter file in the <code>ovrig/rigging-tutorial-kit</code> branch of ovRig. Copy <code>tutorial/rigging/starter</code> somewhere to work in, so the starter stays clean, and open the copy in ovRig's Rig: Graph workspace:</p>
<p><code>ovrig --layer CyborgArm_work.usda --workspace rig.graph</code></p>
<p>The starter is three files, one inside the next. <code>CyborgArm_work.usda</code> is the work file you open, for test poses, keys and anything you switch off to see past. It takes <code>CyborgArm.usda</code>, the asset a shot will reference, and the asset takes <code>CyborgArm_geo.usda</code>, the arm's geometry. Lesson 1 adds a rig layer to the asset and lesson 3 a deformer layer, so each kind of work has its own file.</p>
<p>The arm points along minus X with its palm down, in a neutral pose, in metres with Z up, and the shot runs from frame 1 to 120 at 24 frames a second. Its joints run from the socket through the shoulder, elbow and wrist to three knuckles on each finger and the thumb. The thirteen round cords are one mesh, CordTubes, and inside them is a second mesh, CordStrips: thirteen flat ribbons, one along each cable, already hanging where the cloth will settle them, with their modelled shape kept as the cloth's rest shape.</p></section>
{body}
<section id="keys"><h2>The keys you used</h2><div class="keys">{keys}</div></section>
<section id="missing"><h2>Not yet in ovRig</h2><ul class="miss">{missing}</ul></section>
</main>
<footer>Based on ovRig's ovrig/rigging-tutorial-kit branch (20 December 2026).</footer>
</body></html>"""
    os.makedirs(a.out, exist_ok=True)
    with open(os.path.join(a.out, "index.html"), "w", encoding="utf-8") as f:
        f.write(page)
    print(os.path.join(a.out, "index.html"), "draft" if draft else "with videos")


if __name__ == "__main__":
    main()
