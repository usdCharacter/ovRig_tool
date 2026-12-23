#!/usr/bin/env python3
"""Speaks each narration cue to a WAV file with a text-to-speech engine that
runs on this machine. Nothing is sent anywhere.

    python tools/narrate.py --engine sapi   build/narration.json build/voice
    python tools/narrate.py --engine kokoro build/narration.json build/voice
    python tools/narrate.py --engine chatterbox build/narration.json build/voice
    python tools/narrate.py --engine piper --model en_US-lessac-medium.onnx \
        build/narration.json build/voice

sapi    Windows' built-in voice through PowerShell. Needs no install.
kokoro  Kokoro-82M on the GPU (pip package `kokoro` and `soundfile`).
chatterbox  Resemble AI's Chatterbox on the GPU (pip package `chatterbox-tts`,
        MIT licence; every file carries its inaudible watermark). The most
        human-sounding of the three. Each sentence is spoken on its own and
        joined with a short breath, which paces it like a person; every cue
        is levelled to one loudness. --ref takes a 10 s WAV of a voice to
        copy; --exaggeration (default 0.5) is how lively it is and
        --cfg-weight (default 0.35) how fast: lower is slower and calmer.
        Not seeded, so deleting a WAV and running again gives a new take.
piper   the Piper command line with a downloaded .onnx voice.

Words the voice gets wrong are respelled for it in SAY_AS (the narration
text and the page keep the real spelling): ovRig is said "O V rig".

Writes VOICE_DIR/<cue id>.wav for every cue, skipping files already there,
so editing one line and running again redoes only that line (delete its WAV).
"""
import argparse
import json
import os
import re
import subprocess

# How to say a word, for the voice only: pattern, then what to read out.
SAY_AS = [
    (r"\bovRig\b", "Oh Vee rig"),
    # An attribute's short name, "rest tz" or "avars ry", read letter by letter.
    (r"\b([tr])([xyz])\b", lambda m: f"{m[1].upper()} {m[2].upper()}"),
    # A prim's name: IndexTipCtrl is "IndexTip control", Index_Middle "Index Middle".
    (r"(?<=[a-z])Ctrl\b", " control"),
    # A file's name: ./CyborgArm.usda is "Cyborg Arm dot U S D A".
    (r"(?<![\w.])\./", ""),
    (r"\bCyborgArm", "Cyborg Arm"),
    (r"\.usda\b", " dot U S D A"),
    (r"(?<=[A-Za-z])_(?=[A-Za-z])", " "),
]


def spoken(text):
    for pattern, say in SAY_AS:
        text = re.sub(pattern, say, text)
    return text
import sys
import tempfile
import wave


def sapi(text, out, voice, rate):
    with tempfile.NamedTemporaryFile("w", suffix=".txt", delete=False, encoding="utf-8") as f:
        f.write(text)
        src = f.name
    pick = f"$s.SelectVoice('{voice}');" if voice else ""
    ps = (
        "Add-Type -AssemblyName System.Speech;"
        "$s = New-Object System.Speech.Synthesis.SpeechSynthesizer;"
        f"{pick}$s.Rate = {rate};"
        f"$s.SetOutputToWaveFile('{os.path.abspath(out)}');"
        f"$s.Speak([IO.File]::ReadAllText('{src}'));$s.Dispose()"
    )
    subprocess.run(["powershell", "-NoProfile", "-Command", ps], check=True)
    os.unlink(src)


_kokoro = None


def kokoro(text, out, voice, rate):
    global _kokoro
    import soundfile as sf
    import numpy as np
    if _kokoro is None:
        from kokoro import KPipeline
        _kokoro = KPipeline(lang_code="a")
    parts = [audio for _, _, audio in _kokoro(text, voice=voice or "af_heart", speed=1.0 + rate / 10)]
    sf.write(out, np.concatenate(parts), 24000)


_chatterbox = None


