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
screencapture -x /tmp/shot-$NAME-0.png
se 'get name of every menu item of menu 1 of menu bar item 1 of menu bar 2'
for r in 1 2 3 4 5; do
  menu "Floating Chat"
  [ $r = 1 ] && { screencapture -x /tmp/shot-$NAME-1.png; se 'get {role, name} of UI elements of window "Floating Chat"' | cut -c1-1500; }
  types "menu bar $r, opened"
  if [ $r = 3 ]; then
    $EV click $(at 'name is "Ask"'); sleep 1; $EV press escape; sleep 1; types "menu bar $r, Ask's menu and Esc"
    $EV click $(at 'name is "Ask"'); sleep 1; $EV press down; sleep 0.3; $EV press enter; sleep 1; types "menu bar $r, picked in Ask's menu"
    $EV click $(at 'role is "AXTextArea"'); sleep 0.6; types "menu bar $r, box clicked"
  fi
  if [ $r = 4 ]; then open -a Finder; sleep 1.5; types "menu bar $r, Finder to the front"; $EV click $(at 'role is "AXTextArea"'); sleep 0.6; types "menu bar $r, then the box clicked"; fi
  if [ $((r % 2)) = 1 ]; then $EV press escape; sleep 1; else menu "Hide Floating Chat"; fi
  [ "$(se 'get exists window "Floating Chat"')" = true ] && { echo "(still open)"; menu "Hide Floating Chat"; }
done
K=$(se 'get {value of attribute "AXMenuItemCmdChar", value of attribute "AXMenuItemCmdModifiers"} of menu item "Floating Chat" of menu 1 of menu bar item 1 of menu bar 2'); echo "shortcut $K"
for r in 1 2 3 4 5; do
  $EV press "$HOTKEY"; sleep 1.5; types "shortcut $r, opened"
  $EV press "$HOTKEY"; sleep 1
done
screencapture -x /tmp/shot-$NAME-2.png
tail -5 /tmp/$NAME.log | cut -c1-200
kill $P; sleep 1
