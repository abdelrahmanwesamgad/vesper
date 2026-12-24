#!/bin/bash
# Speech on the test machines, a computer voice says the commands: bash tests/voice.sh <vesper> <folder for recordings and answers>
# The speech model comes from the release, as for everyone. On Linux the recordings also reach the running app through a pretend microphone.
cd "$(dirname "$0")" || exit 1
V=$1; OUT=$2; mkdir -p "$OUT"; BAD=0
T=${VESPER_TRIAL:-$V} # `do`, `step` and `picture` past the running app: a build with --features trial
check() { if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; BAD=1; fi; }
if [ "$(uname -s)" = Linux ]; then
  DATA=${XDG_DATA_HOME:-$HOME/.local/share}/vesper
  speak() { pico2wave -l en-US -w "$OUT/$1.wav" "$2"; }
  own() { echo "$1"; }
else
  DATA="$LOCALAPPDATA/Vesper"
  speak() { timeout -k 5 60 pwsh -NoProfile -Command "Add-Type -AssemblyName System.Speech; \$f=New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(16000,[System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen,[System.Speech.AudioFormat.AudioChannel]::Mono); \$s=New-Object System.Speech.Synthesis.SpeechSynthesizer; \$s.SetOutputToWaveFile('$(cygpath -w "$OUT")\\$1.wav',\$f); \$s.Speak('$2'); \$s.Dispose()"; }
  own() { cygpath -w "$1"; }
fi
speak name "Hey Vesper, open the calculator."
speak other "Good morning. The weather is very nice today."
speak long "Write a mail to Sara and tell her that the meeting starts at ten."

"$V" hear "$OUT/name.wav" Calculator > "$OUT/name.txt" 2> "$OUT/fetch.txt"
# this voice says "open" so that it is sometimes written as "opened"; Vesper takes both for the same command
check "fetches the speech model and hears a command" 'grep -qiE "^heard: .*open(ed)? the calculator" "$OUT/name.txt"'
"$V" hear "$OUT/name.wav" Calculator --doze > "$OUT/doze.txt" 2>&1
check "wakes up when it is called" 'grep -qiE "^heard: .*open(ed)? the calculator" "$OUT/doze.txt"'
"$V" hear "$OUT/other.wav" --doze > "$OUT/other.txt" 2>&1
check "sleeps on when it is not" 'grep -q "the name was not heard" "$OUT/other.txt"'
"$V" hear "$OUT/long.wav" Sara > "$OUT/long.txt" 2>&1
check "hears a longer sentence" 'grep -qi "^heard: .*tell her that the meeting starts at ten" "$OUT/long.txt"'
mkdir -p "$DATA/نماذج é" && cp "$DATA"/models/en-1/* "$DATA/نماذج é/"
VESPER_MODELS=$(own "$DATA/نماذج é") "$V" hear "$OUT/name.wav" > "$OUT/letters.txt" 2>&1
check "reads the model from a folder with special letters" 'grep -qiE "^heard: .*open(ed)? the calculator" "$OUT/letters.txt"'
rm -r "$DATA/نماذج é"
# another language, with the model for it; the machines with Windows have no German voice, but that model knows English too
if [ "$(uname -s)" = Linux ]; then
  pico2wave -l de-DE -w "$OUT/german.wav" "Schließe das Fenster und öffne den Rechner."; SAYS='^heard: .*das Fenster und öffne den Rechner'
else
  cp "$OUT/name.wav" "$OUT/german.wav"; SAYS='^heard: .*open(ed)? the calculator'
fi
VESPER_SPEECH=de "$V" hear "$OUT/german.wav" Calculator > "$OUT/german.txt" 2> "$OUT/fetch-many.txt"
check "fetches the model for German and hears a command" 'grep -qiE "$SAYS" "$OUT/german.txt"'
# nor an Arabic one: that model writes English words in Arabic letters
VESPER_SPEECH=ar "$V" hear "$OUT/name.wav" Calculator --doze > "$OUT/arabic.txt" 2> "$OUT/fetch-arabic.txt"
check "fetches the model for Arabic and wakes up" 'grep -qE "^heard: Vesper" "$OUT/arabic.txt"'
# for some English sentences it writes nothing at all, so it gets several, and Arabic ones where there is a voice for it
if command -v espeak-ng > /dev/null; then
  espeak-ng -v ar -w "$OUT/ar1.wav" "افتح الآلة الحاسبة"
  espeak-ng -v ar -w "$OUT/ar2.wav" "اكتب رسالة إلى سارة وقل لها إن الاجتماع يبدأ في الساعة العاشرة"
  ARABIC="ar1 ar2"
else ARABIC="name long other"; fi
for f in $ARABIC; do VESPER_SPEECH=ar "$V" hear "$OUT/$f.wav"; done >> "$OUT/arabic.txt" 2>&1
check "writes Arabic" 'grep -qE "^heard: .*(ا|ل|و|ي)" "$OUT/arabic.txt"'
VESPER_SPEECH=de "$V" hear "$OUT/name.wav" Calculator --doze > "$OUT/doze-many.txt" 2>&1
check "wakes up when another language is chosen, and reads only what comes after the name" 'grep -qiE "^heard: Vesper .{0,12}the calculator" "$OUT/doze-many.txt"'
grep -h "^heard\|of sound\|loaded" "$OUT"/{name,doze,other,long,letters,german,arabic,doze-many}.txt

# the running app
echo '{"ai":"web","web_address":"http://127.0.0.1:9/v1","web_model":"none","by_name":true}' > "$DATA/settings.json"
if [ "$(uname -s)" = Linux ]; then
  pulseaudio --start --exit-idle-time=-1 2>/dev/null
  pactl load-module module-null-sink sink_name=room > /dev/null && pactl set-default-source room.monitor
fi
"$V" > "$OUT/app.txt" 2>&1 & APP=$!
sleep 7
if [ "$(uname -s)" = Linux ]; then
  parecord --device=room.monitor --file-format=wav "$OUT/room.wav" & ROOM=$!
  pactl list short source-outputs
  paplay --device=room "$OUT/other.wav"; sleep 2
  check "does nothing when people talk" '! grep -qi "calculator\|weather" "$DATA/vesper.log"'
  paplay --device=room "$OUT/name.wav"; sleep 8
  # this robot voice is missed about once in 12 times: then it calls again, as a person would
  grep -q "called by name" "$DATA/vesper.log" || { echo "called a second time"; paplay --device=room "$OUT/name.wav"; sleep 8; }
  import -window root "$OUT/calculator.png"; kill $ROOM
  "$T" screen > "$OUT/screen.txt" 2>&1
  check "opens the calculator when it hears that through the microphone" 'grep -q "Calculator" "$OUT/screen.txt"'
  head -3 "$OUT/screen.txt"; tail -4 "$DATA/vesper.log"
else
  check "says that there is no microphone" 'grep -q "speech: No microphone" "$DATA/vesper.log"'
fi
check "is still open" 'kill -0 $APP'
kill $APP 2>/dev/null
cp "$DATA/vesper.log" "$OUT/" 2>/dev/null
exit $BAD
