# Leonida Panel. Build from this folder: docker build -t leonida-panel .
FROM node:22-alpine AS ui
WORKDIR /ui
COPY ui/package.json ui/package-lock.json ./
RUN npm ci
COPY ui/ ./
RUN npm run build

FROM rust:1-alpine AS server
RUN apk add --no-cache musl-dev
WORKDIR /panel
COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY --from=ui /ui/dist ./ui/dist
RUN cargo build --release --locked

FROM alpine:3
RUN adduser -D -H -u 10001 panel && mkdir /data && chown panel /data
COPY --from=server /panel/target/release/leonida-panel /usr/local/bin/leonida-panel
USER panel
ENV PANEL_DATA=/data PANEL_PORT=8080
VOLUME /data
EXPOSE 8080
ENTRYPOINT ["leonida-panel"]
