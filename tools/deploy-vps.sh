#!/usr/bin/env bash
# Build an Orbit release on the VPS in Docker and roll orbit-axum to it.
#
#   tools/deploy-vps.sh <git-tag> <previous-version>      e.g. tools/deploy-vps.sh v2.14.0 2.13.1
#
# Takes the program CI built for that commit on master (artifact `orbit-binary`, kept 7 days).
# Without one it builds the `builder` stage of docker/axum/Dockerfile on the VPS. Ships
# `git archive` of the tag over SSH (the VPS needs no git access), layers the program on
# orbit-axum:<previous-version> and the tag's nginx.conf on orbit-nginx:<previous-version>,
# installs the tag's docker-compose.yaml and recreates `axum`, and `nginx` when its config changed.
# If orbit-axum does not turn healthy, the previous compose file is restored and the containers are
# recreated from it.
#
# When the release changes a web bundle (web/apps/*, web/tools/klyro), set ORBIT_FULL_IMAGE=1 to
# build the whole axum image and the nginx image, which serves its own copy of the bundles, and to
# recreate both. nginx goes first, so the new page never asks it for files it does not have.
# New variables for the stack .env must be added on the VPS before running this.
#
# Environment: ORBIT_VPS_HOST (vps-circleit), ORBIT_VPS_STACK, CARGO_BUILD_JOBS (4),
# ORBIT_BUILD_MIN_FREE_MB (12000), ORBIT_BUILD_MAX_LOAD (8), ORBIT_FULL_IMAGE (0).
set -euo pipefail

