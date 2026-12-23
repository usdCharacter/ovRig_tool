#!/usr/bin/env python3
"""Builds one narrated MP4 per lesson from the frames ovRig saved.

    python tools/assemble.py --frames D:/ovrig_frames --build build \
        --voice build/voice --out site

Needs Pillow and ffmpeg on PATH. For each lesson it draws the pointer, a ring
while a button is down and the key captions onto the frames, plays them at 30
frames a second, fits the steps after each narration cue to its words (see
lesson()), and lays the cues' audio at their frames.
Writes OUT/<lesson>.mp4, OUT/<lesson>.jpg (a poster) and OUT/lessons.json.

    --steps   writes each step in words in a box at the bottom left (the
              track's `step`, see expand.py), a card's names and numbers
              (`card:`) and "4x speed" over sped-up parts
    --zoom    moves in on what the pointer does (presses, drags, typing,
              menus), so the names and values there are big enough to read
              on a small screen; never over sped-up parts or playback
    --max-mb  encodes again, a step smaller each time, until the file is
              under this many megabytes (a page takes files to 32 MiB)
"""
import argparse
import array
import bisect
import json
import math
import os
import shutil
import subprocess
import sys
import wave

from PIL import Image, ImageDraw, ImageFont

FPS = 30
RATE = 48000
GAP = 0.45            # seconds of quiet after each cue
MAX_SLOW = 2.0        # how much slower than recorded a cue's steps may play
LEAD = 0.5            # share of a cue's spare time spent before its steps
TIMELINE_HEIGHT = 96  # ovrig-app's TIMELINE_HEIGHT
# --zoom: what the pointer does, and where it is, stays in a view this much
# of the frame's width round it, at most ZOOM_MAX times closer; a view
# hardly closer than the whole frame (under ZOOM_MIN) shows the whole frame.
ZOOM_MAX = 1.75
ZOOM_MIN = 1.12
MARGIN = 0.16
REACH = 1.2           # seconds either side of a frame whose actions it frames
BRIDGE = 3.5          # actions closer than this keep the view in between
SMOOTH = 0.35         # seconds: how gently the view moves
# --steps: the step's words at the bottom left, or under the title when the
# pointer passes there; shown STEP_HOLD seconds, or while the step is done.
STEP_TOP = 86
STEP_HOLD = 6.0
# A card's names and numbers go in a box over the picture, which stays its
# full size all the time (a picture that shrank to make room read as a zoom
# out and back in): at the bottom left above the timeline, or under the
# title while the pointer works down there. It takes at most CARD_MAX_H of
# the frame's height.
CARD_PAD = 14
CARD_GAP = 40
CARD_MAX_H = 0.26


def font(size):
    for name in ("segoeui.ttf", "arial.ttf", "DejaVuSans.ttf"):
        try:
            return ImageFont.truetype(name, size)
        except OSError:
            pass
    return ImageFont.load_default()


def to_pcm(src, dst):
    subprocess.run(["ffmpeg", "-loglevel", "error", "-y", "-i", src, "-ac", "1",
                    "-ar", str(RATE), "-sample_fmt", "s16", dst], check=True)
    with wave.open(dst) as w:
        return array.array("h", w.readframes(w.getnframes()))


def base_frame(src, rec, small):
    """The saved frame with the pointer, its ring and held keys drawn on:
    what --zoom moves in on."""
    # A run can keep its frames as lossless PNG beside the PPM names the
    # track gives (a tenth of the space): the same pixels either way.
    if not os.path.exists(src) and src.endswith(".ppm"):
        src = src[:-4] + ".png"
    im = Image.open(src).convert("RGB")
    w, h = im.size
    # yuv420p needs an even width and height: a 1125-row window loses its last row.
    if w % 2 or h % 2:
        im = im.crop((0, 0, w - w % 2, h - h % 2))
    view_h = h - TIMELINE_HEIGHT
    d = ImageDraw.Draw(im, "RGBA")
    cur = rec.get("cursor")
    if cur:
        x, y = cur[0] * w, cur[1] * view_h
        if rec.get("down"):
            colour = (90, 200, 255, 230) if "middle" in rec.get("mods", []) else (255, 214, 90, 230)
            d.ellipse([x - 22, y - 22, x + 22, y + 22], outline=colour, width=4)
            mods = [m.capitalize() for m in rec.get("mods", []) if m != "middle"]
            if "middle" in rec.get("mods", []):
                mods.append("Middle drag")
            if mods:
                d.text((x + 26, y + 10), " + ".join(mods), font=small, fill=colour)
        arrow = [(0, 0), (0, 26), (7, 20), (12, 31), (17, 29), (12, 18), (21, 18)]
        pts = [(x + px, y + py) for px, py in arrow]
        d.polygon(pts, fill=(255, 255, 255, 255), outline=(0, 0, 0, 255))
    return im


