# Builds Vesper's Debian package, cross-compiled so it's quick even for a Pi:
#
#   docker buildx build -f packaging/linux/Dockerfile --output dist .
#
# gives dist/vesper_<version>_arm64.deb (64-bit Raspberry Pi OS / Debian).
# For an ordinary PC add:  --build-arg ARCH=amd64
#
# Bookworm (Debian 12) is the base so the result runs there and on anything
# newer.
FROM --platform=linux/amd64 rust:1.92-bookworm AS build
ARG ARCH=arm64
RUN dpkg --add-architecture arm64 && apt-get update && \
    apt-get install -y --no-install-recommends \
        gcc-aarch64-linux-gnu libc6-dev-arm64-cross pkg-config \
        libasound2-dev:$ARCH libssl-dev:$ARCH && \
    rustup target add aarch64-unknown-linux-gnu
ENV CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc \
    CC_aarch64_unknown_linux_gnu=aarch64-linux-gnu-gcc \
    PKG_CONFIG_ALLOW_CROSS=1
WORKDIR /src
COPY native native
COPY packaging packaging
COPY images images
COPY audio audio
COPY branding/vesper_icon_256.png branding/vesper_icon_256.png
COPY CREDITS.md CREDITS.md
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/target \
    sh packaging/linux/make-deb.sh "$ARCH"

FROM scratch
COPY --from=build /out/ /
