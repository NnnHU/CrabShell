#!/bin/sh
# A throwaway OpenSSH server for testing CrabShell, as the current user on port 2222.
#
#   tools/sshd-test.sh start [dir]   start it (default dir: /tmp/crabshell-sshd)
#   tools/sshd-test.sh stop          stop it
#
# It makes a host key and a client key in DIR, accepts only that client key, and
# runs the internal SFTP server. Then:
#
#   CRABSHELL_SSH_TEST_KEY=DIR/client_ed25519 CRABSHELL_SSH_TEST_USER=$USER \
#       cargo test -p crabcore --release --test ssh_local -- --ignored --nocapture
set -eu

D=${2:-/tmp/crabshell-sshd}
mkdir -p "$D"

case ${1:-} in
start)
    # Only the server this script started, never a system one.
    if [ -f "$D/sshd.pid" ] && kill -0 "$(cat "$D/sshd.pid")" 2>/dev/null; then
        kill "$(cat "$D/sshd.pid")"
        sleep 0.3
    fi
    [ -f "$D/host_ed25519" ] || ssh-keygen -q -t ed25519 -f "$D/host_ed25519" -N '' -C crabshell-test-host
    [ -f "$D/client_ed25519" ] || ssh-keygen -q -t ed25519 -f "$D/client_ed25519" -N '' -C crabshell-test-client
    cp "$D/client_ed25519.pub" "$D/authorized_keys"
    printf 'Port 2222\nHostKey %s\nPidFile %s\nAuthorizedKeysFile %s\nStrictModes no\nPasswordAuthentication no\nKbdInteractiveAuthentication no\nUsePAM no\nSubsystem sftp internal-sftp\nLogLevel VERBOSE\n' \
        "$D/host_ed25519" "$D/sshd.pid" "$D/authorized_keys" > "$D/sshd_config"
    /usr/sbin/sshd -f "$D/sshd_config" -E "$D/sshd.log"
    sleep 0.5
    pgrep -x sshd >/dev/null && echo "sshd listening on 127.0.0.1:2222, keys in $D"
    ;;
stop)
    if [ -f "$D/sshd.pid" ]; then kill "$(cat "$D/sshd.pid")" 2>/dev/null || true; fi
    echo "stopped"
    ;;
*)
    echo "usage: $0 start|stop [dir]" >&2
    exit 2
    ;;
esac
