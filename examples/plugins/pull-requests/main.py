"""Your open pull request that changed last, and how its checks are doing.

Needs the GitHub CLI, signed in: https://cli.github.com
"""

import json
import os
import subprocess
import webbrowser


def gh(*args):
    # Checks that failed or still run make gh end with an error code, but it
    # prints them all the same.
    done = subprocess.run(["gh", *args], capture_output=True, encoding="utf-8")
    return json.loads(done.stdout) if done.stdout.strip() else None


mine = gh("search", "prs", "--author=@me", "--state=open", "--sort=updated", "--limit=20", "--json=number,title,url,repository")
if mine is None:
    raise SystemExit("gh did not answer. Is it signed in?")

if os.environ.get("SKYLIGHT_ACTION") == "open" and mine:
    webbrowser.open(mine[0]["url"])
    # Nothing printed: the card stays as it is.
elif not mine:
    print(json.dumps({"hidden": True}))
else:
    first = mine[0]
    states = [check["bucket"] for check in gh("pr", "checks", first["url"], "--json=bucket") or []]
    if "fail" in states:
        text, icon, color = f"{states.count('fail')} checks failed", "cross", "#ff453a"
    elif "pending" in states:
        text, icon, color = f"{states.count('pending')} checks running", "timer", "#40a0ff"
    elif states:
        text, icon, color = "All checks passed", "check", "#30d158"
    else:
        text, icon, color = "No checks", "note", "#a0a0a8"
    others = len(mine) - 1
    print(json.dumps({
        "title": f"#{first['number']} {first['title']}",
        "text": text,
        "bar": f"#{first['number']} {text}",
        "lines": [first["repository"]["nameWithOwner"]] + ([f"{others} more open"] if others else []),
        "icon": icon,
        "color": color,
        # On the closed island only while there is something to wait for or fix.
        "live": "fail" in states or "pending" in states,
        "actions": [{"id": "open", "label": "Open"}],
    }))
