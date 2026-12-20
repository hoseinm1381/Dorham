# SPDX-License-Identifier: GPL-3.0-or-later
# Local speech worker (Pocket-TTS-Farsi-v2 ONNX + Khadijah Matcha-TTS).
# JSON lines in, PCM WAV JSON lines out. No text logs.
import base64
import io
import json
import os
import re
import sys
import wave
from pathlib import Path

from tts_audio import resample_int16_pcm

sys.stdin.reconfigure(encoding='utf-8')
sys.stdout.reconfigure(encoding='utf-8')

models_root = Path(os.environ.get('DORHAM_TTS_MODELS', '/opt/dorham-tts/voices')).parent
khadijah_root = Path(os.environ.get('DORHAM_TTS_KHADIJAH_DIR', str(models_root / 'khadijah')))
pocket_root = Path(os.environ.get('DORHAM_TTS_POCKET_DIR', str(models_root / 'pocket')))
default_voice = os.environ.get('DORHAM_TTS_DEFAULT_VOICE', 'khadijah').strip().lower()

DEFAULT_POCKET_VOICES = {
    'female': 'female_short.f32.bin',
    'male': 'male_news.f32.bin',
    'seyed_mohamad': 'sm_cand3_strong.f32.bin',
}
_voices_mtime = None
POCKET_VOICES = dict(DEFAULT_POCKET_VOICES)
VALID_VOICES = set(POCKET_VOICES) | {'khadijah'}


def refresh_voices():
    global _voices_mtime, POCKET_VOICES, VALID_VOICES
    manifest = Path(os.environ.get('DORHAM_TTS_VOICES_FILE', str(pocket_root / 'voices.json')))
    try:
        st = manifest.stat()
    except OSError:
        return
    if _voices_mtime == st.st_mtime_ns:
        return
    try:
        data = json.loads(manifest.read_text(encoding='utf-8'))
        loaded = {}
        valid = {'khadijah'}
        if isinstance(data, list):
            for entry in data:
                if not isinstance(entry, dict):
                    continue
                vid = str(entry.get('id', '')).strip().lower()
                if not vid or vid in ('plus', 'standard'):
                    continue
                valid.add(vid)
                engine = str(entry.get('engine', 'pocket')).strip().lower()
                fname = str(entry.get('file', '')).strip()
                if engine == 'pocket' and fname:
                    loaded[vid] = fname
        if loaded:
            POCKET_VOICES = loaded
            VALID_VOICES = valid
            _voices_mtime = st.st_mtime_ns
            if _pocket is not None:
                _pocket.voice_files = dict(POCKET_VOICES)
    except Exception:
        pass


refresh_voices()

_khadijah = None
_khadijah_checked = False
_pocket = None
_pocket_checked = False

if hasattr(os, 'nice'):
    os.nice(10)


def khadijah_voice():
    global _khadijah, _khadijah_checked
    if not _khadijah_checked:
        _khadijah_checked = True
        if (khadijah_root / '.ready').is_file():
            try:
                from tts_matcha import KhadijahVoice
                _khadijah = KhadijahVoice(khadijah_root)
            except Exception:
                print('Khadijah initialization failed.', file=sys.stderr)
    return _khadijah


def pocket_voice():
    global _pocket, _pocket_checked
    if not _pocket_checked:
        _pocket_checked = True
        if (pocket_root / '.ready').is_file():
            try:
                from tts_pocket import PocketFarsiVoice
                _pocket = PocketFarsiVoice(pocket_root, POCKET_VOICES)
            except Exception:
                print('Pocket-TTS initialization failed, falling back to Khadijah.', file=sys.stderr)
    return _pocket


def resolve_voice(requested):
    refresh_voices()
    voice = str(requested or default_voice).strip().lower()
    if voice == 'standard':
        voice = default_voice
    if voice not in VALID_VOICES:
        voice = default_voice if default_voice in VALID_VOICES else 'khadijah'
    if voice in POCKET_VOICES:
        engine = pocket_voice()
        if engine is not None and engine.has_voice(voice):
            return voice
        return 'khadijah'
    return 'khadijah'


