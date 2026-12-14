# Leonida Panel. Build from this folder: docker build -t leonida-panel .
# Ready-made images are at ghcr.io/parsa3323/leonida-panel. A panel built here
# says it's "dev" and doesn't update itself.
FROM node:22-alpine AS ui
WORKDIR /ui
COPY ui/package.json ui/package-lock.json ./
RUN npm ci
COPY ui/ ./
RUN npm run build

FROM rust:1-alpine AS server
RUN apk add --no-cache musl-dev
# Set by the workflow that publishes images, so the panel knows its version
# and where to look for newer ones.
ARG PANEL_VERSION
ARG PANEL_IMAGE
ENV PANEL_VERSION=${PANEL_VERSION} PANEL_IMAGE=${PANEL_IMAGE}
WORKDIR /panel
COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY --from=ui /ui/dist ./ui/dist
RUN cargo build --release --locked

FROM alpine:3
ARG PANEL_VERSION=dev
LABEL org.opencontainers.image.version=${PANEL_VERSION} \
      org.opencontainers.image.title="Leonida Panel"
RUN adduser -D -H -u 10001 panel && mkdir /data && chown panel /data
COPY --from=server /panel/target/release/leonida-panel /usr/local/bin/leonida-panel
USER panel
ENV PANEL_DATA=/data PANEL_PORT=8080
VOLUME /data
EXPOSE 8080
ENTRYPOINT ["leonida-panel"]
