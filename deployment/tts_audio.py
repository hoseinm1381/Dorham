"""Lightweight PCM resampling helpers for Dorham's unified TTS worker."""

from __future__ import annotations

import math

import numpy as np


def resample_int16_pcm(pcm_bytes: bytes, src_rate: int, dst_rate: int) -> bytes:
    """Resample mono 16-bit little-endian PCM from src_rate to dst_rate."""
    if not pcm_bytes or src_rate == dst_rate:
        return pcm_bytes
    samples = np.frombuffer(pcm_bytes, dtype="<i2").astype(np.float32)
    if samples.size == 0:
        return pcm_bytes
    try:
        from scipy.signal import resample_poly

        divisor = math.gcd(int(src_rate), int(dst_rate))
        out = resample_poly(samples, int(dst_rate) // divisor, int(src_rate) // divisor)
    except Exception:
        new_len = max(1, int(round(samples.size * float(dst_rate) / float(src_rate))))
        xp = np.linspace(0.0, 1.0, samples.size, endpoint=False)
        x = np.linspace(0.0, 1.0, new_len, endpoint=False)
        out = np.interp(x, xp, samples)
    return np.rint(np.clip(out, -32768.0, 32767.0)).astype("<i2").tobytes()
