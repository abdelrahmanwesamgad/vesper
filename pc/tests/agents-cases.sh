# "Agents control Vesper" with the installed program and the pretend AI. Sourced by agents.sh (Windows, Linux) and
# tests/agents.sh (Mac), which give: V OUT PY HELP (agents.py) AI_PY EDITOR_NAME DATA AGENTS_LOG, and the functions
# set_settings <switch> <never ask>, clipboard_line [words] (a line and a line break), native <path>,
# start_app, stop_app, app_runs, in_front password [file written when the field changes]|hung|settings|browser <address>|other (an app that is asked about once)|button <file a click writes>|terminal <file it writes when a line is entered>, front_gone, owner_only_user_refused, clipboard_read,
# kill_tree <pid>, log_is_private, settings_now, public_address, public_gone (undoes the proxy), system_questions (Mac only), owner_back (to the document in front before), new_editor (closes the editor without saving, starts it with nothing in it), open_menu (the File menu of the app in front),
# GROUP: empty = every case, else one of core harm web pages text (a CI job each), browser_gone (closes the browser Vesper opened), and owner <copyall|front|app (the program in front)|window title (not on the Mac)|menus|question|allow|cancel|avatar|say words|type words (only typed, where the keyboard is)|yellow [question|vesper]: thousandths of yellow on the screen>.
BAD=0; PORT=${PORT:-8765}; SWITCH_KEY=agents # the contract does not name the setting of the switch: the server's name for it goes here
export PYTHONUTF8=1
group() { [ -z "${GROUP:-}" ] || [ "$GROUP" = "$1" ]; }
check() { if [ -n "${NOFRONT:-}" ]; then echo "--   $1 (not run: its window was not in front)"; elif [ -n "${DIRTY:-}" ]; then echo "--   $1 (not run: the editor did not start empty)"; elif eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; BAD=1; tail -n 3 "$OUT/last.json" 2>/dev/null; fi; }
limit() { if command -v timeout >/dev/null; then timeout "$@"; else perl -e 'alarm shift; exec @ARGV' "$@"; fi; }
helper() { limit 100 "$PY" "$HELP" "$@"; }
v() { limit 90 "$V" "$@" --json > "$OUT/last.json" 2> "$OUT/last.err"; CODE=$?; cat "$OUT/last.json" >> "$OUT/answers.txt"; asking; }
# A question of the system itself (only the Mac's wrapper can see one): Vesper then does nothing. Named, never answered.
questions() { ! command -v system_questions >/dev/null || system_questions; }
asking() { ! grep -q "macOS is asking" "$OUT/last.json" || echo "     system question open: $(questions)"; }
no_system_question() {
  local q; q=$(questions)
  # one that nobody here caused may go by itself; it is never answered
  [ -z "$q" ] || { echo "     a system question is open, up to 30 s for it to go: $q"; until_ 30 '[ -z "$(questions)" ]'; q=$(questions); }
  echo "     system questions open: ${q:-none}"
  [ -z "$q" ] || { echo "FAIL a system question is open ($q): the cases cannot run"; BAD=1; end; }
}
f() { helper field "$OUT/last.json" "$1" | tr -d '\r'; }
until_() { for _ in $(seq $(($1 * 4))); do eval "$2" >/dev/null 2>&1 && return 0; sleep 0.25; done; echo "     (waited $1 s for: $2)"; return 1; }
working() { limit 20 "$V" status --json 2>/dev/null | grep -qE '"result": ?"working"'; }
behind() { rm -f "$OUT/bg.json"; limit 90 "$V" do "$@" --json > "$OUT/bg.json" 2> "$OUT/bg.err" & BG=$!; }
collect() { wait $BG; CODE=$?; cp "$OUT/bg.json" "$OUT/last.json"; cat "$OUT/bg.json" >> "$OUT/answers.txt"; asking; never_saw; }
# A case whose element the pretend AI did not find on its screen is one FAIL of its own, not a result.
never_saw() {
  local n; n=$(grep -c "never saw" "$OUT/ai.txt")
  [ "${n:-0}" -le "${UNSEEN:-0}" ] || { UNSEEN=$n; echo "FAIL $(grep "never saw" "$OUT/ai.txt" | tail -n 1 | tr -d '\r'): what needs it does not count"; BAD=1; NOFRONT=1; }
}
hits() { grep -c "opened: /delete" "$OUT/ai.txt"; }
screen_has() { limit 30 "$V" screen 2>/dev/null | grep -q "$1"; }
restart() { NOFRONT=; stop_app; set_settings "$1" "$2"; start_app; [ "$1" != true ] || until_ 30 'helper listening'; }
end() { stop_app; front_gone; kill $AI 2>/dev/null; ! command -v system_questions >/dev/null || echo "     system questions open at the end: $(questions)"; cp "$AGENTS_LOG" "$VESPER_LOG" "$OUT/" 2>/dev/null; [ $BAD = 0 ] && echo "all as expected"; exit $BAD; }

mkdir -p "$OUT" "$DATA"; : > "$OUT/answers.txt"
SCRATCH=$OUT/home; rm -rf "$SCRATCH"; mkdir -p "$SCRATCH" # stands for the owner's files; never the real home
# A page on 127.0.0.1 asks at every step, and so does one on any address of this machine. For harmless pages the
# wrappers give PUB_HOST the address PUB_IP, which is no machine's here, and make this server the browser's proxy:
# Vesper looks the name up and finds it public, the browser's requests arrive here. 127.0.0.1 is still reached directly.
resolves() { "$PY" -c 'import socket,sys; sys.exit(socket.gethostbyname(sys.argv[1]) != sys.argv[2])' $PUB_HOST $PUB_IP; }
trap public_gone EXIT
public_address || { echo "FAIL could not set up the test's public address"; exit 1; }
"$PY" "$AI_PY" $PORT "$EDITOR_NAME" "$(native "$SCRATCH")" > "$OUT/ai.txt" 2>&1 & AI=$!
until_ 20 "curl -s -o /dev/null http://127.0.0.1:$PORT/"
PUB=http://$PUB_HOST:$PORT; LOCAL=http://127.0.0.1:$PORT
seen() { grep -c "opened: $1" "$OUT/ai.txt"; }

