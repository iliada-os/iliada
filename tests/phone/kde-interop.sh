#!/usr/bin/env bash
# Interop test for the phone link: KDE Connect's own daemon (the code the
# phone apps talk to) and iliada-phoned, each on its own headless Wayland
# desktop (sway), on a private network in a rootless namespace. KDE asks to
# pair, both pairing codes are printed, Iliada accepts, then text copied on
# each desktop is pasted on the other.
#
#   tests/phone/kde-interop.sh path/to/iliada-phoned
#
# Needs Nix (it fetches KDE Connect, sway and wl-clipboard) and unprivileged
# user namespaces. The output goes to $RESULT (default kde-interop.txt).
set -u
OURS_BIN=$(realpath "${1:?usage: tests/phone/kde-interop.sh path/to/iliada-phoned}")
RESULT=${RESULT:-$PWD/kde-interop.txt}
REPO=$(cd "$(dirname "$0")/../.." && pwd)
export NIX_CONFIG="experimental-features = nix-command flakes"
B() { nix build --no-link --print-out-paths --inputs-from "$REPO" "nixpkgs#$1" 2>/dev/null | head -1; }
export KDC=$(B kdePackages.kdeconnect-kde) SWAY=$(B sway) WLC=$(B wl-clipboard) IP=$(B iproute2) DBUS=$(B dbus) PYB=$(B python3)
export OURS=$OURS_BIN
INNER_SH=$(mktemp)
cat > "$INNER_SH" <<'INNER'
set -u
export PATH=$IP/bin:$SWAY/bin:$WLC/bin:$DBUS/bin:$KDC/bin:$PYB/bin:$PATH
ip link set lo up
ip link add v0 type veth peer name v1
ip addr add 10.9.0.1/24 dev v0; ip addr add 10.9.0.2/24 dev v1
ip link set v0 up; ip link set v1 up
ip route add default dev v0
W=$(mktemp -d); export XDG_RUNTIME_DIR=$W/run; mkdir -p $XDG_RUNTIME_DIR; chmod 700 $XDG_RUNTIME_DIR
printf 'output * resolution 800x600\n' > $W/sway.conf
start_sway() { # <name>
  WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 LIBSEAT_BACKEND=noop \
    sway -c $W/sway.conf > $W/sway-$1.log 2>&1 &
  PIDS="$PIDS $!"
  for i in $(seq 1 50); do sleep 0.2; [ -S $XDG_RUNTIME_DIR/$2 ] && return 0; done
  echo "sway $1 did not start"; tail -5 $W/sway-$1.log; return 1
}
PIDS=""
start_sway kde wayland-1 || exit 1
start_sway iliada wayland-2 || exit 1
echo "== two desktops up"
# Iliada's phone link on wayland-2.
mkdir -p $W/ours
WAYLAND_DISPLAY=wayland-2 XDG_DATA_HOME=$W/ours HOME=$W/ours RUST_LOG=info,iliada_phone=debug $OURS > $W/ours.log 2>&1 &
PIDS="$PIDS $!"
# KDE Connect on wayland-1, with its own D-Bus session.
cat > $W/kde.sh <<'KDE'
export QT_LOGGING_RULES="kdeconnect.*.debug=true" WAYLAND_DISPLAY=wayland-1 QT_QPA_PLATFORM=wayland HOME=$W/kde XDG_CONFIG_HOME=$W/kde/.config XDG_DATA_HOME=$W/kde/.local/share
mkdir -p $HOME
kdeconnectd > $W/kde.log 2>&1 &
KDC_PID=$!
sleep 15
echo "== KDE sees:"; kdeconnect-cli -l 2>&1 | head -5
OURID=$(kdeconnect-cli -l --id-only 2>/dev/null | head -1); echo "our id seen by KDE: $OURID"
echo "== ours sees:"; printf '{"op":"status"}\n' | python3 -c 'import socket,sys,os; s=socket.socket(socket.AF_UNIX); s.connect(os.environ["XDG_RUNTIME_DIR"]+"/iliada-phone.sock"); s.sendall(sys.stdin.read().encode()); print(s.recv(65536).decode())' 2>&1 | head -3
# KDE asks to pair; we read the code on both sides, then accept ours.
kdeconnect-cli --pair -d "$OURID" 2>&1 | head -2
sleep 3
P=/modules/kdeconnect/devices/$OURID
echo "KDE code: $(busctl --user get-property org.kde.kdeconnect $P org.kde.kdeconnect.device verificationKey 2>&1)"
python3 - <<'PY'
import socket, os, json
def call(req):
    s = socket.socket(socket.AF_UNIX); s.connect(os.environ["XDG_RUNTIME_DIR"] + "/iliada-phone.sock")
    s.sendall((json.dumps(req) + "\n").encode()); return json.loads(s.recv(65536).decode())
