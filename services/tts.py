"""Servidor local Kokoro TTS. Inicia con: python services/tts.py."""

import io
import os

import numpy as np
import soundfile as sf
from flask import Flask, Response, request
from kokoro import KPipeline

from audio_settings import apply_settings

apply_settings({'kokoroVoice': 'TTS_VOICE', 'kokoroLanguage': 'TTS_LANGUAGE',
                'kokoroSpeed': 'TTS_SPEED'})

VOICE = os.environ.get("TTS_VOICE", "em_alex")
PORT = int(os.environ.get("TTS_PORT", "15002"))
SPEED = float(os.environ.get("TTS_SPEED", "1.15"))  # >1 = más rápido, más fluido al hablar

print("Cargando Kokoro (puede tardar la primera vez)...")
device = os.environ.get("TTS_DEVICE", "cpu" if os.name == "nt" else "auto")
pipeline = KPipeline(lang_code=os.environ.get("TTS_LANGUAGE", "e"),
                     device=None if device == "auto" else device)

print("Calentando el modelo (una vez, al arrancar)...")
for _, _, _ in pipeline("Hola.", voice=VOICE, speed=SPEED):
    pass
print(f"Kokoro listo. Voz: {VOICE}, velocidad: {SPEED}")

app = Flask(__name__)


@app.get("/health")
def health():
    return {"status": "ok"}


@app.route("/", methods=["POST"])
def synthesize():
    data = request.get_json(force=True)
    text = (data.get("text") or "").strip()
    if not text:
        return {"error": "No text provided"}, 400

    voice = data.get("voice", VOICE)
    speed = data.get("speed", SPEED)
    if voice not in (VOICE, "em_alex", "ef_dora", "em_santa"):
        return {"error": "Invalid voice"}, 400
    if type(speed) not in (int, float) or not 0.5 <= speed <= 2:
        return {"error": "Invalid speed"}, 400
    chunks = [audio for _, _, audio in pipeline(text, voice=voice, speed=speed)]
    full_audio = np.concatenate(chunks)

    buf = io.BytesIO()
    sf.write(buf, full_audio, 24000, format="WAV")
    buf.seek(0)
    return Response(buf.read(), mimetype="audio/wav")


if __name__ == "__main__":
    app.run(host=os.environ.get("COPILOT_AUDIO_HOST", "127.0.0.1"), port=PORT)