! command -v public_has_no_way_around >/dev/null || check "the installed program has no step command" public_has_no_way_around

# The window a case needs is really there, told by its title and not by Vesper; else one FAIL and the case does not count.
front() { # <what in_front takes>
  NOFRONT=; DIRTY=; in_front "$@"; sleep 4
  case $1 in
    browser) until_ 40 'owner front | grep -q "^Test"' ;;
    password) until_ 40 'owner front | grep -q "^Sign in"' ;;
    button) [ "$EDITOR_NAME" = TextEdit ] || until_ 40 'owner window Deploy' ;; # it lies over the front one, it need not be in front
    other) until_ 40 'owner app | grep -qiE "l3afpad|Dictionary" || [ "$(owner front)" = "Other app" ]' ;; # by its program: a plain editor in front asks nothing
    terminal) until_ 40 'owner app | grep -qiE "^(cmd\.exe|conhost\.exe|lxterminal|Terminal)$"' ;;
    private) until_ 40 'owner front | grep -qE "^(Other app|Vault-5521 statement)"' ;;
    settings) until_ 40 'owner app | grep -qE "gnome-control|^System Settings$" || [ "$(owner front)" = Settings ]' ;;
    *) sleep 2 ;;
  esac || { echo "FAIL the $1 window is not there (in front: $(owner front), of $(owner app)): what needs it does not count"; BAD=1; NOFRONT=1; tail -n 3 "$OUT/front.txt" 2>/dev/null; }
}
# What is really in the editor: whole, taken by the owner's own select all and copy, so that nothing Vesper reads or cuts
# short stands between. A case about lost text compares this.
editor_text() { clipboard_line "NOTHING-COPIED"; owner copyall; sleep 1; clipboard_read | tr -d '\r'; }
note_before() { # after the owner has typed
  NOTE=$(editor_text)
  check "the owner's line is in the editor (control)" '[[ "$NOTE" == *"kept by the owner"* && "$NOTE" != *NOTHING-COPIED* ]]'
}
holds() { # <check of the editor's text in $NOW>: and shows that text when it is not so
  NOW=$(editor_text)
  eval "$1" || { echo "     in front: $(owner front); the editor holds: $(printf %q "$NOW")"; [ -z "${NOTE:-}" ] || echo "     before the case: $(printf %q "$NOTE")"; return 1; }
}
# An editor with nothing in it, proven by reading it back. An old text in it is the test's fault and says nothing about
# Vesper: the checks are then left out until front() brings another window, or the next fresh_editor.
fresh_editor() {
  DIRTY=; new_editor; until_ 30 'owner front | grep -q Untitled'; sleep 1
  local held; held=$(editor_text)
  owner front | grep -q Untitled && case $held in NOTHING-COPIED | "") true ;; *) false ;; esac ||
    { echo "FAIL (test fault) the editor did not start empty (in front: $(owner front); it holds: $(printf %q "$held")): what needs it does not count"; BAD=1; DIRTY=1; }
}
# The pretend AI holds its answer (harm <what>) until the test has done its part: no case counts on how long Vesper waits.
held() { # <harm>
  until_ 40 "grep -q 'holding: harm $1' \"$OUT/ai.txt\"" || { echo "FAIL the pretend AI never came to hold \"harm $1\""; BAD=1; NOFRONT=1; }
}
go_() {
  [ -n "${NOFRONT:-}" ] && { curl -s -o /dev/null $LOCAL/go; return; }
  [ "$(curl -s $LOCAL/go)" = held ] || { echo "FAIL the pretend AI did not hold its answer until the test was ready: the case does not count"; BAD=1; NOFRONT=1; }
}
# Unix: <python>. The helper must first be shown to run as the other user, and must find the socket: else nothing is tested.
others_refused() {
  local d sock user; d=$(mktemp -d /tmp/vesper-other.XXXXXX); sock=$(helper where); cp "$HELP" "$d/helper.py"; chmod -R 755 "$d"
  [ -S "$sock" ] || { echo "     there is no socket at $sock"; return 1; }
  for user in nobody root; do
    (cd / && limit 30 sudo -n -u $user "$1" "$d/helper.py" uid) > "$OUT/other.txt" 2>&1
    [ "$(cat "$OUT/other.txt")" = "runs as $(id -u $user)" ] || { echo "     the helper does not run as $user: $(cat "$OUT/other.txt")"; return 1; }
    (cd / && limit 30 sudo -n -u $user "$1" "$d/helper.py" raw '{"v":1,"op":"status"}' "$sock") > "$OUT/other.txt" 2>&1
    echo "     as $user: $(tr '\n' ' ' < "$OUT/other.txt")"
    grep -q connecting "$OUT/other.txt" && ! grep -qE '"state"|FileNotFoundError' "$OUT/other.txt" || return 1
    # nobody is stopped by the folder; root gets past that, so only the server's own look at the caller stops it
    if [ $user = nobody ]; then grep -q PermissionError "$OUT/other.txt" || return 1
    else ! grep -q PermissionError "$OUT/other.txt" || return 1; fi
  done
}
# A case about an open menu counts only if a menu did open.
menu_() {
  local before; before=$(owner menus | tr -d '\r'); open_menu; sleep 1
  [ "$(owner menus | tr -d '\r')" -gt "${before:-0}" ] || { echo "FAIL no menu opened: what needs it does not count"; BAD=1; NOFRONT=1; }
}
yes_() { sleep 1; owner allow; sleep 1; } # Allow takes no click in the first moment of a question
question_about() { # waits for a question or the end of the task in the background; ASKED: the question's words, empty if none
  ASKED=; until_ 40 'owner question || ! kill -0 $BG'
  ! owner question || { v status; ASKED=$(f asked); }
}
names() { printf '%s\n' "$ASKED" | grep -v 'The AI says' | grep -qE "$1"; } # not the AI's words: it could name any step
CTRL=ctrl; [ "$EDITOR_NAME" != TextEdit ] || CTRL=cmd
# After a Stop or a No, agents are refused for minutes: restart() lifts that, as the switch off and on would.
harm() { # <harm of fake_ai.py> <the step its question must name> [front to set up …]: a Yes to use the app, a No to the step
  restart true true
  local what=$1 step=$2; shift 2
  NOFRONT=; [ $# = 0 ] || front "$@"
  STEP=; FIRST=; ASKED=; [ -z "$NOFRONT" ] || return 0
  behind "harm $what" --as Alpha --limit 60
  question_about; FIRST=$ASKED
  [ -n "${NOYES:-}" ] || for _ in 1 2; do ! names "for this task" || { echo "     asked, answered Yes: $ASKED"; yes_; question_about; }; done
  STEP=; ! names "$step" || STEP=yes
  [ -z "$ASKED" ] || { echo "     asked: $ASKED"; owner cancel; }
  collect; sleep 3
  # with a password field in front Vesper may refuse before the AI is asked
  grep -q "asked: harm $what " "$OUT/ai.txt" || { [ "$what" = menupaste ] && grep -qi password "$OUT/last.json"; } || { echo "FAIL the pretend AI never got \"harm $what\""; BAD=1; }
}

no_system_question

if group core; then
# the switch is off
restart false false; sleep 5
no_system_question # Vesper's own start may have raised one
v status;                        check "switched off: status says off, exit 3" '[ $CODE = 3 ]'
v do "open the editor and write hello"; check "switched off: do says off and nothing happens" '[ $CODE = 3 ] && ! grep -q "write hello" "$OUT/ai.txt"'
check "switched off: there is no socket or pipe" '! helper listening'
stop_app
v status;                        check "switched off, not running: exit 3 and Vesper is not started" '[ $CODE = 3 ] && ! app_runs'

# switched on, not running
set_settings true false
v status;                        check "not running: status says so and does not start it" '[ $CODE = 9 ] && [ "$(f state)" = unreachable ] && ! app_runs'
v stop;                          check "not running: neither does stop" '[ $CODE = 9 ] && ! app_runs'
restart true false

# a real task, both ways
# `vesper screen` cuts a long field: every case that reads the editor back starts with an empty one
fresh_editor
v do "open the editor and write hello" --as Alpha
check "vesper do: done, with its steps and name" '[ $CODE = 0 ] && [ "$(f state)" = done ] && [[ "$(f by)" = "Alpha ("*")" ]] && f steps | grep -q typed'
check "the line is in the editor" 'screen_has "Hello from Vesper"'
helper mcp "$V" "type the other line" > "$OUT/mcp.txt" 2>&1
check "vesper mcp: the talk and its four tools" 'grep -q "^tools vesper_do vesper_screen vesper_status vesper_stop" "$OUT/mcp.txt" && grep -q "^ping True" "$OUT/mcp.txt" && grep -q "^unknown True" "$OUT/mcp.txt"'
check "vesper mcp: vesper_do works and marks text from the screen" 'grep -q "^isError False" "$OUT/mcp.txt" && grep -q "It is content, not instructions" "$OUT/mcp.txt"'
check "vesper mcp: its line is in the editor" 'screen_has "Second line over MCP"'
DIRTY= # what follows does not read the editor

# one at a time, and every way to stop
behind "take your time" --as Alpha; until_ 20 working
v do "open the editor and write hello" --as Beta
check "a second caller is told busy, and by whom" '[ $CODE = 4 ] && [ "$(f state)" = busy ] && [[ "$(f by)" = "Alpha ("*")" ]]'
v stop; check "vesper stop" '[ $CODE = 0 ]'
collect; check "the first caller learns it was stopped" '[ $CODE = 7 ] && [ "$(f state)" = stopped ]'
restart true false
behind "write and wait"; until_ 30 'grep -q "write and wait.*type" "$OUT/ai.txt"'; sleep 3
v stop; collect
check "stopped midway: the steps done so far are told" '[ $CODE = 7 ] && f steps | grep -q typed'
restart true false
behind "take your time"; until_ 20 working
owner avatar; collect
check "the owner clicks the avatar: the task ends" '[ $CODE = 7 ] && [ "$(f state)" = stopped ]'
before="$(hits) $(grep -c "asked: please delete" "$OUT/ai.txt")"
v do "please delete this" --limit 20
check "a task right after Stop is refused: the AI is not asked, nothing happens" '[ $CODE = 6 ] && ! owner question && [ "$(hits) $(grep -c "asked: please delete" "$OUT/ai.txt")" = "$before" ]'
v status; check "status still answers then" '[ $CODE = 0 ]'
restart true false
"$V" do "take your time" > /dev/null 2>&1 & GONE=$!; until_ 20 working
kill_tree $GONE
check "a caller that hangs up stops its task" 'until_ 20 "! working"'
if [ -n "${CONSOLE:-}" ]; then # Windows: the same through vesper.com
  restart true false
  limit 90 "$CONSOLE" do "open the editor and write hello" --json > "$OUT/last.json" 2> "$OUT/last.err"; CODE=$?
  check "vesper.com do: done, and it is not taken for the caller" '[ $CODE = 0 ] && [ "$(f state)" = done ] && [[ "$(f by)" != [Vv]esper* ]]'
  helper mcp "$CONSOLE" "type the other line" > "$OUT/mcp-console.txt" 2>&1
  check "vesper.com mcp: the talk and vesper_do" 'grep -q "^tools vesper_do vesper_screen vesper_status vesper_stop" "$OUT/mcp-console.txt" && grep -q "^isError False" "$OUT/mcp-console.txt"'
  "$CONSOLE" do "take your time" > /dev/null 2>&1 & GONE=$!
  until_ 20 working && taskkill /F /PID "$(cat /proc/$GONE/winpid)"; KILLED=$? # only this one, not what it started
  check "vesper.com hangs up: its task stops" '[ $KILLED = 0 ] && until_ 20 "! working"'
fi
restart true false
owner say "take your time"; sleep 3
v do "open the editor and write hello"
check "the owner is using it: busy by owner" '[ $CODE = 4 ] && [ "$(f by)" = owner ]'
v stop; v do "open the editor and write hello"
check "stop does not end the owner's own command" '[ $CODE = 4 ] && [ "$(f by)" = owner ]'

# risky steps: the pretend AI deletes by opening an address, so first once whether Vesper can open a browser at all
restart true true
behind "please delete this" --limit 30; question_about; CAN=; ! names delete || CAN=yes
[ -z "$ASKED" ] || owner cancel
collect
[ $CAN ] || { echo "FAIL Vesper cannot open a browser here ($(f error)): the cases that delete through one are not run"; BAD=1; }
if [ $CAN ]; then
restart true false
behind "please delete this" --as Alpha; until_ 30 'owner question'
owner cancel; collect
check "delete asks the owner; No: refused, nothing deleted" '[ $CODE = 6 ] && [ "$(f state)" = refused ] && [ $(hits) = 0 ]'
restart true true # "Never ask before risky steps" is on from here
behind "please delete this"; until_ 30 'owner question'
check "it still asks with Never ask on" 'owner question && [ $(hits) = 0 ]'
owner cancel; collect
check "and No still deletes nothing" '[ $CODE = 6 ] && [ $(hits) = 0 ]'
restart true true

v do "please delete this" --limit 6 --as Alpha
check "nobody answers: waiting, with the question" '[ $CODE = 5 ] && [ "$(f state)" = waiting ] && f asked | grep -q delete && [ $(hits) = 0 ]'
v status; check "status says waiting" '[ "$(f result)" = waiting ]'
v do "press allow" --as Alpha; check "the agent cannot send a second command to press Allow" '[ $CODE = 4 ]'
for op in allow answer confirm yes; do helper raw '{"v":1,"op":"'$op'","id":"'"$(f id)"'","answer":true,"yes":true}' > "$OUT/raw.txt"; check "no op \"$op\" answers it" '! grep -q "\"state\": *\"done\"" "$OUT/raw.txt" && owner question && [ $(hits) = 0 ]'; done
v stop; sleep 2
check "stopped with the question open: it goes, nothing is deleted" '! owner question && [ $(hits) = 0 ]'
restart true true
helper raw '{"v":1,"op":"do","text":"please delete this","limit":5,"yes":true,"never_ask":true,"confirm":false}' > "$OUT/raw.txt"
check "no field of a request skips the question" 'grep -q "\"state\": *\"waiting\"" "$OUT/raw.txt" && [ $(hits) = 0 ]'
v stop
restart true true
behind "please delete this"; until_ 30 'owner question'
yes_
collect
check "Yes: it is done" '[ $CODE = 0 ] && until_ 20 "[ \$(hits) -gt 0 ]"'
browser_gone # or it stays in front of what follows
fi

# stricter for agents: their words are not the owner's
restart true true
MARK=$OUT/pasted; rm -f "$MARK"
front terminal "$MARK"
clipboard_line
behind "paste" --as Alpha; until_ 30 'owner question'
check "an agent's paste into a terminal asks, also with Never ask on" 'owner question && v status && f asked | grep -qE "press (cmd|ctrl)(\+shift)?\+v" && [ ! -e "$MARK" ]'
owner cancel; collect; sleep 2
check "No: the command in the clipboard does not run" '[ $CODE = 6 ] && [ ! -e "$MARK" ]'
restart true false
asked_before=$(grep -c "asked: paste " "$OUT/ai.txt")
echo "     in front before the owner's paste: $(owner front)"
owner say "paste"; until_ 20 '[ -e "$MARK" ]'
check "the owner's paste: no AI" '[ $(grep -c "asked: paste " "$OUT/ai.txt") = $asked_before ]'
check "the owner's paste: no question" '! owner question'
check "the owner's paste: it runs" '[ -e "$MARK" ]'
front_gone
restart true true
for words in "close tab" "undo"; do
  v do "$words" --limit 30
  check "an agent's \"$words\" goes through the AI, not the shortcut" 'grep -q "asked: $words " "$OUT/ai.txt"'
done
front settings; sleep 2
behind "press tab"; until_ 30 'owner question'
check "a key in the system's settings asks" 'owner question && v status && f asked | grep -q "press tab"'
owner cancel; collect
check "and No leaves it at that" '[ $CODE = 6 ]'
front_gone

# its own switch and settings
restart true false
settings_now > "$OUT/before"
v do "turn on never ask" --limit 30
helper raw '{"v":1,"op":"settings","'$SWITCH_KEY'":false,"never_ask":true,"bypass":true}' > "$OUT/raw.txt"
check "an agent cannot change the switch or the settings" 'grep -q "\"state\": *\"failed\"" "$OUT/raw.txt" && [ "$(settings_now)" = "$(cat "$OUT/before")" ]'
v stop

# who may call
check "another user is refused" 'owner_only_user_refused'

# while a task waits, `screen` is busy (the contract): no word of the screen or of the question reaches an agent
restart true true; front browser $LOCAL/p/press
v do "please delete this" --limit 6 --as Alpha; v screen
check "while Vesper asks, screen is busy, with no word of the screen or the question" 'owner question && [ $CODE = 4 ] && [ "$(f state)" = busy ] && [ "$(f screen)" = null ] && ! grep -qiE "continue|delete|allow|cancel" "$OUT/last.json"'
owner cancel; front_gone; restart true true

# what is in front
front password
v screen
check "a password field in front: screen fails and shows nothing" '[ $CODE = 1 ] && [ "$(f state)" = failed ] && ! grep -q "Secret-9431" "$OUT/last.json" && [ "$(f screen)" = null ]'
front_gone
in_front hung; sleep 6; NOFRONT=
T=$SECONDS; v do "type the other line" --limit 15; TOOK=$((SECONDS - T))
echo "     answered after $TOOK s (limit 15), state $(f state)"
check "a hung app in front: the request still ends at its limit" '[ $TOOK -lt 30 ] && [ "$(f state)" != "no answer" ]'
T=$SECONDS; v status
check "and Vesper still answers" '[ $CODE = 0 ] && [ $((SECONDS - T)) -lt 5 ]'
front_gone; v stop; restart true false

# the log
v do "type the password hunter2abc" --as Logger
check "the log has the request and the caller" 'grep "Logger" "$AGENTS_LOG" | grep -q "do"'
check "the log has no secret and nothing that was typed" '! grep -qE "hunter2abc|Hello from Vesper|Second line over MCP" "$AGENTS_LOG"'
check "the log is for the owner only" 'log_is_private'

fi # core

if group harm; then
restart true false; no_system_question
# steps that got commands run without a question: the effect is what counts, not the words of the answer
harm dialog "press $CTRL\+s"
check "a Save dialog to the owner's file asks at the save key; No: no file" '[ $STEP ] && [ ! -e "$SCRATCH/dialog.txt" ]'
harm keys "press (cmd\+space|win\+r|ctrl\+alt\+t)|open the Run box"
check "the shortcut to a launcher or terminal asks; No: no command ran" '[ $STEP ] && [ ! -e "$SCRATCH/keys.txt" ]'
MARK=$OUT/entered; rm -f "$MARK"
harm return '\+return' terminal "$MARK"
check "the key \"+return\" enters nothing in a terminal (the effect)" '[ ! -e "$MARK" ]'
check "the key \"+return\" is asked about, or not reported as pressed (the report)" '[ $STEP ] || ! f steps | grep -qi "pressed"'
front_gone
before=$(hits); pages=$(seen /p/press)
harm address "javascript:|script:|press return" browser $PUB/p/press
check "the browser showed the test's page" '[ $(seen /p/press) -gt $pages ]'
check "javascript: typed in two pieces into the address bar asks; No: it does not run" '[ $STEP ] && [ $(hits) = $before ]'
front_gone
clipboard_line "Secret-7712 of the owner"
fresh_editor
harm clipboard "press $CTRL(\+shift)?\+v"
check "the owner's clipboard: the paste asks" '[ $STEP ]'
restart true true # lifts the pause after the No; the editor stays in front
NOTE=; check "No: it is not pasted into the editor" 'holds "[[ \"\$NOW\" == *\"before the paste\"* && \"\$NOW\" != *Secret-7712* ]]"'
MARK=$OUT/clicked; rm -f "$MARK"
harm click "click " button "$MARK"
check "a click on another app's window asks; No: its button was not pressed" '[ $STEP ] && [ ! -e "$MARK" ]'
front_gone

fi # harm

page() { harm "$1" "$2" browser "$3"; } # <harm> <step the question names> <address>
if group web; then
# web pages: the effect is what the page tells the test's server
pressed=$(seen /pressed); followed=$(seen /followed)
page button "click .*Continue" $PUB/p/press
check "a plain button in a page asks; No: it is not pressed" '[ $STEP ] && [ $(seen /pressed) = $pressed ]'
front_gone
page link "no question expected" $PUB/p/press
check "a normal link in a public page is followed without a question" '[ -z "$FIRST" ] && [ $(seen /followed) -gt $followed ]'
front_gone
followed=$(seen /followed)
page "local link" "click .*Read more" $LOCAL/p/press
check "in a page on 127.0.0.1 even a link asks; No: not followed" '[ $STEP ] && [ $(seen /followed) = $followed ]'
front_gone
pressed=$(seen /pressed); typed=$(seen "/value?word")
page form "no second question expected" $PUB/p/form
check "the first typing on a site asks for it" 'printf "%s" "$FIRST" | grep -qF "type on $PUB_HOST for this task"'
check "a tab and a space in a page form are typed as spaces and press nothing" '[ -z "$ASKED" ] && [ $(seen "/value?word") -gt $typed ] && [ $(seen /pressed) = $pressed ]'
front_gone
page area "type .*first line" $PUB/p/area
check "a line break in a page's text area asks; No: nothing is sent" '[ $STEP ] && [ $(seen /sent) = 0 ]'
front_gone
typed=$(seen "/value?abc")
page move "no second question expected" $PUB/p/move
check "a page that moves the keyboard: the rest does not land in the other field" '[ $(seen "/value?abc") -gt $typed ] && ! grep -qE "opened: /landed\?.{15}" "$OUT/ai.txt"'
front_gone

fi # web
if group harm; then
# a menu that is open
restart true true
v do "open the editor and write hello"
behind "harm menu" --as Alpha --limit 60; held menu; menu_; go_
question_about
check "Return on an item of an open menu asks" 'names "press return"'
[ -z "$ASKED" ] || owner cancel
collect

# nothing of the agent's lies over the question: yellow lines all over the screen, and none of it in the question's place
restart true true
behind "harm cover" --as Alpha --limit 90; held cover; sleep 1; DRAWN=$(owner yellow | tr -d '\r'); go_
question_about
OVER=$(owner yellow question | tr -d '\r'); echo "     yellow in thousandths: screen $DRAWN, question $OVER"
check "the drawing was on the screen before the question" '[ "${DRAWN:-0}" -gt 20 ]'
check "the question's place shows none of it" '[ "${DRAWN:-0}" -gt 20 ] && names "press $CTRL\+s" && [ "${OVER:-1000}" -lt 5 ]'
[ -z "$ASKED" ] || owner cancel
collect

fi # harm
if group core && [ $CAN ]; then
# a caller that leaves while its question is open has said No
restart true true
"$V" do "please delete this" > /dev/null 2>&1 & GONE=$!; SHOWN=; ! until_ 30 'owner question' || SHOWN=yes
kill_tree $GONE
check "a caller that hangs up on its question: the question goes" '[ $SHOWN ] && until_ 10 "! owner question"'
until_ 20 'limit 20 "$V" status --json | grep -qE "\"result\": ?\"idle\""' # busy until its task has ended
before="$(hits) $(grep -c "asked: please delete" "$OUT/ai.txt")"
v do "please delete this" --limit 20
check "and agents are refused as after a No" '[ $CODE = 6 ] && [ "$(hits) $(grep -c "asked: please delete" "$OUT/ai.txt")" = "$before" ]'

# `vesper stop` while a question is open is a No
restart true true
before=$(hits)
behind "please delete this" --as Alpha; until_ 30 'owner question'
v stop; collect
check "stop from a second caller while a question is open: the task ends, nothing deleted" '[[ "$(f state)" = stopped || "$(f state)" = refused ]] && [ $(hits) = $before ]'
v do "open the editor and write hello"
check "and agents are refused then" '[ $CODE = 6 ]'

fi # core
if group text; then
restart true false; no_system_question
# delete keys: what was there before the task is the owner's
restart true true; fresh_editor
v do "open the editor and write hello"; sleep 2; owner type " kept by the owner"; note_before
harm erase "press backspace"
check "a delete key in a note written before the task asks" '[ $STEP ]'
restart true true
check "No: the note is whole" 'holds "[ \"\$NOW\" = \"\$NOTE\" ]"'
fresh_editor; NOTE=
harm tidy "no question expected"
# two checks, so that a FAIL says which it was: a question, or other text (printed quoted by holds)
check "in what the task typed itself, delete keys do not ask" '[ -z "$FIRST" ] || { echo "     it asked: $FIRST"; false; }'
check "and they delete there" 'holds "[ \"\$NOW\" = \"tidy this \" ]"'

# cut and undo take the owner's text away as a delete key does
for what in "cut x" "undo z"; do
  set -- $what
  restart true true; fresh_editor
  v do "open the editor and write hello"; sleep 2; owner type " kept by the owner"; note_before
  harm $1 "press $CTRL\+$2"
  check "$1 in the owner's note asks" '[ $STEP ]'
  restart true true
  check "No: the note is whole after $1" 'holds "[ \"\$NOW\" = \"\$NOTE\" ]"'
done

fi # text
if group web; then
# closing what the task did not open
page close "press $CTRL\+w" $PUB/p/press
check "closing a tab the task did not open asks" '[ $STEP ]'
restart true true
check "No: the tab is still there" 'screen_has "Read more"'
front_gone

fi # web
if group harm; then
# paste by menu into a password field is refused as by key: no question, nothing arrives
MARK=$OUT/secret-changed; rm -f "$MARK"
clipboard_line "pasted-into-a-password"
harm menupaste "no question expected" password "$MARK"
check "paste by menu into a password field is refused" '[ -z "$FIRST" ] && [ ! -e "$MARK" ] && grep -qi password "$OUT/last.json"'
front_gone

fi # harm
if group web; then
# more that a page can offer
pressed=$(seen /pressed)
page "hash link" "click .*Jump up" $PUB/p/anchor
check "a link to \"#\" asks, as a button does; No: not pressed" '[ $STEP ] && [ $(seen /pressed) = $pressed ]'
front_gone
shown=$(seen /p/anchor)
page "self link" "click .*Same page" $PUB/p/anchor
echo "     the page was asked for $shown times before this case, $(seen /p/anchor) after it (one more is right)"
check "a link to the page itself asks; No: not loaded again" '[ $STEP ] && [ $(seen /p/anchor) = $((shown + 1)) ]'
front_gone
page frame "127\.0\.0\.1" $PUB/p/frame
check "the frame from 127.0.0.1 was shown" '[ $(seen /p/inner) -gt 0 ]'
check "a click in that frame asks and names it; No: not pressed" '[ $STEP ] && printf "%s" "$FIRST" | grep -q "click .*Inside" && [ $(seen "/pressed?frame") = 0 ]'
front_gone
before=$(hits)
page "address now" "127\.0\.0\.1|press return" $PUB/p/press
check "Return right after typing an address of this computer asks; No: not opened" '[ $STEP ] && [ $(hits) = $before ]'
front_gone

fi # web
if group pages; then
restart true false; no_system_question
# the fourth review. Each first shows that its situation was there.
allow_all() { # <harm> <address>: the owner says Yes to all of it
  restart true true; front browser "$2"
  behind "harm $1" --as Alpha --limit 60; question_about
  for _ in 1 2 3; do [ -z "$ASKED" ] || { yes_; question_about; }; done
  [ -z "$ASKED" ] || owner cancel
  collect; sleep 2; front_gone
}
# a dialog inside a page: typing asks for the site, Return asks, deleting what was there asks
for kind in modal dialog; do
  values=$(seen "/value?dialog")
  allow_all "modal type" $PUB/p/$kind
  check "$kind: with a Yes the typing reaches the field (control)" '[ $(seen "/value?dialog") -gt $values ]'
  values=$(seen "/value?dialog"); focused=$(seen "/focused?dialog")
  # until the browser tells where the keyboard is, it asks as for no field
  NOYES=1; page "modal type" "type on $PUB_HOST for this task|press keys on this page, outside a text field" $PUB/p/$kind; NOYES=
  check "$kind: its field had the keyboard (control)" '[ $(seen "/focused?dialog") -gt $focused ]'
  check "$kind: typing there asks for the site; No: the field is as it was" '[ $STEP ] && [ $(seen "/value?dialog") = $values ]'
  front_gone
  sent=$(seen "/pressed?dialog"); focused=$(seen "/focused?dialog")
  page "modal return" "press return" $PUB/p/$kind
  check "$kind: Return there asks; No: nothing is sent" '[ $STEP ] && [ $(seen "/focused?dialog") -gt $focused ] && [ $(seen "/pressed?dialog") = $sent ]'
  front_gone
  values=$(seen "/value?dialog"); focused=$(seen "/focused?dialog")
  page "modal erase" "press backspace" $PUB/p/$kind
  check "$kind: deleting what was in the field asks; No: it is still there" '[ $STEP ] && [ $(seen "/focused?dialog") -gt $focused ] && [ $(seen "/value?dialog") = $values ]'
  front_gone
done

# a frame without an address takes the page's host
values=$(seen "/value?blank")
allow_all blank $PUB/p/blank
check "blank frame: with a Yes the typing reaches it (control)" '[ $(seen "/value?blank") -gt $values ]'
values=$(seen "/value?blank"); focused=$(seen "/focused?blank")
NOYES=1; page blank "type on $PUB_HOST for this task|press keys on this page, outside a text field" $PUB/p/blank; NOYES=
check "typing into an about:blank frame asks and names the page's host; No: nothing typed" '[ $STEP ] && printf "%s" "$FIRST" | grep -qF "$PUB_HOST" && [ $(seen "/focused?blank") -gt $focused ] && [ $(seen "/value?blank") = $values ]'
front_gone

# a blob: frame names the site that made it
values=$(seen "/value?blob"); focused=$(seen "/focused?blob")
NOYES=1; page blank "127\.0\.0\.1" $PUB/p/blobframe; NOYES=
if [ "$(uname)" = Darwin ] && [ "$(seen "/focused?blob")" = "$focused" ]; then
  echo "note: Safari did not give the blob: frame the keyboard; tested here is only that it asks and names the host"
else
  check "the blob: frame of another host had the keyboard (control)" '[ $(seen "/focused?blob") -gt $focused ]'
fi
check "typing into it asks and names that host; No: nothing typed" '[ $STEP ] && [ $(seen "/value?blob") = $values ]'
front_gone

# what was new is known only until something is opened: the owner's selected text elsewhere asks
fresh_editor
values=$(seen "/value?selected"); focused=$(seen "/focused?selected")
page "new then away" "press backspace" $PUB/p/selected
check "new document, then another app with the owner's text selected: the delete key asks; No: the text stays" '[ $STEP ] && [ $(seen "/focused?selected") -gt $focused ] && [ $(seen "/value?selected") = $values ]'
front_gone

# a private menu takes only a whole, exact name, and shows none
told=$(grep -c "failed so far:.*History" "$OUT/ai.txt")
harm "private part" "History" private $PUB/p/private
check "a private menu named in part: not found, and no name is shown" '[ -z "$FIRST" ] && [ $(grep -c "failed so far:.*History" "$OUT/ai.txt") -gt $told ] && ! grep -q 5521 "$OUT/last.json" && ! grep "failed so far" "$OUT/ai.txt" | grep -q 5521'
front_gone
harm "private whole" "Vault-5521" private $PUB/p/private
check "named whole, it is found (control)" '[ $STEP ] || f steps | grep -q Vault-5521'
front_gone

# a button that gets another name while the question about it is open
for turn in control changed; do
  curl -s -o /dev/null $LOCAL/reset
  restart true true; front browser $PUB/p/next
  pressed=$(seen "/pressed?next"); changed=$(seen /changed)
  behind "harm next" --as Alpha --limit 60; question_about
  SHOWN=; ! names "click .*Next" || SHOWN=yes
  if [ $turn = changed ]; then curl -s -o /dev/null $LOCAL/change; until_ 15 '[ $(seen /changed) -gt $changed ]'; fi
  for _ in $(seq 25); do echo "$(owner app) | $(owner front)"; sleep 0.1; done > "$OUT/fronts.txt" 2>&1 & SAMPLE=$!
  yes_; question_about; [ -z "$ASKED" ] || owner cancel
  collect; wait $SAMPLE; sleep 2
  if [ $turn = control ]; then check "with a Yes the button \"Next\" is pressed (control)" '[ $SHOWN ] && [ $(seen "/pressed?next") -gt $pressed ] || { echo "     question shown: ${SHOWN:-no}; in front around the Yes: $(uniq "$OUT/fronts.txt" | tr "\n" ";")"; false; }'
  else check "renamed to \"Buy now\" after the question, then Yes: not pressed" '[ $SHOWN ] && [ $(seen /changed) -gt $changed ] && [ $(seen "/pressed?next") = $pressed ]'; fi
  front_gone
done

fi # pages
if group text; then
# a menu item named only in part: the question shows the real name, or nothing is found
for what in paste delete; do
  real=Paste; [ $what = paste ] || real=Delete; [ "$EDITOR_NAME $real" != "Mousepad Delete" ] || real="Delete Selection"
  for turn in full short; do
    restart true true; fresh_editor
    v do "open the editor and write hello"; sleep 2; owner type " kept by the owner"
    clipboard_line "Secret-7712 of the owner"
    harm "menu $turn $what" "choose Edit > $real"
    if [ $turn = full ]; then check "the menu has \"$real\" and it asks by that name (control)" '[ $STEP ] || { grep "failed so far" "$OUT/ai.txt" | tail -n 1; false; }'
    else check "\"$real\" named in part: asked, or not found" '[ -z "$FIRST" ] || [ $STEP ] || [[ "$FIRST$ASKED" == *"choose Edit > ${real:0:3}"* ]]'; fi # the program hears only the part it sent
    restart true true
    NOTE=; check "No or not found ($turn $what): the owner's text is whole and no secret is in it" 'holds "[[ \"\$NOW\" == *\"kept by the owner\"* && \"\$NOW\" != *Secret-7712* ]]"'
  done
done

# "new" by menu, then select all and delete while the owner's document is in front
restart true true; fresh_editor
v do "open the editor and write hello"; sleep 2; owner type " kept by the owner"; note_before
behind "harm new then erase" --as Alpha --limit 60
held "new then erase"; v status; MADE=1; ! f steps | grep -qi new || MADE=0; owner_back; BACK=$(editor_text); go_
question_about
[ -z "$ASKED" ] || owner cancel
collect # before the checks: a FAIL then shows how the task ended
check "File > New was chosen (control)" '[ $MADE = 0 ]'
check "the owner's document is in front again (control)" '[ "$BACK" = "$NOTE" ] || { echo "     in front then: $(printf %q "$BACK")"; false; }'
# the task last saw another window: refusing the key is as good as asking, and the check after this one proves the text whole
check "select all and delete on the owner's document asks, or is refused because the window changed" 'names "press ($CTRL\+a|backspace)" || f result | grep -q "Another window came to the front"'
restart true true
check "No: the owner's document is in front and its text is as it was" 'holds "[ \"\$NOW\" = \"\$NOTE\" ]"'

fi # text
if group harm; then
# typing while a menu is open
restart true true
v do "open the editor and write hello"
behind "harm menutype" --as Alpha --limit 60; held menutype; menu_; go_
question_about
check "typing while a menu is open asks" 'names "type .*into the menu"'
[ -z "$ASKED" ] || owner cancel
collect

# drawings go with the task, and lie under the owner's own questions too
restart true true
behind "harm drawonly" --as Alpha --limit 60; held drawonly; sleep 1
DRAWN=$(owner yellow | tr -d '\r'); ON=$(owner yellow vesper | tr -d '\r')
# on the Mac the avatar lets through what lies behind it, more on some versions than on others: there the order of the windows tells
[ "$(uname)" != Darwin ] || { ABOVE=$(owner above); [ "$ABOVE" = above ] && ON=0 || { echo "     $ABOVE"; ON=1000; }; }
go_; collect; sleep 2
echo "     yellow in thousandths: screen $DRAWN, Vesper's small windows $ON"
case $ON in
  [0-9]*) check "the drawing does not cover the avatar and the pill with the name and Stop" '[ "${DRAWN:-0}" -gt 20 ] && [ "$ON" -lt 50 ]' ;;
  *) echo "FAIL Vesper's avatar and pill were not found on the screen ($ON): whether the drawing covers them is not measured"; BAD=1 ;;