def fitted(d, text, size, room):
    """A font no bigger than `size` in which `text` fits `room` pixels."""
    f = font(size)
    while size > 18 and d.textlength(text, font=f) > room:
        size -= 2
        f = font(size)
    return f


def step_box(text, step_font, size, top):
    """Where a step's words go: their font and box, at the bottom left, or
    with `top` under the title, where the pointer is not."""
    d = ImageDraw.Draw(Image.new("RGB", (8, 8)))
    w, h = size
    f = fitted(d, text, step_font.size, w - 96)
    tw = d.textlength(text, font=f)
    y0 = STEP_TOP if top else h - TIMELINE_HEIGHT - 162
    return f, (24, y0, 24 + tw + 40, y0 + f.size + 26)


def card_lines(card, card_font, room, room_h):
    """A card's heading and rows of cells (split by ;), with each column's
    width, in a font no bigger than card_font that fits `room` across and
    `room_h` down: the card's box holds them."""
    d = ImageDraw.Draw(Image.new("RGB", (8, 8)))
    rows = [[c.strip() for c in line.split(";")] for line in card[1:]]
    cols = max((len(r) for r in rows), default=0)
    size = card_font.size
    while True:
        f = card_font if size == card_font.size else font(size)
        widths = [max((d.textlength(r[c], font=f) for r in rows if c < len(r)), default=0)
                  for c in range(cols)]
        across = max(sum(widths) + CARD_GAP * max(0, cols - 1), d.textlength(card[0], font=f))
        box_h = CARD_PAD * 2 + (size + 12) * (len(rows) + 1)
        if (across <= room and box_h <= room_h) or size <= 18:
            return f, rows, widths, box_h
        size -= 1


def card_box(card, card_font, size, top):
    """Where a card goes over the picture: its font, rows, column widths and
    box, at the bottom left above the timeline, or with `top` under the
    title, where the pointer is not."""
    w, h = size
    f, rows, widths, box_h = card_lines(card, card_font, w - 48 - 2 * CARD_PAD, round(h * CARD_MAX_H))
    d = ImageDraw.Draw(Image.new("RGB", (8, 8)))
    across = max(sum(widths) + CARD_GAP * max(0, len(widths) - 1), d.textlength(card[0], font=f))
    y0 = STEP_TOP if top else h - TIMELINE_HEIGHT - 16 - box_h
    return f, rows, widths, (24, y0, 24 + across + 2 * CARD_PAD, y0 + box_h)


