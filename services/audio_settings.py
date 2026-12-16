"""Load local audio preferences written by Nexus Echo settings."""
import json
import os
from pathlib import Path


def apply_settings(fields):
    root = Path(os.environ.get("COPILOT_ROOT", Path(__file__).resolve().parent.parent))
    try:
        config = json.loads((root / ".env.models").read_text(encoding="utf-8"))
    except FileNotFoundError:
        return
    if not isinstance(config, dict):
        raise ValueError("Configuración de audio inválida")
    for field, variable in fields.items():
        value = config.get(field)
        if isinstance(value, str):
            os.environ[variable] = value
