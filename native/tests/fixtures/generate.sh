#!/usr/bin/env bash
# Regenerates the committed codec fixtures used by tests/decode_fixtures.rs.
# Lossless FLAC/WAV fixtures are synthesized at test time instead.
# Tested with ffmpeg 6.1 (Ubuntu 24.04). Output is small (about 1.5 s each).
set -euo pipefail
cd "$(dirname "$0")"

# Deterministic stereo chirp with a phase-shifted right channel, -3 dBFS.
SRC="aevalsrc=exprs='0.7*sin(2*PI*(200*t+1500*t*t))|0.5*sin(2*PI*(300*t+1200*t*t)+0.3)':s=44100:d=1.5"
FF=(ffmpeg -hide_banner -loglevel error -y -f lavfi -i "$SRC" -map_metadata -1 -fflags +bitexact)

"${FF[@]}" -c:a libvorbis -q:a 3 vorbis.ogg
"${FF[@]}" -c:a libmp3lame -b:a 128k lame.mp3
"${FF[@]}" -c:a aac -b:a 128k aac.m4a
"${FF[@]}" -c:a alac -sample_fmt s32p -bits_per_raw_sample 24 alac24.m4a
"${FF[@]}" -c:a flac -sample_fmt s16 flac.mkv

# Gapless pairs: the same chirp split at frame 30001 (off every codec's
# frame grid). Played back to back, they must last exactly 66150 frames.
HEAD="atrim=end_sample=30001"
TAIL="atrim=start_sample=30001,asetpts=PTS-STARTPTS"
for part in a b; do
  if [ "$part" = a ]; then AF="$HEAD"; else AF="$TAIL"; fi
  "${FF[@]}" -af "$AF" -c:a libmp3lame -b:a 128k "gapless_$part.mp3"
  "${FF[@]}" -af "$AF" -c:a libvorbis -q:a 3 "gapless_$part.ogg"
done

ls -l vorbis.ogg lame.mp3 aac.m4a alac24.m4a flac.mkv gapless_*
