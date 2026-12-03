#!/bin/sh
set -eu

MERCURY_DB_HOST="${MERCURY_DB_HOST:-postgres}"
MERCURY_DB_PORT="${MERCURY_DB_PORT:-5432}"
MERCURY_DB="${MERCURY_DB:-db_orbit_mercury}"
POSTGRES_USER="${POSTGRES_USER:-orbit}"

is_safe_ident() {
  printf '%s' "$1" | grep -Eq '^[a-zA-Z0-9._-]+$'
}

if ! is_safe_ident "$MERCURY_DB_HOST"; then
  echo "Invalid MERCURY_DB_HOST: $MERCURY_DB_HOST" >&2
  exit 1
fi
if ! printf '%s' "$MERCURY_DB_PORT" | grep -Eq '^[0-9]+$'; then
  echo "Invalid MERCURY_DB_PORT: $MERCURY_DB_PORT" >&2
  exit 1
fi
if ! is_safe_ident "$MERCURY_DB"; then
  echo "Invalid MERCURY_DB: $MERCURY_DB" >&2
  exit 1
fi
if ! is_safe_ident "$POSTGRES_USER"; then
  echo "Invalid POSTGRES_USER: $POSTGRES_USER" >&2
  exit 1
fi

if [ -z "${POSTGRES_PASSWORD:-}" ]; then
  echo "POSTGRES_PASSWORD must be set" >&2
  exit 1
fi

cat > /tmp/mercury-config.json <<EOF
{
  "@type": "PostgreSql",
  "host": "${MERCURY_DB_HOST}",
  "port": ${MERCURY_DB_PORT},
  "database": "${MERCURY_DB}",
  "authUsername": "${POSTGRES_USER}",
  "authSecret": {
    "@type": "EnvironmentVariable",
    "variableName": "POSTGRES_PASSWORD"
  },
  "useTls": false,
  "poolMaxConnections": 10
}
EOF

exec /usr/local/bin/stalwart --config /tmp/mercury-config.json