st = call({"op": "status"})
print("ours:", st)
for d in st.get("status", {}).get("devices", []):
    if d.get("asks_to_pair"):
        print("our code:", d["asks_to_pair"]); print("accept:", call({"op": "accept", "device": d["id"]}))
PY
sleep 3
echo "KDE paired: $(busctl --user get-property org.kde.kdeconnect $P org.kde.kdeconnect.device isPaired 2>&1)"
# Clipboard both ways.
wl-copy "copied on the KDE desktop"; sleep 3
echo "ours pastes: $(WAYLAND_DISPLAY=wayland-2 wl-paste 2>&1)"
WAYLAND_DISPLAY=wayland-2 wl-copy "copied on the Iliada desktop"; sleep 3
echo "KDE pastes: $(wl-paste 2>&1)"
# Now the other way: Iliada unpairs, then asks to pair, and KDE accepts.
cat > $W/call.py <<'PY'
import socket, os, json, sys
def call(req):
    s = socket.socket(socket.AF_UNIX); s.connect(os.environ["XDG_RUNTIME_DIR"] + "/iliada-phone.sock")
    s.sendall((json.dumps(req) + "\n").encode()); return json.loads(s.recv(65536).decode())
op = sys.argv[1]
if op == "status":
    print(call({"op": "status"}))
else:
    for d in call({"op": "status"})["status"]["devices"]:
        print(op, d["name"], call({"op": op, "device": d["id"]}))
PY
python3 $W/call.py unpair; sleep 3
echo "KDE paired after our unpair: $(busctl --user get-property org.kde.kdeconnect $P org.kde.kdeconnect.device isPaired 2>&1)"
python3 $W/call.py pair; sleep 3
echo "KDE code (Iliada asked): $(busctl --user get-property org.kde.kdeconnect $P org.kde.kdeconnect.device verificationKey 2>&1)"
echo "ours waiting: $(python3 $W/call.py status)"
busctl --user call org.kde.kdeconnect $P org.kde.kdeconnect.device acceptPairing 2>&1; sleep 3
echo "KDE paired again: $(busctl --user get-property org.kde.kdeconnect $P org.kde.kdeconnect.device isPaired 2>&1)"
echo "ours after: $(python3 $W/call.py status)"
wl-copy "second copy on KDE"; sleep 3
echo "ours pastes: $(WAYLAND_DISPLAY=wayland-2 wl-paste 2>&1)"
kill $KDC_PID
KDE
W=$W timeout 180 dbus-run-session -- bash $W/kde.sh
echo "== logs (ours)"; tail -25 $W/ours.log
echo "== logs (KDE)"; grep -v -i "wayland\|qt.qpa" $W/kde.log | tail -40
# By process id: the namespace shares the process list with the rest of the
# computer, so killing by name could hit other programs (or this script).
kill $PIDS 2>/dev/null
INNER
unshare -rn bash "$INNER_SH" > "$RESULT" 2>&1 < /dev/null
rm -f "$INNER_SH"
echo "done; see $RESULT"
