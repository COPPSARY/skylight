"""The smallest plugin with a button: it counts clicks in a file beside it."""

import json
import os
from datetime import datetime
from pathlib import Path

file = Path(__file__).with_name("clicks.txt")
clicks = int(file.read_text()) if file.exists() else 0

# Set only when a button was clicked, to the id of that button.
action = os.environ.get("SKYLIGHT_ACTION")
if action == "add":
    clicks += 1
elif action == "reset":
    clicks = 0
if action:
    file.write_text(str(clicks))

print(json.dumps({
    "title": "Hello from a plugin",
    "text": f"Clicked {clicks} times",
    "lines": [f"Last run at {datetime.now():%H:%M:%S}"],
    "color": "#ffb02e",
    "actions": [{"id": "add", "label": "Click me"}, {"id": "reset", "label": "Reset"}],
}))