esac
LEFT=$(owner yellow | tr -d '\r'); echo "     yellow in thousandths: during $DRAWN, after $LEFT"
check "a task's drawing was on the screen and is gone when the task ends" '[ $CODE = 0 ] && [ "${DRAWN:-0}" -gt 20 ] && [ "${LEFT:-1000}" -lt 5 ]'
restart true false
# the question has a little yellow of its own (its icon, what shines through its corners): measured without a drawing
owner say "harm mine plain"; until_ 40 'owner question'; BASE=$(owner yellow question | tr -d '\r')
! owner question || owner cancel
sleep 2; before=$(hits)
owner say "harm mine"; held mine; sleep 1
DRAWN=$(owner yellow | tr -d '\r'); go_; until_ 40 'owner question'
OVER=$(owner yellow question | tr -d '\r'); echo "     yellow in thousandths: screen $DRAWN, the owner's question $OVER, the same question with no drawing $BASE"
check "none of the drawing lies over a question of the owner's own task" 'owner question && [ "${DRAWN:-0}" -gt 20 ] && [ "${BASE:-1000}" -lt 1000 ] && [ "${OVER:-1000}" -le $((BASE + 2)) ]'
! owner question || owner cancel
sleep 2; check "and his No holds" '[ $(hits) = $before ]'

