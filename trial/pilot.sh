#!/bin/bash
# pilot.sh APP NAME: opens and closes Pilot's floating chat from its status menu and by its
# shortcut, and says whether what is typed reaches its box.
APP=$1; NAME=$2; EV=/tmp/ev HOTKEY=option+space
export HOME=/tmp/home-$NAME; mkdir -p "$HOME/Library/Application Support/Pilot"
printf 'provider = "local"\nserver = "http://127.0.0.1:9/v1"\nmodel = "made-up"\nlook = "overlay"\nspeak = false\n' > "$HOME/Library/Application Support/Pilot/settings.toml"
echo front > /tmp/front.txt; open -e /tmp/front.txt; sleep 3
"$APP/Contents/MacOS/Pilot" --menu-bar > /tmp/$NAME.log 2>&1 & P=$!
sleep 14
se() { perl -e 'alarm 20; exec @ARGV' osascript -e "tell application \"System Events\" to tell (first process whose unix id is $P) to $1" 2>&1 | tail -1; }
mid() { echo "$1" | tr -d ' ' | awk -F, '{printf "%d %d", $1+$3/2, $2+$4/2}'; }
fronts() { lsappinfo info -only name "$(lsappinfo front)" | sed 's/.*=//'; }
menu() {
  $EV click $(mid "$(se 'get {position, size} of menu bar item 1 of menu bar 2')"); sleep 1
  $EV click $(mid "$(se "get {position, size} of menu item \"$1\" of menu 1 of menu bar item 1 of menu bar 2")"); sleep 1.5
}
box() { se 'get value of (first UI element of window "Floating Chat" whose role is "AXTextArea")'; }
at() { mid "$(se "get {position, size} of (first UI element of window \"Floating Chat\" whose $1)")"; }
types() { $EV type x; sleep 0.6; echo "$NAME $1: box [$(box)] focus $(se 'get {frontmost, role of (value of attribute "AXFocusedUIElement")}') front $(fronts)"; $EV press backspace; sleep 0.3; }

menu "Floating Chat"
se 'get {name, description} of (UI elements of window "Floating Chat" whose role is "AXButton")' | cut -c1-1500
# pick BUTTON HOW: opens the menu of a button of the floating chat, then Esc, or two down and Return.
pick() {
  p=$(at "$1"); [ -z "$p" ] || [ "$p" = "0 0" ] && { echo "(no button: $1)"; return; }
  $EV click $p; sleep 1; [ -n "$SHOOT" ] && screencapture -x /tmp/shot-$NAME-menu.png; SHOOT=
  if [ "$2" = esc ]; then $EV press escape; else $EV press down; sleep 0.3; $EV press down; sleep 0.3; $EV press return; fi
  sleep 1.2
}
ASK='role is "AXButton" and (description is "Ask" or description is "Auto" or name is "Ask" or name is "Auto" or description is "Plan first" or name is "Plan first")'
LEVEL='role is "AXButton" and (description begins with "How much" or name begins with "How much")'
PLUS='role is "AXButton" and (description begins with "Attach" or name begins with "Attach")'

agents() { osascript -e 'tell application "System Events" to get name of every process whose name is "CoreServicesUIAgent" or name is "SecurityAgent"' ; osascript -e 'tell application "System Events" to tell process "CoreServicesUIAgent" to get value of static texts of window 1' 2>&1 | cut -c1-200; }
types "1 opened"
echo "prompts before: $(agents)"
open /tmp/Codex.app 2>/dev/null; (codex --version > /tmp/codex.out 2>&1 &) ; sleep 6
echo "prompts now: $(agents)"; screencapture -x /tmp/shot-$NAME-prompt.png
types "2 with the prompt up"
$EV click $(at 'role is "AXTextArea"'); sleep 0.6; types "3 with the prompt up, box clicked"
menu "Hide Floating Chat"; menu "Floating Chat"; types "4 with the prompt up, opened again"
$EV click $(at 'role is "AXTextArea"'); sleep 0.6; types "5 with the prompt up, box clicked"
pick "$ASK" pick; types "6 with the prompt up, picked"
menu "Open Chat"; sleep 1; $EV click $(at 'role is "AXTextArea"'); sleep 0.6; $EV click $(at 'role is "AXTextArea"'); sleep 0.6; types "7 with the prompt up, chat window opened, box clicked twice"
osascript -e 'tell application "System Events" to tell process "CoreServicesUIAgent" to click button "Cancel" of window 1' 2>&1 | cut -c1-120; sleep 2
types "8 prompt gone"
$EV click $(at 'role is "AXTextArea"'); sleep 0.6; types "9 prompt gone, box clicked"
screencapture -x /tmp/shot-$NAME-2.png
tail -5 /tmp/$NAME.log | cut -c1-200
kill $P; sleep 1
