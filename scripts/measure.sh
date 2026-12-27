#!/usr/bin/env bash
# Runs a release build on macOS or Linux in one scene, and reports its memory and processor use.
#
#   scripts/measure.sh rest
#   scripts/measure.sh picture some.gif
#   EXE=/before/skylight scripts/measure.sh music
#
# Scenes are rest, music, glass, picture, ai, apps and hidden, as in measure.ps1. For music, start
# some first. `now` measures the island that runs already, such as while the screen is locked:
#
#   sleep 20; scripts/measure.sh now
#
# It has a home folder of its own, which is gone afterwards, so your settings are not touched.
# Quit an installed island first. Percentages are of one processor core.
set -eu
scene=${1:-rest}
picture=${2:-}
exe=${EXE:-$(dirname "$0")/../target/release/skylight}
settle=${SETTLE:-13}
seconds=${SECONDS_MEASURED:-12}
system=$(uname -s)

hide=off theme=solid ai=no
case $scene in
    rest | music | now) ;;
    glass) theme=glass ;;
    picture) theme=picture; [ -f "$picture" ] || { echo 'Give a moving picture as well.' >&2; exit 1; } ;;
    ai) ai=yes ;;
    apps) hide=apps ;;
    hidden) hide=always ;;
    *) echo "There is no scene $scene." >&2; exit 1 ;;
esac

own='' log='' pid=$(pgrep -x skylight | head -n 1 || true)
finish() {
    [ -z "$own" ] && return
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
    rm -rf "$own"
}
line() {
    printf '{"timestamp":"%s","payload":{"type":"%s"}}\n' "$(date -u +%Y-%m-%dT%H:%M:%S.000Z)" "$1" >> "$log"
}

if [ "$scene" = now ]; then
    [ -n "$pid" ] || { echo 'Skylight does not run.' >&2; exit 1; }
else
    [ -z "$pid" ] || { echo 'Skylight is running already. Quit it first.' >&2; exit 1; }
    [ -x "$exe" ] || { echo "There is no $exe. Build it with cargo build --release." >&2; exit 1; }
    own=$(mktemp -d)
    trap finish EXIT
    trap 'exit 1' INT TERM
    if [ "$system" = Darwin ]; then config="$own/Library/Application Support"; else config=$own/.config; fi
    mkdir -p "$config/Skylight"
    {
        printf '%s = no\n' look_for_updates plugin_updates lyrics start_with_windows connect_ai_tool third_ai_tool
        printf '%s\n' "logged_ai_tool = $ai" 'animations = on' "auto_hide = $hide" "theme = $theme"
        if [ -n "$picture" ]; then
            printf 'theme_picture = %s\n' "$(cd "$(dirname "$picture")" && pwd)/$(basename "$picture")"
        fi
    } > "$config/Skylight/settings.txt"
    if [ "$scene" = ai ]; then
        day=$own/.codex/sessions/$(date +%Y/%m/%d)
        mkdir -p "$day"
        log=$day/measure.jsonl
        line task_started
        # Connected already, or the island would ask.
        echo '{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"skylight-hook"}]}]}}' > "$own/.codex/hooks.json"
    fi
    HOME=$own XDG_CONFIG_HOME=$own/.config "$exe" &
    pid=$!
    sleep "$settle"
    kill -0 "$pid" 2>/dev/null || { echo 'Skylight ended early.' >&2; exit 1; }
fi

# Waits, while a tool that works writes something all the time.
pass() {
    local left=$seconds
    while [ "$left" -gt 0 ]; do
        [ -z "$log" ] || line agent_message
        sleep $((left < 2 ? left : 2))
        left=$((left - 2))
    done
}

echo "Scene $scene, $seconds seconds"
if [ "$system" = Darwin ]; then
    # The second sample is about the time since the first. Threads have no names here.
    ( pass ) &
    top -l 2 -s "$seconds" -pid "$pid" -stats pid,cpu,idlew,csw,mem,th | tail -n 2
    footprint "$pid" 2>/dev/null | grep -i 'footprint:' | head -n 1 || true
else
    # Name, processor time in nanoseconds and turns of each thread.
    threads() {
        local t
        for t in /proc/"$pid"/task/*; do
            printf '%s\t%s\t%s\t%s\n' "${t##*/}" "$(tr '\t' ' ' < "$t/comm")" \
                "$(cut -d ' ' -f 1 "$t/schedstat")" "$(cut -d ' ' -f 3 "$t/schedstat")"
        done 2>/dev/null
    }
    before=$(threads) from=$(date +%s%N)
    pass
    after=$(threads) to=$(date +%s%N)
    { echo "$before"; echo; echo "$after"; } | awk -F '\t' -v time=$((to - from)) '
        !NF { second = 1; next }
        !second { cpu[$1] = $3; turns[$1] = $4; next }
        { c = $3 - cpu[$1]; t = $4 - turns[$1]; C[$2] += c; T[$2] += t; allc += c; allt += t }
        END {
            printf "%-16s %10s %14s\n", "Thread", "CpuPercent", "TurnsPerSecond"
            printf "%-16s %10.2f %14.1f\n", "(all)", 100 * allc / time, allt * 1e9 / time
            fflush()
            for (n in C) if (T[n]) printf "%-16s %10.2f %14.1f\n", n, 100 * C[n] / time, T[n] * 1e9 / time | "sort -k2 -rn"
        }'
    grep -E '^(Rss|Pss|Private_Dirty):' "/proc/$pid/smaps_rollup"
fi