tag=${1:?usage: tools/deploy-vps.sh <git-tag> <previous-version>}
prev=${2:?usage: tools/deploy-vps.sh <git-tag> <previous-version>}
ver=${tag#v}
host=${ORBIT_VPS_HOST:-vps-circleit}
stack=${ORBIT_VPS_STACK:-/home/circleit/developments/config-docker/orchestrator/orbit}
jobs=${CARGO_BUILD_JOBS:-4}
min_free_mb=${ORBIT_BUILD_MIN_FREE_MB:-12000}
max_load=${ORBIT_BUILD_MAX_LOAD:-8}
full=${ORBIT_FULL_IMAGE:-0}

[[ "$ver" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ && "$prev" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "versions must look like 2.14.0" >&2; exit 2; }
[[ "$jobs" =~ ^[0-9]+$ && "$min_free_mb" =~ ^[0-9]+$ && "$max_load" =~ ^[0-9]+$ ]] || { echo "CARGO_BUILD_JOBS, ORBIT_BUILD_MIN_FREE_MB and ORBIT_BUILD_MAX_LOAD must be numbers" >&2; exit 2; }
[[ "$stack" =~ ^/[A-Za-z0-9/._-]+$ ]] || { echo "ORBIT_VPS_STACK must be a plain absolute path" >&2; exit 2; }

cd "$(cd "$(dirname "$0")/.." && pwd)"
git rev-parse --verify --quiet "$tag^{commit}" >/dev/null || { echo "unknown git ref $tag" >&2; exit 2; }
run() { ssh -o ControlMaster=no -o ControlPath=none -o BatchMode=yes "$host" "$@"; }

# Only a program from the very commit of the tag is used.
binary=
if [ "$full" != 1 ]; then
  run_id=$(gh run list --workflow ci.yml --event push --branch master --status success \
    --commit "$(git rev-parse "$tag^{commit}")" --limit 1 --json databaseId --jq '.[0].databaseId // empty' || true)
  if [ -n "$run_id" ]; then
    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' EXIT
    if gh run download "$run_id" --name orbit-binary --dir "$tmp"; then
      binary=$tmp/orbit
      # Nothing is compiled, so a busy VPS is no reason to wait.
      min_free_mb=2000 max_load=1000
    fi
  fi
fi

# The VPS serves production: refuse before shipping anything when it is short on memory or busy.
run bash -s -- "$min_free_mb" "$max_load" <<'GUARD'
set -euo pipefail
free_mb=$(awk '/^MemAvailable:/ {print int($2 / 1024)}' /proc/meminfo)
load=$(cut -d' ' -f1 /proc/loadavg | cut -d. -f1)
echo "vps: ${free_mb} MB available, load ${load}"
[ "$free_mb" -ge "$1" ] || { echo "need $1 MB available. Nothing was changed." >&2; exit 3; }
[ "$load" -lt "$2" ] || { echo "load must be under $2. Nothing was changed." >&2; exit 3; }
GUARD

echo "shipping $tag to $host"
git archive --format=tar.gz "$tag" | run 'rm -rf "$HOME/.cache/orbit-build/src" && mkdir -p "$HOME/.cache/orbit-build/src" && tar -xzf - -C "$HOME/.cache/orbit-build/src"'

if [ -n "$binary" ]; then
  echo "sending the program of CI run $run_id"
  gzip -c "$binary" | run 'rm -rf "$HOME/.cache/orbit-build/out" && mkdir -p "$HOME/.cache/orbit-build/out" && gunzip > "$HOME/.cache/orbit-build/out/orbit"'
fi

run bash -s -- "$ver" "$prev" "$jobs" "$stack" "$full" "${binary:+1}" <<'REMOTE'
set -euo pipefail
ver=$1 prev=$2 jobs=$3 stack=$4 full=$5 shipped=${6:-}
export PATH="$HOME/.local/bin:$HOME/.bun/bin:/usr/local/bin:$PATH"
build=$HOME/.cache/orbit-build
stamp=$(date +%Y%m%d%H%M%S)

docker image inspect "orbit-axum:$prev" >/dev/null
cd "$build/src"
if [ "$full" = 1 ]; then
  DOCKER_BUILDKIT=1 docker build --quiet --file docker/axum/Dockerfile \
    --build-arg "CARGO_BUILD_JOBS=$jobs" --tag "orbit-axum:$ver" . >/dev/null
else
  if [ -z "$shipped" ]; then
    rm -rf "$build/out"
    DOCKER_BUILDKIT=1 docker build --quiet --file docker/axum/Dockerfile --target binary \
      --build-arg "CARGO_BUILD_JOBS=$jobs" --output "type=local,dest=$build/out" . >/dev/null
  fi
  test -s "$build/out/orbit"

  # Delta image: the previous runtime image plus the new binary.
  printf 'FROM orbit-axum:%s\nCOPY --chmod=0755 orbit /usr/local/bin/orbit\n' "$prev" > "$build/out/Dockerfile"
  DOCKER_BUILDKIT=1 docker build --quiet --tag "orbit-axum:$ver" "$build/out" >/dev/null
fi
if docker run --rm --entrypoint ldd "orbit-axum:$ver" /usr/local/bin/orbit 2>&1 | grep -q 'not found'; then
  echo "new binary has unresolved shared libraries in the runtime image. Nothing was rolled out." >&2
  exit 6
fi
if [ "$full" = 1 ]; then
  DOCKER_BUILDKIT=1 docker build --quiet --file docker/nginx/Dockerfile --tag "orbit-nginx:$ver" . >/dev/null
  services=(nginx axum)
elif docker run --rm --entrypoint cat "orbit-nginx:$prev" /etc/nginx/nginx.conf | cmp -s - docker/nginx/nginx.conf; then
  docker tag "orbit-nginx:$prev" "orbit-nginx:$ver"
  services=(axum)
else
  printf 'FROM orbit-nginx:%s\nCOPY nginx.conf /etc/nginx/nginx.conf\n' "$prev" \
    | DOCKER_BUILDKIT=1 docker build --quiet --tag "orbit-nginx:$ver" --file - docker/nginx >/dev/null
  # axum goes first here: the new config only adds paths the new program answers.
  services=(axum nginx)
fi
# mercury is unchanged; give it the new tag so the compose file resolves.
docker tag "orbit-mercury:$prev" "orbit-mercury:$ver"
echo "image orbit-axum:$ver built"

cp -p "$stack/docker-compose.yaml" "$stack/docker-compose.yaml.bak-$stamp"
cp "$build/src/docker-compose.yaml" "$stack/docker-compose.yaml"
cd "$stack"
rollback() {
  cp -p "$stack/docker-compose.yaml.bak-$stamp" "$stack/docker-compose.yaml"
  docker compose up --detach --no-build --no-deps "${services[@]}" >/dev/null 2>&1 || true
  echo "rolled back to the previous compose file" >&2
}
docker compose config --quiet || { rollback; exit 4; }
for service in "${services[@]}"; do
  docker compose up --detach --no-build --no-deps "$service" >/dev/null 2>&1 || { rollback; exit 4; }
done
state=starting
for _ in $(seq 1 45); do
  state=$(docker inspect orbit-axum --format '{{.State.Health.Status}}' 2>/dev/null || echo missing)
  [ "$state" = healthy ] && break
  sleep 2
done
echo "orbit-axum image $(docker inspect orbit-axum --format '{{.Config.Image}}') health $state"
if [ "$state" != healthy ]; then
  rollback
  exit 4
fi
c() { docker run --rm --network orbit_orbit-network curlimages/curl:latest -sS -m 10 -o /dev/null -w '%{http_code}' "$@"; }
# nginx resolves the axum upstream at start; reload it if the recreated container moved.
if [ "$(c http://orbit-nginx/ready || true)" != 200 ]; then
  docker exec orbit-nginx nginx -s reload
  sleep 2
  echo "nginx reloaded"
fi
echo "ready through nginx: $(c http://orbit-nginx/ready)"
REMOTE
