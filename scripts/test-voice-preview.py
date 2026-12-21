"""Synthetic Kokoro preview. Uses no devices, sockets, or model weights."""
import os
import runpy
import sys
import tempfile
from pathlib import Path
from unittest.mock import patch
from types import SimpleNamespace

import numpy as np

services = Path(__file__).resolve().parents[1] / "services"
sys.path.insert(0, str(services))
calls = []


def pipeline(text, *, voice, speed):
    calls.append((voice, speed))
    yield None, None, np.zeros(240, dtype=np.float32)


with tempfile.TemporaryDirectory() as profile, patch.dict(
    os.environ, {"COPILOT_ROOT": profile, "TTS_VOICE": "em_alex", "TTS_SPEED": "1.15"}
), patch.dict(sys.modules, {"kokoro": SimpleNamespace(KPipeline=lambda **kwargs: pipeline)}):
    client = runpy.run_path(str(services / "tts.py"))["app"].test_client()
    for voice, speed in [("em_alex", 0.8), ("ef_dora", 1.0), ("em_santa", 1.2)]:
        response = client.post("/", json={"text": "Prueba", "voice": voice, "speed": speed})
        assert response.status_code == 200 and response.data.startswith(b"RIFF")
        assert calls[-1] == (voice, speed)
    for bad in [{"voice": "../voice"}, {"speed": -1}, {"speed": True}]:
        assert client.post("/", json={"text": "Prueba", **bad}).status_code == 400
    assert client.post("/", json={"text": "Prueba"}).status_code == 200
    assert calls[-1] == ("em_alex", 1.15)
print("OK · Kokoro · 3 voces, velocidad, validación y valores predeterminados")
