"""Synthetic local speech test. Requires the cached small model and the macOS bundle."""
import base64
import http.client
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import time

from werkzeug.serving import make_server

root = Path(__file__).resolve().parents[1]
app = root / "artifacts"
if "--release" in sys.argv:
    app /= "release"
pilot = app / "Nexus Echo.app/Contents/MacOS/pilot"
sys.path.insert(0, str(pilot.parent.parent / "Resources"))
os.environ["HF_HUB_OFFLINE"] = "1"


def run(directory):
    os.environ["COPILOT_ROOT"] = str(directory)
    import transcription

    sample = directory / "demo.aiff"
    wav = directory / "demo.wav"
    subprocess.run(["say", "-v", "Paulina", "-o", sample,
                    "El presupuesto es de tres millones de pesos. Queremos hacer un piloto."], check=True)
    subprocess.run(["ffmpeg", "-loglevel", "error", "-i", sample, "-ar", "48000", "-ac", "1", wav], check=True)
    assert wav.stat().st_size > 100000
    transcription.model = transcription.WhisperModel("small", device="cpu", compute_type="int8", local_files_only=True)
    env = dict(COPILOT_ROOT=str(directory), COPILOT_SHARED_ROOT=str(directory),
               COPILOT_DATA_DIR=str(directory / "data"), COPILOT_TRANSCRIPTION="whisper",
               COPILOT_ANNOUNCE_PORT="1", COPILOT_SHUTDOWN_STDIN="1", COPILOT_HOST="127.0.0.1",
               NEXUS_ECHO_EXTERNAL_NOTICES="1", PORT="0")
    with make_server("127.0.0.1", 15003, transcription.app) as stt, subprocess.Popen(
            [pilot], env=env, stdout=subprocess.PIPE, stdin=subprocess.PIPE, text=True) as server:
        threading.Thread(target=stt.serve_forever, daemon=True).start()
        try:
            ready = next(line for line in server.stdout if line.startswith("COPILOT_READY "))
            port = int(ready.strip().split(":")[-1])

            def request(path, body=None, expected=200):
                client = http.client.HTTPConnection("127.0.0.1", port, timeout=20)
                client.request("GET" if body is None else "POST", path,
                               None if body is None else json.dumps(body),
                               {"Host": f"localhost:{port}", "Origin": f"http://localhost:{port}",
                                "Content-Type": "application/json"})
                reply = client.getresponse()
                payload = reply.read()
                client.close()
                assert reply.status == expected, (reply.status, payload[:160])
                return json.loads(payload) if expected == 200 else None

            current = "/meeting-review/current"
            call = request(current)["callId"]
            body = dict(callId=call, id="native:mac-test", localCapture=True, speaker="cliente",
                        chunkStartMs=int(time.time()*1000), audio=base64.b64encode(wav.read_bytes()).decode())
            request("/transcribe-chunk", dict(body, callId="unrelated"), 409)
            assert not request(current)["segments"]
            request("/transcribe-chunk", body, 204)
            result = request(current)
            rows = result["segments"]
            assert rows and all(r["speechMs"] > 0 and "no verificada" in r["speaker"] for r in rows)
            assert "piloto" in " ".join(r["text"] for r in rows).lower()
            request("/transcribe-chunk", body, 204)
            assert request(current)["segments"] == rows
            print("OK · Whisper local, sesión aislada, canal, duración y reintentos", [r["text"] for r in rows])
        finally:
            server.stdin.close()
            try:
                server.wait(timeout=5)
            except subprocess.TimeoutExpired:
                server.terminate()
            stt.shutdown()


with tempfile.TemporaryDirectory() as profile:
    run(Path(profile))
