#!/usr/bin/env python3
"""Copies the voice of every narration cue whose words are unchanged into a
new voice folder, so that narrate.py then speaks only the new and changed
lines, in the same voice.

    python tools/reuse_voice.py --old-narration OLD/narration.json \
        --old-voice OLD/voice build/narration.json build/voice2

Cue ids count up through each lesson (expand.py), so a line added or taken
out renames every cue after it: the WAVs are matched by lesson and words,
not by id. Nothing is moved or deleted; the old folder stays as it is.
"""
import argparse
import json
import os
import shutil
import sys


def cues(path):
    with open(path, encoding="utf-8") as f:
        for lesson in json.load(f):
            for cue in lesson["cues"]:
                yield lesson["id"], cue["id"], cue["text"]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--old-narration", required=True, help="the narration.json the old voice was made from")
    ap.add_argument("--old-voice", required=True, help="the folder of its WAVs")
    ap.add_argument("narration", help="the new narration.json")
    ap.add_argument("voice_dir", help="a new folder for the new voice")
    a = ap.parse_args()
    if os.path.abspath(a.old_voice) == os.path.abspath(a.voice_dir):
        sys.exit("give the new voice its own folder")
    said = {}
    for lesson, cue, text in cues(a.old_narration):
        wav = os.path.join(a.old_voice, cue + ".wav")
        if os.path.exists(wav):
            said.setdefault((lesson, text), wav)
    os.makedirs(a.voice_dir, exist_ok=True)
    kept = new = 0
    for lesson, cue, text in cues(a.narration):
        out = os.path.join(a.voice_dir, cue + ".wav")
        if os.path.exists(out):
            kept += 1
        elif (lesson, text) in said:
            shutil.copy2(said[(lesson, text)], out)
            kept += 1
        else:
            new += 1
            print(f"to speak: {cue}: {text}")
    print(f"{kept} lines keep their voice, {new} to speak with narrate.py")


if __name__ == "__main__":
    main()
