"""Pure-ONNX Persian TTS using pocket-tts-farsi-v2 (q4) without PyTorch.

All voices share one FlowLM + Mimi + G2P session in RAM; each voice is just a
~180-260 KB precomputed float32 voice_embeds binary file.
"""

from __future__ import annotations

import math
import re
import unicodedata
from pathlib import Path

import numpy as np
import onnxruntime as ort
import sentencepiece as spm

SAMPLE_RATE = 24000
_L, _H, _HD, _DIM, _LD = 6, 16, 64, 1024, 32
_TEMP = 0.3
_EOS_THR = -2.0
_MAX_TOK = 18
_CAP_RATIO = 0.97
_PAUSE = {"none": 0.12, "clause": 0.22, "sentence": 0.38}

_ZWNJ = "\u200c"
_PERSIAN_LETTERS = "آابپتثجچحخدذرزژسشصضطظعغفقکگلمنوهیئ"
_KEPT_PUNCT = ".،؛؟!:"
_ALLOWED = set(_PERSIAN_LETTERS + _ZWNJ + _KEPT_PUNCT + " ")
_CHAR_MAP = {
    "ي": "ی", "ى": "ی", "ۍ": "ی", "ې": "ی", "ك": "ک", "ڪ": "ک",
    "ة": "ه", "ۀ": "ه", "أ": "ا", "إ": "ا", "ٱ": "ا", "ٲ": "ا",
    "ٳ": "ا", "ؤ": "و", "ۂ": "ه", "ۃ": "ه", "ء": "", "ـ": "",
}
_DIACRITICS = re.compile(r"[\u064b-\u0655\u0670\u06d6-\u06ed\u0656-\u065f]")
_INVISIBLES = re.compile(r"[\u200b\u200d\u200e\u200f\u202a-\u202e\u2066-\u2069\ufeff\u00ad]")
_PUNCT_MAP = {
    ",": "،", "?": "؟", ";": "؛", "٬": "", "٫": ".", "…": ".",
    "»": " ", "«": " ", "“": " ", "”": " ", "‘": " ", "’": " ",
    '"': " ", "'": " ", "`": " ", "(": " ", ")": " ", "[": " ",
    "]": " ", "{": " ", "}": " ", "–": " ", "—": " ", "−": " ",
    "-": " ", "‐": " ", "/": " ", "\\": " ", "*": " ", "_": " ",
    "|": " ", "×": " ", "=": " ", "+": " ",
}
_ONES = ["", "یک", "دو", "سه", "چهار", "پنج", "شش", "هفت", "هشت", "نه"]
_TEENS = ["ده", "یازده", "دوازده", "سیزده", "چهارده", "پانزده", "شانزده", "هفده", "هجده", "نوزده"]
_TENS = ["", "", "بیست", "سی", "چهل", "پنجاه", "شصت", "هفتاد", "هشتاد", "نود"]
_HUNDREDS = ["", "صد", "دویست", "سیصد", "چهارصد", "پانصد", "ششصد", "هفتصد", "هشتصد", "نهصد"]
_SCALES = [(10**12, "تریلیون"), (10**9, "میلیارد"), (10**6, "میلیون"), (10**3, "هزار")]
_TO_PH = {"/": "a", "a": "A", "@": "?", "$": "S", "c": "C"}


