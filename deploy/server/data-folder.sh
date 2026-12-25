# Where the server keeps its settings and data. Sourced by setup.sh (uses its ok, warn, fail,
# ask_yes, DEPLOY, MODE, TUNNEL_TOKEN), not run on its own.
#
# Older versions kept everything in this source directory (config/, data/, keys/, secrets/, .env).

SETTINGS=/etc/whatplus/server.env
DEFAULT_DATA=/srv/whatplus-server
# uid of the cloudflared image
TUNNEL_UID=65532

compose() { (cd "$DEPLOY" && docker compose --env-file "$SETTINGS" "$@"); }

# get_setting KEY: its value, empty if missing
get_setting() { [ ! -f "$SETTINGS" ] || sed -n "s/^$1=//p" "$SETTINGS" | tail -n1; }
drop_setting() { [ ! -f "$SETTINGS" ] || sed -i "/^$1=/d" "$SETTINGS"; }
put_setting() {
  install -d -m 755 "$(dirname "$SETTINGS")"
  [ -f "$SETTINGS" ] || (umask 077 && echo "# WHAT Plus server, written by setup.sh" >"$SETTINGS")
  drop_setting "$1"
  printf '%s=%s\n' "$1" "$2" >>"$SETTINGS"
}

has_data() { [ -f "$1/config/config.conf" ] || [ -f "$1/data/whatplus.db" ]; }

