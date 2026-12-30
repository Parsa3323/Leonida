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

# xray, for the servers the panel runs itself (the Xray page). Checked against
# the digest published with it.
FROM alpine:3 AS xray
ARG TARGETARCH
ARG XRAY_VERSION=v26.11.9
RUN apk add --no-cache curl unzip \
 && case "$TARGETARCH" in \
      arm64) asset=Xray-linux-arm64-v8a.zip ;; \
      *) asset=Xray-linux-64.zip ;; \
    esac \
 && base="https://github.com/XTLS/Xray-core/releases/download/$XRAY_VERSION/$asset" \
 && curl -fsSL -o /xray.zip "$base" \
 && want=$(curl -fsSL "$base.dgst" | sed -n 's/^SHA2-256= *//p') \
 && echo "$want  /xray.zip" | sha256sum -c - \
 && unzip -o /xray.zip xray -d /out \
 && chmod 755 /out/xray

FROM alpine:3
ARG PANEL_VERSION=dev
# The versions up to this one that fixed something nobody should go without.
ARG PANEL_CRITICAL=
LABEL org.opencontainers.image.version=${PANEL_VERSION} \
      org.opencontainers.image.title="Leonida Panel" \
      com.leonida.panel.critical=${PANEL_CRITICAL}
RUN adduser -D -H -u 10001 panel && mkdir /data && chown panel /data
# For the WireGuard and OpenVPN servers on the panel's VPN page, the newest
# Alpine has each time the image is built for a release. The panel
# runs as its own user, so it gets copies of these that may manage the
# network. They only work when docker-compose.yml gives the container that
# right (cap_add: NET_ADMIN, and /dev/net/tun); the system's own stay as
# they are.
RUN apk add --no-cache iproute2 iptables wireguard-tools-wg wireguard-go openvpn libcap-setcap \
 && mkdir -p /usr/libexec/leonida /var/run/wireguard \
 && cp /sbin/ip /usr/libexec/leonida/ip \
 && cp "$(readlink -f "$(command -v iptables)")" /usr/libexec/leonida/xtables-nft-multi \
 && cp "$(command -v wg)" /usr/libexec/leonida/wg \
 && cp "$(command -v wireguard-go)" /usr/libexec/leonida/wireguard-go \
 && cp "$(command -v openvpn)" /usr/libexec/leonida/openvpn \
 && setcap cap_net_admin,cap_net_raw+ep /usr/libexec/leonida/ip \
 && setcap cap_net_admin,cap_net_raw+ep /usr/libexec/leonida/xtables-nft-multi \
 && setcap cap_net_admin+ep /usr/libexec/leonida/wg \
 && setcap cap_net_admin+ep /usr/libexec/leonida/wireguard-go \
 && setcap cap_net_admin+ep /usr/libexec/leonida/openvpn \
 && chown panel /var/run/wireguard
COPY --from=server /panel/target/release/leonida-panel /usr/local/bin/leonida-panel
COPY --from=xray /out/xray /usr/local/bin/xray
USER panel
ENV PANEL_DATA=/data PANEL_PORT=8080
VOLUME /data
# 8080 for the panel, and from 20000 for servers made on its Xray and VPN pages.
EXPOSE 8080
ENTRYPOINT ["leonida-panel"]