def overlay(im, rec, title, card, fonts, steps, card_top, step_top):
    """The words over the frame, after any zoom: the title, the key
    caption, and with --steps the step, the card and the speed. A card is a
    box over the full-size picture (see card_box)."""
    big, step_font, card_font = fonts
    w, h = im.size
    d = ImageDraw.Draw(im, "RGBA")
    caption_y = h - TIMELINE_HEIGHT - 86
    if title:
        d.rounded_rectangle([24, 20, 24 + d.textlength(title, font=big) + 32, 74],
                            12, fill=(10, 12, 16, 200))
        d.text((40, 28), title, font=big, fill=(255, 255, 255, 255))
    if steps and card:
        f, rows, widths, box = card_box(card, card_font, (w, h), card_top)
        d.rounded_rectangle(box, 14, fill=(10, 12, 16, 215))
        line = f.size + 12
        x0, y0 = box[0] + CARD_PAD, box[1] + CARD_PAD
        d.text((x0, y0), card[0], font=f, fill=(255, 214, 90, 255))
        for n, r in enumerate(rows):
            x = x0
            for c, cell in enumerate(r):
                d.text((x, y0 + line * (n + 1)), cell, font=f,
                       fill=(255, 255, 255, 255) if c == 0 else (205, 220, 235, 255))
                x += widths[c] + CARD_GAP
        if not card_top:
            caption_y = box[1] - 70
    elif steps and rec.get("step"):
        text = rec["step"].replace(" > ", " \u203a ")
        f, box = step_box(text, step_font, (w, h), step_top)
        d.rounded_rectangle(box, 14, fill=(10, 12, 16, 222))
        d.text((box[0] + 20, box[1] + 10), text, font=f, fill=(255, 255, 255, 255))
    if steps and rec.get("speed"):
        text = f"{rec['speed']}x speed"
        tw = d.textlength(text, font=big)
        # At the top in the middle.
        x0 = (w - tw) / 2 - 20
        d.rounded_rectangle([x0, 16, x0 + tw + 40, 70], 12, fill=(10, 12, 16, 215))
        d.text((x0 + 20, 24), text, font=big, fill=(255, 214, 90, 255))
    if rec.get("caption") and not (steps and rec.get("speed") and rec["caption"].endswith("x speed")):
        text = rec["caption"]
        tw = d.textlength(text, font=big)
        x0 = (w - tw) / 2 - 22
        d.rounded_rectangle([x0, caption_y, x0 + tw + 44, caption_y + 56], 14, fill=(10, 12, 16, 215))
        d.text((x0 + 22, caption_y + 8), text, font=big, fill=(255, 214, 90, 255))
    return im


def step_places(frames, at, shown, size, step_font):
    """--steps: for each output frame, whether its step's words show, and
    whether at the top. A step shows while it is done and STEP_HOLD seconds
    after it starts, not through all the talk that follows it; and goes
    under the title for all its time if the pointer, where the frame shows
    it, would pass under the words at the bottom left."""
    w, h = size
    view_h = h - TIMELINE_HEIGHT
    show, top = [False] * len(at), [False] * len(at)
    k = 0
    while k < len(at):
        def words(j):
            rec = frames[at[j]]
            return None if rec.get("still") else rec.get("step")

        text = words(k)
        end = k
        while end < len(at) and words(end) == text:
            end += 1
        if text:
            acts = [j for j in range(k, end) if frames[at[j]].get("act")]
            last = max(k + int(STEP_HOLD * FPS), (acts[-1] + int(1.5 * FPS)) if acts else 0)
            spots = []
            for j in range(k, min(end, last)):
                cur = frames[at[j]].get("cursor")
                if cur:
                    cx, cy, vw = shown[j]
                    z = w / vw
                    spots.append(((cur[0] * w - cx) * z + w / 2, (cur[1] * view_h - cy) * z + h / 2))
            label = text.replace(" > ", " \u203a ")

            def under(on_top):
                _, (x0, y0, x1, y1) = step_box(label, step_font, size, on_top)
                return sum(1 for x, y in spots if x0 - 30 <= x <= x1 + 30 and y0 - 30 <= y <= y1 + 30)

            low = under(False)
            up = low > 0 and under(True) < low
            for j in range(k, min(end, last)):
                show[j], top[j] = True, up
        k = end
    return show, top


def card_places(frames, at, shown, size, cards, card_font):
    """--steps: for each output frame, whether its card goes under the
    title: it does for all of a card's time if the pointer, where the frame
    shows it, passes under the card at the bottom less often there."""
    w, h = size
    view_h = h - TIMELINE_HEIGHT
    top = [False] * len(at)
    k = 0
    while k < len(at):
        index = frames[at[k]].get("card")
        end = k
        while end < len(at) and frames[at[end]].get("card") == index:
            end += 1
        if index is not None and index < len(cards):
            spots = []
            for j in range(k, end):
                cur = frames[at[j]].get("cursor")
                if cur:
                    cx, cy, vw = shown[j]
                    z = w / vw
                    spots.append(((cur[0] * w - cx) * z + w / 2, (cur[1] * view_h - cy) * z + h / 2))

            def under(on_top):
                x0, y0, x1, y1 = card_box(cards[index], card_font, size, on_top)[3]
                return sum(1 for x, y in spots if x0 - 30 <= x <= x1 + 30 and y0 - 30 <= y <= y1 + 30)

            low = under(False)
            up = low > 0 and under(True) < low
            for j in range(k, end):
                top[j] = up
        k = end
    return top


