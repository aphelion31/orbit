FROM oven/bun:1.4.4-slim AS web-builder
WORKDIR /app/web/pulsar
COPY web/pulsar/package.json web/pulsar/bun.lock ./
RUN bun install --frozen-lockfile
COPY web/pulsar .
RUN bun run build

FROM oven/bun:1.4.4-slim AS venus-web-builder
WORKDIR /app/web/venus
COPY web/venus/package.json web/venus/bun.lock ./
RUN bun install --frozen-lockfile
COPY web/venus .
RUN bun run build

FROM nginx:1.30.7-alpine

RUN addgroup -S circleit && adduser -S -u 1001 -G circleit circleit

COPY ./docker/nginx/nginx.conf /etc/nginx/nginx.conf
COPY --from=web-builder /app/web/pulsar/build/client /srv/orbit/web/pulsar/build/client
COPY --from=venus-web-builder /app/web/venus/build/client /srv/orbit/web/venus/build/client
COPY web/saturn /srv/orbit/web/saturn

RUN find /srv/orbit/web -type f -size +512c \
    \( -name '*.js' -o -name '*.css' -o -name '*.svg' -o -name '*.json' -o -name '*.txt' -o -name '*.ico' \) \
    -exec gzip -9 -k {} + \
    && chown -R circleit:circleit /srv/orbit/web \
    && touch /var/run/nginx.pid \
    && chown circleit:circleit /var/run/nginx.pid \
    && chown -R circleit:circleit /var/cache/nginx

USER circleit

EXPOSE 80

CMD ["nginx", "-g", "daemon off;"]
