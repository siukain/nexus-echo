"""Local known-channel STT. Does not identify speakers or require a HF token."""
import base64
import io
import os
from threading import Lock
import numpy as np
import soundfile as sf
from flask import Flask, jsonify, request
from faster_whisper import WhisperModel

from audio_settings import apply_settings

apply_settings({'whisperModel': 'WHISPER_MODEL_SIZE', 'whisperDevice': 'WHISPER_DEVICE',
                'whisperCompute': 'WHISPER_COMPUTE_TYPE', 'whisperLanguage': 'WHISPER_LANGUAGE'})

app = Flask(__name__)
app.config['MAX_CONTENT_LENGTH'] = 8 * 1024 * 1024
lock = Lock()
model = None

@app.get('/health')
def health():
    return jsonify({'status': 'ok', 'service': 'nexus-echo-whisper', 'ready': model is not None})

@app.post('/transcribe')
def transcribe():
    data = request.get_json(force=True)
    if not isinstance(data, dict) or not isinstance(data.get('audio'), str):
        return jsonify({'error': 'Falta audio base64'}), 400
    try:
        raw = base64.b64decode(data['audio'], validate=True)
        samples, rate = sf.read(io.BytesIO(raw), dtype='float32')
        if samples.ndim > 1:
            samples = samples.mean(axis=1)
        if not len(samples) or rate < 8000 or rate > 192000 or len(samples) > rate * 15:
            raise ValueError('Audio vacío o duración/formato no válido (máximo 15 s)')
        if rate != 16000:
            samples = np.interp(np.arange(round(len(samples) * 16000 / rate)) * rate / 16000, np.arange(len(samples)), samples).astype('float32')
        with lock:
            language = os.environ.get('WHISPER_LANGUAGE', 'es')
            options = {}
            if data.get('locale') == 'es-CL':
                language = 'es'
                options = dict(initial_prompt='Reunión comercial en Chile. Cotización, pesos chilenos, UF, IVA, CLP, plazo, orden de compra.',
                               beam_size=3)
            segments, _ = model.transcribe(samples, language=language, vad_filter=True,
                                           **(options or dict(beam_size=1)))
            result = [{'start': s.start, 'end': s.end, 'text': s.text.strip(), 'speaker': None} for s in segments if s.text.strip()]
        return jsonify({'transcript_segments': result})
    except (ValueError, RuntimeError, TypeError) as error:
        return jsonify({'error': str(error)}), 400

if __name__ == '__main__':
    device = os.environ.get('WHISPER_DEVICE', 'cpu')
    model = WhisperModel(os.environ.get('WHISPER_MODEL_SIZE', 'small'), device=device,
                         compute_type=os.environ.get('WHISPER_COMPUTE_TYPE', 'int8' if device == 'cpu' else 'float16'))
    app.run(host='127.0.0.1', port=int(os.environ.get('DIARIZE_PORT', '15003')))
