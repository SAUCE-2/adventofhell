#!/usr/bin/env bash
# Speaks Santa's quiz (src/rules/quiz.rs) into assets/quiz/: intro.mp3 and <n>.mp3 per question,
# with edge-tts. Makes only the missing ones; delete a file to redo it. Needs uv and perl.
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p assets/quiz
say() {
  [ -f "$2" ] && return
  uvx edge-tts --voice en-GB-RyanNeural --pitch=-12Hz --rate=-8% --text "$1" --write-media "$2.part"
  mv "$2.part" "$2" # only once it's whole, so an interrupted run redoes it
  echo "spoke $2"
}
say "Ho ho ho! It's Santa's quiz." assets/quiz/intro.mp3
perl -0777 -ne 'print "$1\t$2\n" while /q!\(\s*(\d+),\s*"([^"]*)"/g' src/rules/quiz.rs |
  while IFS=$'\t' read -r n text; do say "$text" "assets/quiz/$n.mp3"; done
