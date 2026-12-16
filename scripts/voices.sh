#!/usr/bin/env bash
# Speaks Santa's lines with edge-tts: Santa's quiz (src/rules/quiz.rs) into assets/quiz/ and Santa
# says (src/rules/santa_says.rs) into assets/santa-says/, an intro.mp3 each and <n>.mp3 per question
# or order, Santa says' traps into assets/santa-says/traps/, and Boxing day's bell into
# assets/boxing-day.mp3. Makes only the missing ones; delete a file to redo it. Needs uv and perl.
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p assets/quiz assets/santa-says/traps
say() {
  [ -f "$2" ] && return
  uvx edge-tts --voice en-GB-RyanNeural --pitch=-12Hz --rate=-8% --text "$1" --write-media "$2.part"
  mv "$2.part" "$2" # only once it's whole, so an interrupted run redoes it
  echo "spoke $2"
}
# Every `<macro>!(<n>, "<text>"` in <file>, spoken into <dir>/<n>.mp3.
say_all() {
  perl -0777 -ne "print \"\$1\t\$2\n\" while /$1!\(\s*(\d+),\s*\"([^\"]*)\"/g" "$2" |
    while IFS=$'\t' read -r n text; do say "$text" "$3/$n.mp3"; done
}
say "Ho ho ho! It's Santa's quiz." assets/quiz/intro.mp3
say_all q src/rules/quiz.rs assets/quiz
say "Ho ho ho! Listen carefully." assets/santa-says/intro.mp3
say "Santa says:" assets/santa-says/santa-says.mp3
say_all o src/rules/santa_says.rs assets/santa-says
say_all trap src/rules/santa_says.rs assets/santa-says/traps
say "Ding ding! It's Boxing Day! Check the chat, then say the meanest thing you can about your opponent." assets/boxing-day.mp3
say "Raise your glasses! A toast to Santa! Last one to cheer goes on the naughty list." assets/toast.mp3
say "Ho ho ho! Elf's rhyme! Check the chat for your word, then give me a two-line Christmas rhyme." assets/elfs-rhyme.mp3
say "Ho ho ho! Finish the carol! Check the chat for the first line, then sing the next line out loud." assets/finish-the-carol.mp3
say "Ho ho ho! Santa's sleigh check! Check the chat for your category, then name three things out loud." assets/sleigh-check.mp3
say "Ho ho ho! Dead air! Keep talking for thirty seconds, no silence!" assets/dead-air.mp3