def views(frames, starts, durations, size, total):
    """--zoom: the part of the frame each output frame shows, as its middle
    and width, moving gently. It holds what the pointer does within REACH
    seconds, and the pointer, with MARGIN round them; between actions up
    to BRIDGE seconds apart it stays close; else, and over sped-up parts
    and playback, it shows the whole frame."""
    w, h = size
    view_h = h - TIMELINE_HEIGHT
    whole = (w / 2, h / 2, float(w))

    def at(rec):
        c = rec.get("cursor")
        return (c[0] * w, c[1] * view_h) if c else None

    acts = []
    for i, rec in enumerate(frames):
        if rec.get("act") and not rec.get("still") and at(rec):
            acts.append((starts[i] + durations[i] / 2, at(rec)))
    times = [t for t, _ in acts]

    def frame_of(points):
        xs, ys = [p[0] for p in points], [p[1] for p in points]
        m = MARGIN * w
        vw = max(max(xs) - min(xs) + 2 * m, (max(ys) - min(ys) + 2 * m) * w / h, w / ZOOM_MAX)
        if vw > w / ZOOM_MIN:
            return whole
        cx = min(max((max(xs) + min(xs)) / 2, vw / 2), w - vw / 2)
        vh = vw * h / w
        cy = min(max((max(ys) + min(ys)) / 2, vh / 2), h - vh / 2)
        return (cx, cy, vw)

    count = int(math.ceil(total * FPS))
    target = []
    for k in range(count):
        t = (k + 0.5) / FPS
        i = max(0, bisect.bisect_right(starts, t) - 1)
        rec = frames[min(i, len(frames) - 1)]
        if rec.get("still") or t < 2.0:
            target.append(whole)
            continue
        lo, hi = bisect.bisect_left(times, t - REACH), bisect.bisect_right(times, t + REACH)
        near = [p for _, p in acts[lo:hi]]
        if not near:
            before = lo - 1 if lo > 0 else None
            after = hi if hi < len(acts) else None
            if before is None or after is None or times[after] - times[before] > BRIDGE:
                target.append(whole)
                continue
            near = [acts[before][1], acts[after][1]]
        here = at(rec)
        target.append(frame_of(near + ([here] if here else [])))
    # Eased both ways, so the view starts to move a little before an action
    # and comes to rest without a jolt.
    a = 1.0 - math.exp(-1.0 / (FPS * SMOOTH))
    out = list(target)
    for rng in (range(1, count), range(count - 2, -1, -1)):
        for k in rng:
            prev = out[k - 1] if rng.step == 1 else out[k + 1]
            out[k] = tuple(p + (q - p) * a for p, q in zip(prev, out[k]))
    smooth = []
    for k, (cx, cy, vw) in enumerate(out):
        if target[k] == whole and frames[min(max(0, bisect.bisect_right(starts, (k + 0.5) / FPS) - 1),
                                              len(frames) - 1)].get("still"):
            smooth.append(whole)      # playback is never zoomed, not even easing out
            continue
        vw = min(float(w), vw)
        vh = vw * h / w
        smooth.append((min(max(cx, vw / 2), w - vw / 2), min(max(cy, vh / 2), h - vh / 2), vw))
    return smooth


