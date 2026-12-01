#!/usr/bin/env bash
# Install AdventOfHell on a Steam Machine (SteamOS), or any Linux box with rootless Podman 4.5.1+ and
# systemd. The bot runs from its GHCR image as a Quadlet service, and podman-auto-update keeps it
# on the latest image (Watchtower can't recreate containers under Podman: "cannot set memory
# swappiness with cgroupv2").
#
#   curl -fsSL https://raw.githubusercontent.com/SAUCE-2/adventofhell/main/deploy/steam-machine/install.sh | bash
#
# The first run creates ~/adventofhell/.env for you to fill in; run it again afterwards.
# Safe to re-run: it only (re)writes its own files and units.
set -euo pipefail

IMAGE=${ADVENTOFHELL_IMAGE:-ghcr.io/sauce-2/adventofhell:latest}
DIR=${ADVENTOFHELL_DIR:-$HOME/adventofhell}
UNITS=${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user
QUADLETS=${XDG_CONFIG_HOME:-$HOME/.config}/containers/systemd
RAW=${ADVENTOFHELL_RAW:-https://raw.githubusercontent.com/SAUCE-2/adventofhell/main}
# The checkout this script is in, or empty when it's piped in from curl.
HERE=
if [ -f "${BASH_SOURCE[0]:-}" ]; then
  HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
fi

die() { echo "error: $*" >&2; exit 1; }

# A file from this checkout if we're running from one, otherwise from GitHub.
fetch() {
  if [ -n "$HERE" ] && [ -f "$HERE/$1" ]; then
    cp "$HERE/$1" "$2"
  else
    curl -fsSL "$RAW/$3" -o "$2"
  fi
}

command -v podman >/dev/null || die "podman isn't installed (SteamOS 3.5+ ships it)"
mkdir -p "$DIR" "$UNITS/podman-auto-update.timer.d" "$QUADLETS"

if [ ! -f "$DIR/.env" ]; then
  fetch ../../.env.example "$DIR/.env" .env.example
  chmod 600 "$DIR/.env"
  echo "Created $DIR/.env. Fill in DISCORD_TOKEN and JEV_API_KEY, then run this again."
  exit 0
fi
grep -q '^DISCORD_TOKEN=..*' "$DIR/.env" || die "DISCORD_TOKEN is empty in $DIR/.env"
grep -q '^JEV_API_KEY=..*' "$DIR/.env" || echo "warning: JEV_API_KEY is empty, so no rule will be checked"

# Older installs ran the container from a oneshot timer service, which killed the container's
# fuse-overlayfs on exit and so crashed the bot with SIGBUS. The Quadlet service below replaces it.
systemctl --user disable --now adventofhell-update.timer >/dev/null 2>&1 || true
rm -f "$UNITS/adventofhell-update.service" "$UNITS/adventofhell-update.timer" "$DIR/update.sh"

cat > "$QUADLETS/adventofhell.container" <<UNIT
[Unit]
Description=AdventOfHell Discord bot

[Container]
Image=$IMAGE
ContainerName=adventofhell
EnvironmentFile=$DIR/.env
Volume=adventofhell-data:/data
# The GPU, for Whisper (Vulkan). The leading - skips it on machines without one; the bot then
# transcribes on the CPU.
AddDevice=-/dev/dri/renderD128
AutoUpdate=registry

[Service]
Restart=always
# The first start pulls the image.
TimeoutStartSec=900

[Install]
WantedBy=default.target
UNIT

cat > "$UNITS/podman-auto-update.timer.d/adventofhell.conf" <<UNIT
# Check for a new image every 2 minutes instead of daily.
[Timer]
OnCalendar=
OnCalendar=*:0/2
RandomizedDelaySec=0
UNIT

systemctl --user daemon-reload
systemctl --user enable --now podman-auto-update.timer
systemctl --user restart adventofhell.service

# Keep user services running when nobody's logged in (e.g. in Game Mode).
if [ "$(loginctl show-user "$USER" -p Linger --value 2>/dev/null)" != yes ]; then
  echo "Enabling linger so the bot keeps running after logout (asks for your sudo password)..."
  sudo loginctl enable-linger "$USER" ||
    echo "warning: couldn't enable linger; run 'sudo loginctl enable-linger $USER' yourself"
fi

echo "Done. Logs: podman logs -f adventofhell"
