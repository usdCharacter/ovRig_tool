#!/usr/bin/env python3
"""Builds one narrated MP4 per lesson from the frames ovRig saved.

    python tools/assemble.py --frames D:/ovrig_frames --build build \
        --voice build/voice --out site

Needs Pillow and ffmpeg on PATH. For each lesson it draws the pointer, a ring
while a button is down and the key captions onto the frames, plays them at 30
frames a second, fits the steps after each narration cue to its words (see
lesson()), and lays the cues' audio at their frames.
Writes OUT/<lesson>.mp4, OUT/<lesson>.jpg (a poster) and OUT/lessons.json.
"""
import argparse
import array
import json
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


def draw_frame(src, dst, rec, title, big, small):
    # A run can keep its frames as lossless PNG beside the PPM names the
    # track gives (a tenth of the space): the same pixels either way.
    if not os.path.exists(src) and src.endswith(".ppm"):
        src = src[:-4] + ".png"
    im = Image.open(src).convert("RGB")
    w, h = im.size
    view_h = h - TIMELINE_HEIGHT
    d = ImageDraw.Draw(im, "RGBA")
    if title:
        d.rounded_rectangle([24, 20, 24 + d.textlength(title, font=big) + 32, 74],
                            12, fill=(10, 12, 16, 200))
        d.text((40, 28), title, font=big, fill=(255, 255, 255, 255))
    if rec.get("caption"):
        text = rec["caption"]
        tw = d.textlength(text, font=big)
        x0, y0 = (w - tw) / 2 - 22, view_h - 86
        d.rounded_rectangle([x0, y0, x0 + tw + 44, y0 + 56], 14, fill=(10, 12, 16, 215))
        d.text((x0 + 22, y0 + 8), text, font=big, fill=(255, 214, 90, 255))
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
    im.save(dst, quality=92)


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
    # Frames, drawn.
    listing = []
    for i, rec in enumerate(frames):
        dst = os.path.join(work, f"f{i:05d}.jpg")
        if not os.path.exists(dst):
            show_title = title if i < 2 * FPS else None
            draw_frame(os.path.join(a.frames, rec["file"]), dst, rec, show_title, big, small)
        listing.append(f"file '{os.path.abspath(dst)}'\nduration {durations[i]:.5f}")
    listing.append(f"file '{os.path.abspath(dst)}'")
    concat = os.path.join(work, "frames.txt")
    open(concat, "w", encoding="utf-8").write("\n".join(listing) + "\n")
    # Audio, laid at the cue times.
    total = sum(durations) + 0.5
    track = array.array("h", bytes(2 * int(total * RATE)))
    for n, (at, pcm, _) in enumerate(cues):
        start = int((sum(durations[:at]) - leads[n]) * RATE)
        for k, s in enumerate(pcm):
            if start + k < len(track):
                track[start + k] = s
    audio = os.path.join(work, "voice.wav")
    with wave.open(audio, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(RATE)
        w.writeframes(track.tobytes())
    out = os.path.join(a.out, seg + ".mp4")
    subprocess.run([
        "ffmpeg", "-loglevel", "error", "-y", "-f", "concat", "-safe", "0", "-i", concat,
        # yuv420p needs an even width and height: a 1125-row window loses its last row.
        "-i", audio, "-vf", f"fps={FPS},crop=trunc(iw/2)*2:trunc(ih/2)*2:0:0,format=yuv420p",
        "-c:v", "libx264", "-crf", str(a.crf),
        "-preset", "slow", "-c:a", "aac", "-b:a", "128k", "-movflags", "+faststart",
        "-shortest", out], check=True)
    shutil.copy(os.path.join(work, f"f{min(len(frames) - 1, 3 * FPS):05d}.jpg"),
                os.path.join(a.out, seg + ".jpg"))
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