def _sentences(text):
    """Splits a cue into sentences, keeping short ones with their neighbour:
    Chatterbox paces a sentence at a time far better than a paragraph."""
    parts = [p.strip() for p in re.split(r"(?<=[.!?])\s+", text) if p.strip()]
    out = []
    for p in parts:
        if out and (len(p.split()) < 3 or len(out[-1].split()) < 3):
            out[-1] += " " + p
        else:
            out.append(p)
    return out


def _trim(x, sr, floor=0.01):
    """Cuts the model's quiet lead-in and tail, keeping 40 ms either side."""
    import numpy as np
    loud = np.nonzero(np.abs(x) > floor)[0]
    if not len(loud):
        return x
    pad = int(0.04 * sr)
    return x[max(0, loud[0] - pad):loud[-1] + pad]


def chatterbox(text, out, ref, exaggeration, cfg_weight):
    global _chatterbox
    import numpy as np
    if _chatterbox is None:
        from chatterbox.tts import ChatterboxTTS
        _chatterbox = ChatterboxTTS.from_pretrained(device="cuda")
    sr = _chatterbox.sr
    kw = {"exaggeration": exaggeration, "cfg_weight": cfg_weight}
    if ref:
        kw["audio_prompt_path"] = ref
    pieces = []
    for i, sentence in enumerate(_sentences(text)):
        wav = _chatterbox.generate(sentence, **kw).squeeze(0).cpu().numpy()
        if i:
            # A breath between sentences: longer after a question or a
            # full stop than after an exclamation that runs on.
            pause = 0.22 if sentence_end == "!" else 0.32
            pieces.append(np.zeros(int(pause * sr), dtype=np.float32))
        pieces.append(_trim(wav, sr))
        sentence_end = sentence.rstrip()[-1:]
    audio = np.concatenate(pieces)
    # Every cue at one loudness, about -20 dBFS RMS, with no clipping.
    rms = float(np.sqrt(np.mean(audio ** 2))) or 1.0
    audio = audio * min(0.1 / rms, 0.98 / float(np.max(np.abs(audio))))
    with wave.open(out, "wb") as w:   # stdlib, so the venv needs nothing more
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(sr)
        w.writeframes((audio * 32767).astype("<i2").tobytes())


def piper(text, out, model, rate):
    if not model:
        sys.exit("piper needs --model VOICE.onnx")
    length = 1.0 - rate / 20
    subprocess.run(["piper", "--model", model, "--length_scale", f"{length:.2f}",
                    "--output_file", out], input=text.encode("utf-8"), check=True)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--engine", choices=["sapi", "kokoro", "chatterbox", "piper"], default="sapi")
    ap.add_argument("--voice", default="", help="sapi voice name or kokoro voice id")
    ap.add_argument("--model", default="", help="piper .onnx voice")
    ap.add_argument("--ref", default="", help="chatterbox: WAV of a voice to copy")
    ap.add_argument("--exaggeration", type=float, default=0.5, help="chatterbox: 0.4 calm .. 0.8 lively")
    ap.add_argument("--cfg-weight", type=float, default=0.35, help="chatterbox: 0.3 slower .. 0.5 faster")
    ap.add_argument("--rate", type=int, default=0, help="-5 slower .. 5 faster")
    ap.add_argument("narration")
    ap.add_argument("voice_dir")
    a = ap.parse_args()
    os.makedirs(a.voice_dir, exist_ok=True)
    lessons = json.load(open(a.narration, encoding="utf-8"))
    for lesson in lessons:
        for cue in lesson["cues"]:
            out = os.path.join(a.voice_dir, cue["id"] + ".wav")
            if os.path.exists(out):
                continue
            text = spoken(cue["text"])
            print(cue["id"], text[:60])
            if a.engine == "sapi":
                sapi(text, out, a.voice, a.rate)
            elif a.engine == "chatterbox":
                chatterbox(text, out, a.ref, a.exaggeration, a.cfg_weight)
            elif a.engine == "kokoro":
                kokoro(text, out, a.voice, a.rate)
            else:
                piper(text, out, a.model, a.rate)


if __name__ == "__main__":
    main()
