# syntax=docker/dockerfile:1
FROM oven/bun:1.4.4-slim AS web-builder
WORKDIR /app/web/apps/pulsar
COPY web/apps/pulsar/package.json web/apps/pulsar/bun.lock ./
RUN --mount=type=cache,target=/root/.bun/install/cache bun install --frozen-lockfile
COPY web/apps/pulsar .
RUN bun run build

FROM oven/bun:1.4.4-slim AS venus-web-builder
WORKDIR /app/web/apps/venus
COPY web/apps/venus/package.json web/apps/venus/bun.lock ./
RUN --mount=type=cache,target=/root/.bun/install/cache bun install --frozen-lockfile
COPY web/apps/venus .
RUN bun run build

FROM oven/bun:1.4.4-slim AS klyro-web-builder
WORKDIR /app/web/tools/klyro
COPY web/tools/klyro/package.json web/tools/klyro/bun.lock ./
RUN --mount=type=cache,target=/root/.bun/install/cache bun install --frozen-lockfile
COPY web/tools/klyro .
RUN bun run build

FROM nginx:1.30.7-alpine AS assets
COPY --from=web-builder /app/web/apps/pulsar/build/client /srv/orbit/web/apps/pulsar/build/client
COPY --from=venus-web-builder /app/web/apps/venus/build/client /srv/orbit/web/apps/venus/build/client
COPY --from=klyro-web-builder /app/web/tools/klyro/build/client /srv/orbit/web/tools/klyro/build/client
COPY web/apps/saturn /srv/orbit/web/apps/saturn

RUN find /srv/orbit/web -type f -size +512c \
    \( -name '*.js' -o -name '*.css' -o -name '*.svg' -o -name '*.json' -o -name '*.txt' -o -name '*.ico' \) \
    -exec gzip -9 -k {} +


FROM nginx:1.30.7-alpine

RUN addgroup -S circleit && adduser -S -u 1001 -G circleit circleit

COPY ./docker/nginx/nginx.conf /etc/nginx/nginx.conf
COPY --chown=circleit:circleit --from=assets /srv/orbit/web /srv/orbit/web

RUN touch /var/run/nginx.pid \
    && chown circleit:circleit /var/run/nginx.pid \
    && chown -R circleit:circleit /var/cache/nginx

USER circleit

EXPOSE 80

CMD ["nginx", "-g", "daemon off;"]
