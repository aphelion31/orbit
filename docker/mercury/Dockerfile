# Orbit Mercury mail server (powered by Stalwart pure-Rust Tokio engine)
FROM stalwartlabs/stalwart:v0.16

USER root
COPY --chmod=755 docker/mercury/entrypoint.sh /usr/local/bin/mercury-entrypoint.sh
USER stalwart

ENTRYPOINT ["/bin/sh", "/usr/local/bin/mercury-entrypoint.sh"]
CMD []