def split_segments(text):
    segments = []
    language = 'fa' if re.search(r'[\u0600-\u06ff]', text) else 'en'
    buffer = ''
    for character in text:
        next_language = (
            'fa' if re.match(r'[\u0620-\u06ff]', character) and character.isalpha()
            else 'en' if re.match(r'[a-zA-Z]', character)
            else language
        )
        if next_language != language and buffer.strip():
            segments.append((language, buffer))
            buffer = ''
        buffer += character
        language = next_language
    if buffer.strip():
        segments.append((language, buffer))
    return segments


def synthesize(text, voice_id=None, progress=None):
    if not text or len(text) > 400:
        raise ValueError('length')
    selected = resolve_voice(voice_id)
    segments = split_segments(text)
    if len(segments) > 20:
        raise ValueError('segments')
    if not segments:
        raise ValueError('empty')

    use_pocket = selected in POCKET_VOICES
    rate = 24000 if use_pocket else 22050
    gap = b'\0\0' * int(rate * 0.05)

    pocket = pocket_voice() if use_pocket else None
    khadijah = khadijah_voice() if (not use_pocket or any(lang == 'en' for lang, _ in segments)) else None
    if use_pocket and pocket is None:
        use_pocket = False
        selected = 'khadijah'
        rate = 22050
        gap = b'\0\0' * int(rate * 0.05)
        khadijah = khadijah_voice()
    if not use_pocket and khadijah is None:
        raise RuntimeError('No TTS engine available')

    total = max(1, sum(max(1, len(part)) for _, part in segments))
    completed = 0
    if progress:
        progress(5)

    pcm = []
    for language, part in segments:
        if language == 'fa':
            part = part.replace('ي', 'ی').replace('ك', 'ک')
        if language == 'fa' and use_pocket and pocket is not None:
            try:
                pcm.append(pocket.synthesize_pcm(part, selected, rate))
            except Exception:
                fallback = khadijah_voice()
                if fallback is None:
                    raise
                raw = fallback.synthesize_pcm(part, 22050)
                pcm.append(resample_int16_pcm(raw, 22050, rate))
        else:
            if khadijah is None:
                khadijah = khadijah_voice()
            if khadijah is None:
                raise RuntimeError('Khadijah unavailable for English/fallback')
            raw = khadijah.synthesize_pcm(part, 22050)
            pcm.append(resample_int16_pcm(raw, 22050, rate))
        pcm.append(gap)
        completed += max(1, len(part))
        if progress:
            progress(min(95, 5 + 90 * completed // total))

    frames = b''.join(pcm)
    if len(frames) > rate * 2 * 60:
        raise ValueError('duration')
    data = io.BytesIO()
    with wave.open(data, 'wb') as output:
        output.setnchannels(1)
        output.setsampwidth(2)
        output.setframerate(rate)
        output.writeframes(frames)
    return data.getvalue()


def main():
    for line in sys.stdin:
        try:
            request = json.loads(line)
            if request.get('warmup'):
                selected = resolve_voice(request.get('voice'))
                if selected in POCKET_VOICES:
                    pocket_voice()
                # Keep Khadijah ready as bilingual English backup & fallback.
                if khadijah_voice() is None and selected not in POCKET_VOICES:
                    raise RuntimeError('No TTS engine available')
                print(json.dumps({'ready': True}), flush=True)
            else:
                progress = (
                    (lambda value: print(json.dumps({'progress': value}), flush=True))
                    if request.get('progress') else None
                )
                audio = synthesize(request['text'], request.get('voice'), progress)
                print(json.dumps({'audio': base64.b64encode(audio).decode()}), flush=True)
        except Exception:
            print(json.dumps({'error': 'Speech generation unavailable.'}), flush=True)


if __name__ == '__main__':
    main()