def lesson(seg, frames, meta, a):
    work = os.path.join(a.build, "work", seg)
    os.makedirs(work, exist_ok=True)
    big, small = font(30), font(22)
    title = meta.get("title", seg)
    durations = [1.0 / FPS] * len(frames)
    # Narration: where each cue starts, and how long it is.
    marks = {c["id"]: c.get("at") for c in meta.get("cues", [])}
    cues = []
    for i, rec in enumerate(frames):
        for cue in rec.get("cues", []):
            src = os.path.join(a.voice, cue + ".wav")
            if not os.path.exists(src):
                sys.exit(f"missing narration {src}: run narrate.py first")
            pcm = to_pcm(src, os.path.join(work, cue + ".pcm.wav"))
            cues.append([i, pcm, marks.get(cue)])
    # Cues on one frame (two say: lines with nothing between) play one after
    # the other, so treat them as one. A cue's mark (its ^, see expand.py)
    # becomes the seconds into the voice at which its steps should start.
    merged = []
    for at, pcm, mark in cues:
        if merged and merged[-1][0] == at:
            merged[-1][1].extend(array.array("h", bytes(2 * int(GAP * RATE))))
            offset = len(merged[-1][1]) / RATE
            merged[-1][1].extend(pcm)
        else:
            merged.append([at, array.array("h", pcm), None])
            offset = 0.0
        if mark is not None and merged[-1][2] is None:
            merged[-1][2] = offset + mark * len(pcm) / RATE
    cues = merged
    # Fit the steps after each cue to its words, so the screen shows what the
    # voice says while it says it. A cue's steps run until the next cue.
    # When the words take longer than the steps, first slow the steps (up to
    # MAX_SLOW times, which keeps a drag readable), then start them a little
    # after the voice (LEAD of the spare time, so "press W" is heard as W is
    # pressed), and hold the last frame for the rest.
    leads = [0.0] * len(cues)
    for n, (at, pcm, mark) in enumerate(cues):
        end = cues[n + 1][0] if n + 1 < len(cues) else len(frames)
        speech = len(pcm) / RATE
        need = speech + GAP
        have = sum(durations[at:end])
        slow = min(MAX_SLOW, need / have) if have < need else 1.0
        for i in range(at, end):
            durations[i] *= slow
        spare = max(0.0, need - have * slow)
        if at > 0:
            if mark is not None:
                # The steps start on the marked word: the voice starts that
                # much sooner, and any time that was spare is used up first.
                leads[n] = mark
            else:
                leads[n] = min(LEAD * spare, 0.4 * speech)
            durations[at - 1] += leads[n]
        durations[end - 1] += max(0.0, spare - leads[n])
    # Audio, laid at the cue times.
    starts = [0.0] * len(frames)
    for i in range(1, len(frames)):
        starts[i] = starts[i - 1] + durations[i - 1]
    total = sum(durations) + 0.5
    track = array.array("h", bytes(2 * int(total * RATE)))
    for n, (at, pcm, _) in enumerate(cues):
        start = int((starts[at] - leads[n]) * RATE)
        for k, s in enumerate(pcm):
            if start + k < len(track):
                track[start + k] = s
    audio = os.path.join(work, "voice.wav")
    with wave.open(audio, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(RATE)
        w.writeframes(track.tobytes())
    # Frames, drawn, 30 a second, straight into the encoder.
    first = base_frame(os.path.join(a.frames, frames[0]["file"]), frames[0], small)
    size = first.size
    count = int(math.ceil(total * FPS))
    shown = views(frames, starts, durations, size, total) if a.zoom else [(size[0] / 2, size[1] / 2, float(size[0]))] * count
    cards = meta.get("cards", [])
    fonts = (big, font(36), font(28))
    out = os.path.join(a.out, seg + ".mp4")
    poster = os.path.join(a.out, seg + ".jpg")
    encoder = subprocess.Popen([
        "ffmpeg", "-loglevel", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgb24",
        "-s", f"{size[0]}x{size[1]}", "-r", str(FPS), "-i", "-", "-i", audio,
        "-vf", "format=yuv420p", "-c:v", "libx264", "-crf", str(a.crf),
        "-preset", "slow", "-c:a", "aac", "-b:a", "128k", "-movflags", "+faststart",
        "-shortest", out], stdin=subprocess.PIPE)
    at = [min(len(frames) - 1, max(0, bisect.bisect_right(starts, (k + 0.5) / FPS) - 1)) for k in range(count)]
    if a.steps:
        step_show, step_top = step_places(frames, at, shown, size, fonts[1])
        card_top = card_places(frames, at, shown, size, cards, fonts[2])
    else:
        step_show, step_top, card_top = [False] * count, [False] * count, [False] * count
    held, base, last_key, last_bytes = None, None, None, None
    for k in range(count):
        t = (k + 0.5) / FPS
        i = at[k]
        rec = frames[i]
        if held != i:
            base, held = base_frame(os.path.join(a.frames, rec["file"]), rec, small), i
        cx, cy, vw = shown[k]
        show_title = title if t < 2.0 else None
        card = cards[rec["card"]] if rec.get("card") is not None and rec["card"] < len(cards) else None
        key = (i, round(cx * 2), round(cy * 2), round(vw * 2), show_title is None,
               card_top[k], step_show[k], step_top[k])
        if key != last_key:
            if vw >= size[0] - 0.5:
                im = base.copy()
            else:
                vh = vw * size[1] / size[0]
                im = base.resize(size, Image.BICUBIC, box=(cx - vw / 2, cy - vh / 2, cx + vw / 2, cy + vh / 2))
            shown_rec = rec if step_show[k] else {**rec, "step": None}
            im = overlay(im, shown_rec, show_title, card, fonts, a.steps, card_top[k], step_top[k])
            last_key, last_bytes = key, im.tobytes()
        if k == min(count - 1, 3 * FPS):
            # The poster is the picture at 3 s, whether or not it changed there.
            Image.frombytes("RGB", size, last_bytes).save(poster, quality=92)
        encoder.stdin.write(last_bytes)
    encoder.stdin.close()
    if encoder.wait():
        sys.exit(f"ffmpeg failed on {seg}")
    crf = a.crf
    while a.max_mb and os.path.getsize(out) / 1e6 > a.max_mb and crf < 40:
        # Over the page's limit: the same video a little smaller.
        crf += 2
        smaller = out[:-4] + ".smaller.mp4"
        subprocess.run(["ffmpeg", "-loglevel", "error", "-y", "-i", out, "-c:v", "libx264",
                        "-crf", str(crf), "-preset", "slow", "-c:a", "copy",
                        "-movflags", "+faststart", smaller], check=True)
        os.replace(smaller, out)
    size = os.path.getsize(out) / 1e6
    print(f"{out}: {total:.1f} s, {size:.1f} MB")
    return {"id": seg, "video": seg + ".mp4", "poster": seg + ".jpg",
            "seconds": round(total, 1), **{k: meta.get(k, "") for k in ("title", "summary")},
            "cues": meta["cues"]}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--frames", required=True)
    ap.add_argument("--build", default="build")
    ap.add_argument("--voice", default="build/voice")
    ap.add_argument("--out", default="site")
    ap.add_argument("--crf", type=int, default=22)
    ap.add_argument("--steps", action="store_true", help="write each step, card and speed on screen")
    ap.add_argument("--zoom", action="store_true", help="move in on what the pointer does")
    ap.add_argument("--max-mb", type=float, default=0, help="encode again until under this size")
    ap.add_argument("--only", default="", help="one lesson id")
    a = ap.parse_args()
    if not shutil.which("ffmpeg"):
        sys.exit("ffmpeg is not on PATH")
    track = json.load(open(os.path.join(a.build, "track.json"), encoding="utf-8"))
    metas = {m["id"]: m for m in json.load(open(os.path.join(a.build, "narration.json"), encoding="utf-8"))}
    os.makedirs(a.out, exist_ok=True)
    done = []
    for seg, frames in track.items():
        if a.only and seg != a.only:
            continue
        done.append(lesson(seg, frames, metas[seg], a))
    # With --only, keep the other lessons already listed.
    listed = os.path.join(a.out, "lessons.json")
    if a.only and os.path.exists(listed):
        redone = {d["id"]: d for d in done}
        done = [redone.pop(d["id"], d) for d in json.load(open(listed, encoding="utf-8"))]
        done += list(redone.values())
    json.dump(done, open(listed, "w", encoding="utf-8"), indent=1)


if __name__ == "__main__":
    main()
