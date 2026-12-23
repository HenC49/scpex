#!/bin/bash
# Throwaway sshd for the end-to-end tests in src-tauri/src/e2e.rs.
#
#   scripts/e2e-sshd.sh start
#   cargo test --manifest-path src-tauri/Cargo.toml -- --ignored
#   scripts/e2e-sshd.sh stop
#
# Listens on 127.0.0.1:2233 only, pubkey auth only, and generates every key and
# config it needs under /tmp/scpex-e2e. The user's real ~/.ssh is never read:
# ssh/scp wrappers in the fixture prepend `-F <fixture config>`. The client
# config uses absolute paths on purpose, because OpenSSH expands `~` from the
# password database rather than $HOME, so a tilde there would point at the real
# ~/.ssh.
set -euo pipefail

FIXTURE=/tmp/scpex-e2e
PORT=2233

case "${1:-}" in
start)
  if lsof -nP -iTCP:"$PORT" -sTCP:LISTEN >/dev/null 2>&1; then
    echo "port $PORT is already in use" >&2
    exit 1
  fi
  rm -rf "$FIXTURE"
  mkdir -p "$FIXTURE/home/.ssh" "$FIXTURE/bin" "$FIXTURE/remote" "$FIXTURE/local"
  chmod 700 "$FIXTURE/home/.ssh"

  ssh-keygen -q -t ed25519 -N '' -f "$FIXTURE/home/.ssh/id_ed25519"
  ssh-keygen -q -t ed25519 -N '' -f "$FIXTURE/host_key"
  cp "$FIXTURE/home/.ssh/id_ed25519.pub" "$FIXTURE/authorized_keys"

  cat >"$FIXTURE/sshd_config" <<EOF
Port $PORT
ListenAddress 127.0.0.1
HostKey $FIXTURE/host_key
PidFile $FIXTURE/sshd.pid
AuthorizedKeysFile $FIXTURE/authorized_keys
PubkeyAuthentication yes
PasswordAuthentication no
KbdInteractiveAuthentication no
PermitTTY no
# StrictModes rejects authorized_keys under /tmp.
StrictModes no
Subsystem sftp internal-sftp
AllowUsers $USER
EOF

  cat >"$FIXTURE/home/.ssh/config" <<EOF
Host testhost
  HostName 127.0.0.1
  Port $PORT
  User $USER
  IdentityFile $FIXTURE/home/.ssh/id_ed25519
  IdentitiesOnly yes
  UserKnownHostsFile $FIXTURE/home/.ssh/known_hosts
  StrictHostKeyChecking accept-new
EOF
  chmod 600 "$FIXTURE/home/.ssh/config"

  printf '#!/bin/sh\nexec /usr/bin/ssh -F %s/home/.ssh/config "$@"\n' "$FIXTURE" >"$FIXTURE/bin/ssh"
  printf '#!/bin/sh\nexec /usr/bin/scp -F %s/home/.ssh/config "$@"\n' "$FIXTURE" >"$FIXTURE/bin/scp"
  chmod 755 "$FIXTURE/bin/ssh" "$FIXTURE/bin/scp"

  /usr/sbin/sshd -t -f "$FIXTURE/sshd_config"
  nohup /usr/sbin/sshd -D -f "$FIXTURE/sshd_config" -E "$FIXTURE/sshd.log" >/dev/null 2>&1 &
  for _ in $(seq 1 40); do
    nc -z 127.0.0.1 "$PORT" >/dev/null 2>&1 && break
    sleep 0.25
  done
  nc -z 127.0.0.1 "$PORT"
  echo "test sshd listening on 127.0.0.1:$PORT, fixture in $FIXTURE"
  ;;
stop)
  pkill -f "sshd -D -f $FIXTURE/sshd_config" 2>/dev/null || true
  rm -rf "$FIXTURE"
  echo "test sshd stopped, fixture removed"
  ;;
*)
  echo "usage: $0 start|stop" >&2
  exit 2
  ;;
esac
