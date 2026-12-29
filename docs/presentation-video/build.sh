#!/usr/bin/env bash
# Builds virno-prezentatsiia.mp4: draws the frames in four parts, joins them, adds the sound and the subtitles.
# Needs ffmpeg, python3 with numpy, node with playwright and its Chromium. The web server lives only while this runs.
set -euo pipefail
cd "$(dirname "$0")"
export PORT="${PORT:-8123}"
python3 build_data.py
python3 mix.py
python3 subs.py
python3 -m http.server "$PORT" --bind 127.0.0.1 --directory ../.. >/dev/null 2>&1 &
server=$!
trap 'kill "$server" 2>/dev/null || true' EXIT
sleep 1
kill -0 "$server" 2>/dev/null || { echo "port $PORT is taken: run with another one, PORT=8124 ./build.sh" >&2; exit 1; }
dur=$(python3 -c 'import json;print(json.load(open("data.json"))["dur"])')
n=$(python3 -c "print(int($dur*30))")
q=$(( (n + 3) / 4 ))
pids=()
for i in 0 1 2 3; do
  e=$(( (i + 1) * q ))
  node render.js $(( i * q )) $(( e < n ? e : n )) "part$i.mp4" &
  pids+=("$!")
done
for p in "${pids[@]}"; do wait "$p"; done
printf 'file part%s.mp4\n' 0 1 2 3 > parts.txt
ffmpeg -v error -y -f concat -i parts.txt -i mix.wav -i virno.uk.srt -map 0:v -map 1:a -map 2:s \
  -c:v libx264 -preset slow -crf 22 -tune animation -pix_fmt yuv420p \
  -colorspace bt709 -color_primaries bt709 -color_trc bt709 -g 60 \
  -c:a aac -b:a 192k -c:s mov_text -metadata:s:a:0 language=ukr -metadata:s:s:0 language=ukr \
  -metadata title="virno: українська бухгалтерія" -t "$dur" -movflags +faststart virno-prezentatsiia.mp4
rm -f part[0-3].mp4 parts.txt