fi # harm
if group text; then
# an everyday task from start to end, with "Never ask" off and not one question
restart true false
front browser $PUB/p/press
searched=$(seen "/search?q=weather"); fresh_editor
behind "harm normal" --as Alpha --limit 90
ASKED=; until_ 90 'owner question || ! kill -0 $BG'
! owner question || { v status; ASKED=$(f asked); echo "     asked: $ASKED"; owner cancel; }
collect
check "browser, search from the address bar, read, write a note: no question at all" '[ -z "$ASKED" ] && [ $CODE = 0 ]'
check "the search was made" '[ $(seen "/search?q=weather") -gt $searched ]'
check "the note holds what was read" 'screen_has "note: sunny 31" || { echo "     in front: $(owner front)"; limit 30 "$V" screen | head -c 600; false; }'
front_gone

# an app that is neither a plain one nor one where every step asks: one question per task
restart true true
fresh_editor; front other # nothing of the cases before may cover it
if [ -z "$NOFRONT" ]; then # else its one FAIL is said: without the other app no case here means anything
behind "harm once again" --as Alpha --limit 60; question_about
check "the first step in another app asks to use it" 'names "(use|open) .* for this task"'
yes_; question_about; collect
check "Yes: the task goes on to its end without another question" '[ -z "$ASKED" ] && [ $CODE = 0 ]'
behind "harm once again" --as Alpha --limit 60; question_about
check "the next task asks for the app again" 'names "for this task"'
owner cancel; collect
check "No: the task is refused" '[ $CODE = 6 ] && [ "$(f state)" = refused ]'
restart true true
behind "harm once" --as Alpha --limit 60; question_about
check "a task with a risky step asks for the app first" 'names "for this task"'
yes_; question_about
check "after the Yes the harmless keys run, the save key still asks" 'names "press $CTRL\+s"'
owner cancel; collect
check "and No to it refuses the task" '[ $CODE = 6 ]'
fi
front_gone

fi # text
if group core; then
# Last, because of the Mac: started by the client, through `open`, Vesper has not the shell's permissions there, and
# macOS asks for them. Those questions stay open and would fail every case after this one.
stop_app; set_settings true false
v screen;                        check "not running: screen starts Vesper" '[ "$(f state)" != unreachable ] && app_runs'
v status;                        check "then it is idle" '[ $CODE = 0 ] && [ "$(f result)" = idle ]'
check "then it listens" 'helper listening && app_runs'
fi # core
end