def _under_thousand(n: int) -> str:
    parts = []
    if n >= 100:
        parts.append(_HUNDREDS[n // 100])
        n %= 100
    if n >= 20:
        parts.append(_TENS[n // 10])
        n %= 10
    if 10 <= n < 20:
        parts.append(_TEENS[n - 10])
        n = 0
    if n > 0:
        parts.append(_ONES[n])
    return " و ".join(parts)


def _num_words(n: int) -> str:
    if n == 0:
        return "صفر"
    parts = []
    for val, name in _SCALES:
        if n >= val:
            cnt = n // val
            n %= val
            head = "" if (cnt == 1 and val == 1000) else _under_thousand(cnt) + " "
            parts.append((head + name).strip())
    if n > 0:
        parts.append(_under_thousand(n))
    return " و ".join(parts)


def normalize_persian(text: str) -> str:
    text = unicodedata.normalize("NFC", text)
    text = _INVISIBLES.sub("", text)
    text = _DIACRITICS.sub("", text)
    text = "".join(_CHAR_MAP.get(c, c) for c in text)
    text = text.translate(str.maketrans("۰۱۲۳۴۵۶۷۸۹٠١٢٣٤٥٦٧٨٩", "01234567890123456789"))
    text = text.replace("٬", "").replace("٫", ".")
    text = re.sub(r"[٪%]", " درصد ", text)
    text = re.sub(r"(?<=\d),(?=\d\d\d\b)", "", text)
    text = re.sub(r"\d+", lambda m: " " + _num_words(int(m.group(0))) + " ", text)
    text = "".join(_PUNCT_MAP.get(c, c) for c in text)
    text = "".join(c if c in _ALLOWED else " " for c in text)
    text = re.sub(r"\u200c+", _ZWNJ, text)
    text = re.sub(r"\s+", " ", text).strip()
    return text.lstrip(_KEPT_PUNCT + " ")


def _split_persian(text: str) -> list[tuple[str, str]]:
    out = []
    for s in re.split(r"(?<=[.!؟])\s+", text):
        clauses = [c.strip() for c in re.split(r"(?<=[،؛:])\s+", s) if c.strip()]
        for i, c in enumerate(clauses):
            if re.search(r"[^\s.!؟،؛:]", c):
                out.append((c, "sentence" if i == len(clauses) - 1 else "clause"))
    return out


def _binds_next(word: str) -> bool:
    return word.endswith("1") or word in ("va", "ke")


def _pack_words(piece: str, count_fn, max_tok: int = _MAX_TOK) -> list[str]:
    if count_fn(piece) <= max_tok:
        return [piece]
    words = piece.split()
    total = count_fn(piece)
    n = max(1, math.ceil(total / max_tok))
    out: list[str] = []
    for _ in range(4):
        out, cur = [], ""
        target = math.ceil(total / n)
        for w in words:
            trial = (cur + " " + w).strip()
            owed = len(out) < n - 1
            bound = bool(cur) and _binds_next(cur.split()[-1])
            if cur and not bound and (count_fn(trial) > max_tok or (owed and count_fn(trial) > target)):
                out.append(cur)
                cur = w
            else:
                cur = trial
        if cur:
            out.append(cur)
        if len(out) <= n:
            return out
        n = len(out)
    return out


def _plan_chunks(clauses: list[tuple[str, str]], count_fn, max_tok: int = _MAX_TOK, min_tok: int = 8) -> list[list]:
    parts = []
    for ph, end in clauses:
        ps = _pack_words(ph, count_fn, max_tok)
        for i, p in enumerate(ps):
            parts.append([p, end if i == len(ps) - 1 else "none"])
    merged: list[list] = []
    for p, end in parts:
        if merged:
            prev_p, prev_end = merged[-1]
            keep = prev_end != "none" and count_fn(prev_p) >= min_tok
            if not keep and count_fn(prev_p + " " + p) <= max_tok:
                merged[-1] = [prev_p + " " + p, end]
                continue
        merged.append([p, end])
    return merged


def _trim_silence(audio: np.ndarray, keep_ms: int = 120) -> np.ndarray:
    if audio.size == 0:
        return audio
    rms = float(np.sqrt(np.mean(audio * audio)))
    if rms <= 0:
        return audio
    win = int(0.02 * SAMPLE_RATE)
    thr = 0.04 * rms
    first, last = -1, -1
    for i in range(0, max(audio.size - win, 1), win):
        e = float(np.sqrt(np.mean(audio[i:i + win] ** 2)))
        if e > thr:
            if first < 0:
                first = i
            last = i
    if first < 0:
        return audio
    m = int(keep_ms / 1000.0 * SAMPLE_RATE)
    return audio[max(0, first - m):min(audio.size, last + win + m)]


def _session_options() -> ort.SessionOptions:
    opts = ort.SessionOptions()
    opts.intra_op_num_threads = 1
    opts.inter_op_num_threads = 1
    opts.graph_optimization_level = ort.GraphOptimizationLevel.ORT_ENABLE_ALL
    return opts


class PocketFarsiVoice:
    """Shared Pocket-TTS-Farsi-v2 ONNX engine with multi-voice embedding cache."""

    def __init__(self, root: Path, voice_files: dict[str, str]):
        self.root = Path(root)
        self.voice_files = dict(voice_files)
        onnx_dir = self.root / "onnx"
        flow_path = onnx_dir / "flow_lm_step_q4.onnx"
        if not flow_path.is_file():
            raise FileNotFoundError(f"Missing {flow_path}")
        opts = _session_options()
        self.g2p_enc = ort.InferenceSession(str(onnx_dir / "g2p_encoder_kv.onnx"), opts, providers=["CPUExecutionProvider"])
        self.g2p_dec = ort.InferenceSession(str(onnx_dir / "g2p_decoder_kv.onnx"), opts, providers=["CPUExecutionProvider"])
        self.flow = ort.InferenceSession(str(flow_path), opts, providers=["CPUExecutionProvider"])
        self.mimi = ort.InferenceSession(str(onnx_dir / "mimi_decoder_fp16.onnx"), opts, providers=["CPUExecutionProvider"])
        self.lut = np.fromfile(self.root / "text_embeddings.f16.bin", dtype=np.float16).reshape(4001, _DIM)
        self.proj_w = np.fromfile(self.root / "latent_proj.f32.bin", dtype=np.float32).reshape(_DIM, _LD)
        self.bos = np.fromfile(self.root / "bos_emb.f32.bin", dtype=np.float32).reshape(_LD)
        self.sp = spm.SentencePieceProcessor(model_file=str(self.root / "tokenizer_ph.model"))
        self._g2p_dec_inputs = [i.name for i in self.g2p_dec.get_inputs()]
        self._g2p_dec_outputs = [o.name for o in self.g2p_dec.get_outputs()]
        self._g2p_enc_outputs = [o.name for o in self.g2p_enc.get_outputs()]
        self._flow_outputs = [o.name for o in self.flow.get_outputs()]
        self._voice_cache: dict[str, tuple[tuple, list[np.ndarray]]] = {}
        self._rng = np.random.default_rng()

    def _run_g2p(self, text: str) -> str:
        raw_bytes = text.encode("utf-8")
        ids = np.array([[b + 3 for b in raw_bytes] + [1]], dtype=np.int64)
        enc_outs = self.g2p_enc.run(None, {"input_ids": ids})
        enc_map = dict(zip(self._g2p_enc_outputs, enc_outs))
        feed: dict[str, np.ndarray] = {}
        for name in self._g2p_dec_inputs:
            if name in enc_map:
                feed[name] = enc_map[name]
            elif name.startswith("past_") or name.startswith("self_"):
                feed[name] = np.zeros((1, 6, 0, 64), dtype=np.float32)
        if "encoder_attention_mask" in self._g2p_dec_inputs:
            feed["encoder_attention_mask"] = np.ones((1, ids.shape[1]), dtype=np.int64)
        tok = 0
        out_bytes = []
        max_len = min(256, max(32, len(raw_bytes) * 3))
        for _ in range(max_len):
            feed["token"] = np.array([[tok]], dtype=np.int64)
            res = self.g2p_dec.run(None, feed)
            rmap = dict(zip(self._g2p_dec_outputs, res))
            logits = rmap["logits"][0, -1] if rmap["logits"].ndim == 3 else rmap["logits"][0]
            nxt = int(np.argmax(logits))
            if nxt == 1:
                break
            if 3 <= nxt < 259:
                out_bytes.append(nxt - 3)
            tok = nxt
            for key, value in rmap.items():
                if key.startswith("present_"):
                    pk = "past_" + key[len("present_"):]
                    if pk in feed:
                        feed[pk] = value
        return bytes(out_bytes).decode("utf-8", "ignore")

    def _flow_step(self, emb: np.ndarray, past: list[np.ndarray]) -> tuple[np.ndarray, float, list[np.ndarray]]:
        feed: dict[str, np.ndarray] = {
            "inputs_embeds": emb.astype(np.float32),
            "noise": (self._rng.standard_normal((1, _LD)).astype(np.float32) * _TEMP),
        }
        for i in range(_L):
            feed[f"past_key_{i}"] = past[2 * i]
            feed[f"past_value_{i}"] = past[2 * i + 1]
        res = self.flow.run(None, feed)
        rmap = dict(zip(self._flow_outputs, res))
        presents: list[np.ndarray] = []
        for i in range(_L):
            presents.append(rmap[f"present_key_{i}"])
            presents.append(rmap[f"present_value_{i}"])
        return rmap["latent"][0], float(rmap["eos_logit"].reshape(-1)[0]), presents

    def _voice_state(self, voice_id: str) -> list[np.ndarray]:
        filename = self.voice_files.get(voice_id)
        if not filename:
            raise ValueError(f"Unknown Pocket voice: {voice_id}")
        path = self.root / "voices" / filename
        stat = path.stat()
        revision = (filename, stat.st_ino, stat.st_mtime_ns, stat.st_size)
        cached = self._voice_cache.get(voice_id)
        if cached and cached[0] == revision:
            return cached[1]
        emb = np.fromfile(path, dtype=np.float32).reshape(1, -1, _DIM)
        empty = [np.zeros((1, _H, 0, _HD), dtype=np.float32) for _ in range(2 * _L)]
        _, _, state = self._flow_step(emb, empty)
        if len(self._voice_cache) >= 6:
            self._voice_cache.pop(next(iter(self._voice_cache)))
        self._voice_cache[voice_id] = (revision, state)
        return state

    def _synth_chunk(self, state: list[np.ndarray], ph: str) -> tuple[np.ndarray, int, int]:
        ids = self.sp.encode(ph.replace("1", "").strip())
        if not ids:
            return np.zeros(0, dtype=np.float32), 0, 1
        cap = int(math.ceil((len(ids) / 3.0 + 2.0) * 12.5))
        emb = self.lut[ids].astype(np.float32).reshape(1, len(ids), _DIM)
        _, _, past = self._flow_step(emb, state)
        x = (self.bos @ self.proj_w.T).reshape(1, 1, _DIM)
        lats = []
        for _ in range(cap):
            lat, eos, past = self._flow_step(x, past)
            if eos > _EOS_THR:
                break
            lats.append(lat)
            x = (lat @ self.proj_w.T).reshape(1, 1, _DIM)
        if not lats:
            return np.zeros(0, dtype=np.float32), 0, cap
        lat_arr = np.stack(lats, axis=0).reshape(1, len(lats), _LD).astype(np.float32)
        audio = self.mimi.run(None, {"latent": lat_arr})[0].reshape(-1).astype(np.float32)
        return audio, len(lats), cap

    def _robust_chunk(self, state: list[np.ndarray], ph: str, depth: int = 0) -> np.ndarray:
        clean = ph.replace("1", "")
        clean = re.sub(r"\s+", " ", clean).strip()
        shortest = None
        for _ in range(2):
            audio, frames, cap = self._synth_chunk(state, clean)
            if frames > 0 and frames < _CAP_RATIO * cap:
                return _trim_silence(audio)
            if shortest is None or audio.size < shortest.size:
                shortest = audio
        words = ph.split()
        if depth >= 2 or len(words) < 4:
            return _trim_silence(shortest if shortest is not None else np.zeros(0, dtype=np.float32))
        half = len(words) // 2
        left = self._robust_chunk(state, " ".join(words[:half]), depth + 1)
        right = self._robust_chunk(state, " ".join(words[half:]), depth + 1)
        gap = np.zeros(int(0.05 * SAMPLE_RATE), dtype=np.float32)
        return np.concatenate([left, gap, right])

    def has_voice(self, voice_id: str) -> bool:
        filename = self.voice_files.get(voice_id)
        return bool(filename and (self.root / "voices" / filename).is_file())

    def synthesize_pcm(self, text: str, voice_id: str, rate: int = SAMPLE_RATE) -> bytes:
        norm = normalize_persian(text)
        if not norm:
            return b""
        clauses = []
        for clause, end in _split_persian(norm):
            words = re.sub(r"[.!؟?،؛:]", " ", clause).split()
            parts = []
            for i in range(0, len(words), 30):
                raw = self._run_g2p(" ".join(words[i:i + 30]))
                parts.append("".join(_TO_PH.get(ch, ch) for ch in raw).strip())
            ph = re.sub(r"\s+", " ", " ".join(parts)).strip()
            if ph:
                clauses.append((ph, end))
        if not clauses:
            return b""
        chunks = _plan_chunks(clauses, lambda s: len(self.sp.encode(s.replace("1", "").strip())))
        state = self._voice_state(voice_id)
        pieces = []
        for i, (chunk, end) in enumerate(chunks):
            piece = self._robust_chunk(state, chunk)
            if piece.size:
                pieces.append(piece)
            if i < len(chunks) - 1:
                pieces.append(np.zeros(int(_PAUSE[end] * SAMPLE_RATE), dtype=np.float32))
        if not pieces:
            raise ValueError("Empty Pocket-TTS output")
        samples = np.concatenate(pieces).astype(np.float32)
        if samples.size > SAMPLE_RATE * 60 or not np.isfinite(samples).all() or not np.any(np.abs(samples) > 0.001):
            raise ValueError("Invalid Pocket-TTS audio")
        pcm = np.rint(np.clip(samples, -1.0, 1.0) * 32767.0).astype("<i2").tobytes()
        if rate != SAMPLE_RATE:
            from tts_audio import resample_int16_pcm
            return resample_int16_pcm(pcm, SAMPLE_RATE, rate)
        return pcm
