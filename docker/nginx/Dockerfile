FROM oven/bun:1.4.4-slim AS web-builder
WORKDIR /app/web/pulsar
COPY web/pulsar/package.json web/pulsar/bun.lock ./
RUN bun install --frozen-lockfile
COPY web/pulsar .
RUN bun run build

FROM alpine:3.21 AS mercury-fetcher
RUN apk add --no-cache bash curl unzip
COPY scripts/fetch-mercury.sh /tmp/fetch-mercury.sh
COPY docs/brand/mercury-mark.svg docs/brand/mercury-favicon.ico /tmp/brand/
RUN BRAND_DIR=/tmp/brand bash /tmp/fetch-mercury.sh /srv/orbit/web/mercury

FROM nginx:1.30.7-alpine

RUN addgroup -S circleit && adduser -S -u 1001 -G circleit circleit

COPY ./docker/nginx/nginx.conf /etc/nginx/nginx.conf
COPY --from=web-builder /app/web/pulsar/build/client /srv/orbit/web/pulsar/build/client
COPY web/saturn /srv/orbit/web/saturn
COPY --from=mercury-fetcher /srv/orbit/web/mercury /srv/orbit/web/mercury

RUN find /srv/orbit/web -type f -size +512c \
    \( -name '*.js' -o -name '*.css' -o -name '*.svg' -o -name '*.json' -o -name '*.wasm' -o -name '*.txt' -o -name '*.ico' \) \
    -exec gzip -9 -k {} + \
    && chown -R circleit:circleit /srv/orbit/web \
    && touch /var/run/nginx.pid \
    && chown circleit:circleit /var/run/nginx.pid \
    && chown -R circleit:circleit /var/cache/nginx

USER circleit

EXPOSE 80

CMD ["nginx", "-g", "daemon off;"]
