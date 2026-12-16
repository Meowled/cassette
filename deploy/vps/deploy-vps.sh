#!/bin/bash
# Build on .50 and ship to the VPS (rwnd.chat). Run from .49 or .50:
#
#   RWND_VPS=user@host deploy/vps/deploy-vps.sh              build + ship + restart
#   RWND_VPS=user@host deploy/vps/deploy-vps.sh --no-build   ship what is already built
#   RWND_VPS=user@host deploy/vps/deploy-vps.sh --web-only   build + swap ONLY the web client (no server restart)
#   RWND_VPS=user@host deploy/vps/deploy-vps.sh --rollback   put the previous server binary AND web client back
#
# Needs passwordless sudo on the VPS. Changes from the 2026-12-03 script (the upgrade shipped 2026-12-15):
#   - the web build is finished with deploy/assemble-web.sh (sw.js, manifest, the noise model: the build leaves them out)
#   - the server builds from the fork's ui-night (idealyst 19 / idea-ui 32), not the old `unified` branch
#   - the idealyst CLI is 2.5.1
#   - a database dump (root only) is taken on the VPS before anything changes
#   - --rollback restores the web client too
set -euo pipefail

: "${RWND_VPS:?set RWND_VPS=user@host}"
BUILD=root@192.168.0.50
CHAT=/root/idea-chat-unified
CHAT_REF="${CHAT_REF:-fork/ui-night}"
WEBSRC=/root/cassette-prod
CLI=/root/opt/idealyst-cli-2.5.1/bin/idealyst
APP=/opt/rwnd
SSH=(ssh -o BatchMode=yes "$RWND_VPS")
SUDO="sudo -n"
MODE="${1:-}"

if [ "$MODE" = "--rollback" ]; then
  # The database is never rolled back here: no migration is part of an upgrade ship; restore a dump by hand if one ever is.
  "${SSH[@]}" "set -e
    $SUDO test -f $APP/bin/chat-server.old
    $SUDO cp -p $APP/bin/chat-server.old $APP/bin/chat-server
    if [ -d $APP/web.old ]; then $SUDO rm -rf $APP/web.bad; $SUDO mv $APP/web $APP/web.bad; $SUDO mv $APP/web.old $APP/web; fi
    $SUDO systemctl restart rwnd; sleep 3; systemctl is-active rwnd"
  exit 0
fi

if [ "$MODE" != "--no-build" ]; then
  echo "== building the web app (main) on .50"
  ssh $BUILD "set -e; cd $WEBSRC && git fetch -q origin && git checkout -q --detach origin/main && git log --oneline -1
    RUSTFLAGS=--cfg=web_sys_unstable_apis nice -n 10 $CLI build --web --release discord-clone > /tmp/prod-web.log 2>&1 || { tail -20 /tmp/prod-web.log; exit 1; }
    $WEBSRC/deploy/assemble-web.sh $WEBSRC/discord-clone/dist/web"
  if [ "$MODE" != "--web-only" ]; then
    echo "== building chat-server (release) on .50 from $CHAT_REF"
    ssh $BUILD "set -e; . \$HOME/.cargo/env; cd $CHAT && git fetch -q fork && git checkout -q --detach $CHAT_REF && git log --oneline -1 && nice -n 10 cargo build -q --release -p chat-server --bin chat-server 2>&1 | tail -20"
  fi
fi

if [ "$MODE" != "--web-only" ]; then
  echo "== checking the server binary against the VPS's system library"
  # .50 runs a newer glibc than Ubuntu 24.04: a binary built there can need symbols the VPS lacks and fail to start. Refuse to ship one.
  need=$(ssh $BUILD "objdump -T $CHAT/target/release/chat-server | grep -oE 'GLIBC_[0-9.]+' | sort -V | tail -1 | sed 's/GLIBC_//'")
  have=$("${SSH[@]}" 'ldd --version | head -1 | grep -oE "[0-9]+\.[0-9]+$"')
  if [ -z "$need" ] || [ -z "$have" ] || [ "$(printf '%s\n%s\n' "$need" "$have" | sort -V | head -1)" != "$need" ]; then
    echo "STOP: the server binary needs glibc ${need:-?} but the VPS has ${have:-?}. Build it for the VPS's Ubuntu (a docker build on .17, see README) and ship that with --no-build."
    exit 1
  fi
  echo "ok: the binary needs glibc $need, the VPS has $have"
fi

echo "== checking the web bundle is complete"
ssh $BUILD "cd $WEBSRC/discord-clone/dist/web && for f in index.html sw.js manifest.webmanifest assets/DeepFilterNet3_onnx.tar.gz; do [ -s \$f ] || { echo \"STOP: \$f is missing from the bundle (run deploy/assemble-web.sh)\"; exit 1; }; done; echo ok"

echo "== backup on the VPS (database dump, root only)"
"${SSH[@]}" "$SUDO bash -s" <<'REMOTE'
set -e
d=/root/pre-deploy-$(date +%Y%m%d-%H%M)
install -d -m 700 "$d"
sudo -u postgres pg_dump -Fc idea_chat_prod > "$d/idea_chat_prod.dump"
chmod 600 "$d/idea_chat_prod.dump"
echo "tables dumped: $(pg_restore --list "$d/idea_chat_prod.dump" | grep -c 'TABLE DATA')"
echo "dump in $d (delete it when it is no longer needed: it holds user data)"
REMOTE

echo "== shipping to the VPS"
"${SSH[@]}" "$SUDO rm -rf $APP/web.new $APP/bin/chat-server.new && $SUDO install -d -o rwnd -g rwnd $APP/web.new"
ssh $BUILD "tar -C $WEBSRC/discord-clone/dist/web -cf - ." | "${SSH[@]}" "$SUDO tar -C $APP/web.new -xf - && $SUDO chown -R rwnd:rwnd $APP/web.new"
if [ "$MODE" != "--web-only" ]; then
  ssh $BUILD "cat $CHAT/target/release/chat-server" | "${SSH[@]}" "$SUDO tee $APP/bin/chat-server.new >/dev/null && $SUDO chmod 755 $APP/bin/chat-server.new && $SUDO chown rwnd:rwnd $APP/bin/chat-server.new"
fi

echo "== swapping in"
"${SSH[@]}" "set -e
  $SUDO rm -rf $APP/web.old; [ -d $APP/web ] && $SUDO mv $APP/web $APP/web.old; $SUDO mv $APP/web.new $APP/web
  if [ -f $APP/bin/chat-server.new ]; then
    [ -f $APP/bin/chat-server ] && $SUDO cp -p $APP/bin/chat-server $APP/bin/chat-server.old
    $SUDO mv $APP/bin/chat-server.new $APP/bin/chat-server
    $SUDO systemctl restart rwnd
    sleep 5
  fi
  systemctl is-active rwnd
  curl -fsS -o /dev/null -w 'GET / (local) -> %{http_code}\n' http://127.0.0.1:8080/
  $SUDO journalctl -u rwnd -n 6 --no-pager | cut -c1-160"
echo "== done. Check https://rwnd.chat in a browser. Roll back with: $0 --rollback"