# container_data_folder: the data folder of the existing container, if there is one
container_data_folder() {
  local name source
  for name in whatplus-server server-server-1; do
    source=$(docker inspect -f '{{range .Mounts}}{{if eq .Destination "/data"}}{{.Source}}{{end}}{{end}}' "$name" 2>/dev/null) || continue
    if [[ $source == /*/data ]] && has_data "${source%/data}"; then
      printf '%s' "${source%/data}"
      return
    fi
  done
}

# check_folder PATH: explains why PATH cannot be the data folder (exit status 1)
check_folder() {
  if [[ ! $1 =~ ^/[A-Za-z0-9._/-]+$ ]]; then
    warn "Use an absolute path with only letters, digits and . _ - /"
    return 1
  fi
  case $1 in
    / | /bin | /bin/* | /boot | /boot/* | /dev | /dev/* | /etc | /etc/* | /home | /lib* | /media | /mnt | \
    /opt | /proc | /proc/* | /root | /run | /run/* | /sbin | /sbin/* | /srv | /sys | /sys/* | /tmp | /tmp/* | \
    /usr | /usr/* | /var | /var/lib | "$USER_HOME")
      warn "$1 is a system or home folder; use a folder of its own, e.g. $DEFAULT_DATA"
      return 1 ;;
  esac
}

# is_free PATH: PATH does not exist, is empty, or holds only an unfinished copy made by move_data
is_free() {
  [ ! -e "$1" ] && return 0
  [ -d "$1" ] || return 1
  [ -f "$1/.unfinished-copy" ] || [ -z "$(ls -A "$1" | grep -vx 'lost+found')" ]
}

# find_data_folder: sets DATA. Order: the settings, the existing container, this source directory
# (older versions), else ask. An upgrade never guesses: an empty folder would look as if all the
# data were gone.
find_data_folder() {
  local answer
  DATA=$(get_setting WHATPLUS_DATA_HOST)
  if [ -n "$DATA" ]; then
    has_data "$DATA" || fail "$SETTINGS says the data folder is $DATA, but there is no WHAT Plus data in it.
         Is its disk mounted? To start over with an empty server, delete $SETTINGS first."
  else
    DATA=$(container_data_folder)
    if [ -n "$DATA" ]; then
      ok "Found the data folder of the existing container: $DATA"
    elif has_data "$DEPLOY"; then
      DATA=$DEPLOY
    elif [ "$MODE" = upgrade ]; then
      fail "No installation found ($SETTINGS is missing). Run sudo ./setup.sh without 'upgrade'."
    else
      bold "Data folder"
      echo "  Holds the database, keys and tokens. To recover an installation, enter its folder."
      while true; do
        read -rp "  Data folder [$DEFAULT_DATA]: " answer
        DATA=$(readlink -m -- "${answer:-$DEFAULT_DATA}")
        check_folder "$DATA" || continue
        if [ -f "$DATA/.unfinished-copy" ]; then
          warn "$DATA holds an unfinished copy, not a complete installation. Choose another folder."
          continue
        fi
        has_data "$DATA" && break
        is_free "$DATA" && break
        warn "$DATA is not empty and holds no WHAT Plus data. Choose another folder."
      done
    fi
  fi
  if [ "$DATA" = "$DEPLOY" ]; then
    if [ "$MODE" = upgrade ]; then
      warn "The data is still in this source directory. Run sudo ./setup.sh to move it to $DEFAULT_DATA."
    else
      offer_move
    fi
  fi
}

offer_move() {
  local answer target
  bold "Move the data out of the source directory"
  cat <<EOF
  The database, keys and tokens are in $DEPLOY and would be
  lost if you delete the source code. Moving stops the service until this setup starts it again.
  The files are copied and compared; the originals are kept. The fingerprint does not change.
EOF
  ask_yes "Move them now?" Y || return 0
  while true; do
    read -rp "  New data folder [$DEFAULT_DATA]: " answer
    target=$(readlink -m -- "${answer:-$DEFAULT_DATA}")
    check_folder "$target" || continue
    if [[ $target/ == "$DEPLOY"/* ]]; then warn "Choose a folder outside the source directory."; continue; fi
    is_free "$target" && break
    warn "$target is not empty. Choose another folder."
  done
  move_data "$target"
}

# move_data TARGET: copies the data folder from this source directory to TARGET and sets DATA
move_data() {
  local target=$1 id item
  for id in $(docker ps -q); do
    if docker inspect -f '{{range .Mounts}}{{println .Source}}{{end}}' "$id" | grep -qxF "$DEPLOY/data"; then
      docker stop "$id" >/dev/null || fail "Could not stop the service; nothing was moved."
      ok "Stopped the service"
    fi
  done
  install -d -m 755 "$target"
  : >"$target/.unfinished-copy"
  for item in config/config.conf data keys secrets; do
    [ -e "$DEPLOY/$item" ] || continue
    rm -rf -- "${target:?}/$item"
    mkdir -p "$(dirname "$target/$item")"
    cp -a -- "$DEPLOY/$item" "$target/$item" && diff -r -- "$DEPLOY/$item" "$target/$item" >/dev/null ||
      fail "Copying $item failed. The originals are unchanged; start the old service with: sudo ./setup.sh upgrade"
  done
  [ ! -d "$target/keys" ] || chown "${SUDO_UID:-0}:${SUDO_GID:-0}" "$target/keys"
  rm -f -- "$target/.unfinished-copy"
  DATA=$target
  ok "Copied and compared: $DATA"
}

# enter_data_folder: creates what is missing in DATA and makes it the current directory
enter_data_folder() {
  [ -d "$DATA" ] || install -d -m 755 "$DATA"
  cd "$DATA"
  mkdir -p config data secrets
  # keys/ belongs to the person running setup, so that they can copy .pub files into it
  [ -d keys ] || install -d -m 755 -o "${SUDO_UID:-0}" -g "${SUDO_GID:-0}" keys
}

save_tunnel_token() {
  rm -f -- "$TUNNEL_TOKEN"
  (umask 077 && printf '%s' "$1" >"$TUNNEL_TOKEN")
  chown "$TUNNEL_UID:$TUNNEL_UID" "$TUNNEL_TOKEN"
  chmod 400 "$TUNNEL_TOKEN"
}

# adopt_old_env: takes the tunnel settings over from the .env of older versions
adopt_old_env() {
  local token
  [ -f "$DEPLOY/.env" ] || return 0
  token=$(sed -n 's/^CF_TUNNEL_TOKEN=//p' "$DEPLOY/.env" | tail -n1)
  if [ -n "$token" ] && [ ! -s "$TUNNEL_TOKEN" ]; then
    save_tunnel_token "$token"
    if grep -q '^COMPOSE_FILE=.*docker-compose.tunnel.yml' "$DEPLOY/.env"; then
      put_setting COMPOSE_PATH_SEPARATOR :
      put_setting COMPOSE_FILE docker-compose.yml:docker-compose.tunnel.yml
      # reading the token from a file needs a recent cloudflared
      compose pull -q cloudflared || warn "Could not update the cloudflared image; the tunnel needs version 2025.4.0 or newer."
    fi
    ok "Moved the tunnel token from .env to $DATA/$TUNNEL_TOKEN"
  fi
}

# retire_old_files: once the service runs from its new place, removes the old .env and puts the
# original data in one folder, so that no later setup can take it for the current data
retire_old_files() {
  local old item
  if [ -f "$DEPLOY/.env" ]; then
    sed -i '/^CF_TUNNEL_TOKEN=/d;/^COMPOSE_FILE=/d;/^COMPOSE_PATH_SEPARATOR=/d' "$DEPLOY/.env"
    [ -s "$DEPLOY/.env" ] || rm -f -- "$DEPLOY/.env"
  fi
  [ "$DATA" != "$DEPLOY" ] && has_data "$DEPLOY" || return 0
  old=$DEPLOY/old-data-$(date +%Y%m%d-%H%M%S)
  install -d -m 700 "$old"
  for item in config/config.conf data keys secrets; do
    [ ! -e "$DEPLOY/$item" ] || mv -- "$DEPLOY/$item" "$old/"
  done
  echo
  ok "The data is now in $DATA"
  echo "      The originals (with keys and tokens) are in $old"
  echo "      When everything works, delete them:  sudo rm -r $old"
}

old_files_hint() {
  [ "$DATA" != "$DEPLOY" ] && has_data "$DEPLOY" || return 0
  cat <<EOF

  The original data is unchanged in $DEPLOY. To go back to it:
      sudo sed -i 's|^WHATPLUS_DATA_HOST=.*|WHATPLUS_DATA_HOST=$DEPLOY|' $SETTINGS
      sudo ./setup.sh upgrade
EOF
}
