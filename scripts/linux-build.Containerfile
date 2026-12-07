# Build image for the Linux release packages (AppImage, deb, rpm). See scripts/linux-build.sh.
#
# Ubuntu 22.04 (glibc 2.35) is the oldest supported base: the binary and the AppImage run on that glibc or newer.
# The base image is pinned by digest; Node, rustup and the AppImage tools by version and SHA-256. Bump deliberately.
# Not pinned: the apt packages (current 22.04 archive).
#
# The Tauri bundler downloads AppRun, linuxdeploy and linuxdeploy-plugin-appimage (from its `continuous` tag) without a
# checksum when its tool folder lacks them, and the plugin's appimagetool may download the AppImage runtime the same way.
# The image holds checked copies instead: scripts/linux-build-inside.sh puts the first three into the bundler's tool
# folder before the build, LDAI_RUNTIME_FILE hands the plugin the runtime, and the build fails if anything was
# downloaded after all. The file names and sources are those of the bundler in @tauri-apps/cli TAURI_CLI_VERSION; after
# a bump of that package, read crates/tauri-bundler/src/bundle/linux/appimage/linuxdeploy.rs at the new tag first.
FROM docker.io/library/ubuntu:22.04@sha256:45e9ddc6895604674618a409ca9f73d301da8fdb75fe330e8e9a27b3b219e4ad

ARG NODE_VERSION=22.23.5
ARG NODE_SHA256=cdeb8670a0c81f51b4dc4ac61919f9b1ad917b304bf8221eb939570663d240f8
ARG RUSTUP_VERSION=1.29.3
ARG RUSTUP_SHA256=b1c8cb14e30889e7e2999e6b69e62d9e9b9ffc0f4df8180564d306d9680e6c55
# Must match rust-toolchain.toml.
ARG RUST_TOOLCHAIN=1.97.1

ENV DEBIAN_FRONTEND=noninteractive
# The same system packages as the Linux job in .github/workflows/ci.yml.
RUN apt-get update \
  && apt-get install -y --no-install-recommends \
    build-essential \
    ca-certificates \
    curl \
    file \
    libayatana-appindicator3-dev \
    librsvg2-dev \
    libssl-dev \
    libwebkit2gtk-4.1-dev \
    libxdo-dev \
    pkg-config \
    wget \
    xz-utils \
  && rm -rf /var/lib/apt/lists/*

RUN curl -fsSLo /tmp/node.tar.xz "https://nodejs.org/dist/v${NODE_VERSION}/node-v${NODE_VERSION}-linux-x64.tar.xz" \
  && echo "${NODE_SHA256}  /tmp/node.tar.xz" | sha256sum -c - \
  && tar -xJf /tmp/node.tar.xz -C /usr/local --strip-components=1 --no-same-owner \
  && rm /tmp/node.tar.xz

ENV RUSTUP_HOME=/usr/local/rustup CARGO_HOME=/usr/local/cargo PATH=/usr/local/cargo/bin:$PATH
RUN curl -fsSLo /tmp/rustup-init "https://static.rust-lang.org/rustup/archive/${RUSTUP_VERSION}/x86_64-unknown-linux-gnu/rustup-init" \
  && echo "${RUSTUP_SHA256}  /tmp/rustup-init" | sha256sum -c - \
  && chmod +x /tmp/rustup-init \
  && /tmp/rustup-init -y --no-modify-path --profile minimal --default-toolchain "${RUST_TOOLCHAIN}" \
    --component rustfmt --component clippy \
  && rm /tmp/rustup-init

# The AppImage tools of the bundler (see the top of this file). Must match package-lock.json.
ARG TAURI_CLI_VERSION=2.12.4
ARG APPRUN_SHA256=f30140a43a0a59e46db21bdefdf749b9e9f2c6946e92afabbacf98b8ae73fb4f
ARG LINUXDEPLOY_COMMIT=07333c6
ARG LINUXDEPLOY_SHA256=36a2d7e274d12e1050d0e9ecfe11d339ed54720b2bec464c286d53f8b07f5c62
ARG APPIMAGE_PLUGIN_TAG=1-alpha-20250213-1
ARG APPIMAGE_PLUGIN_SHA256=992d502a248e14ab185448ddf6f6e7d25558cb84d4623c354c3af350c25fccb3
ARG APPIMAGE_RUNTIME_TAG=20251108
ARG APPIMAGE_RUNTIME_SHA256=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
RUN mkdir -p /opt/appimage-tools && cd /opt/appimage-tools \
  && curl -fsSLo AppRun-x86_64 \
    "https://github.com/tauri-apps/binary-releases/releases/download/apprun-old/AppRun-x86_64" \
  && curl -fsSLo "linuxdeploy-${LINUXDEPLOY_COMMIT}-x86_64.AppImage" \
    "https://github.com/tauri-apps/binary-releases/releases/download/linuxdeploy-${LINUXDEPLOY_COMMIT}/linuxdeploy-x86_64.AppImage" \
  && curl -fsSLo linuxdeploy-plugin-appimage.AppImage \
    "https://github.com/linuxdeploy/linuxdeploy-plugin-appimage/releases/download/${APPIMAGE_PLUGIN_TAG}/linuxdeploy-plugin-appimage-x86_64.AppImage" \
  && curl -fsSLo runtime-x86_64 \
    "https://github.com/AppImage/type2-runtime/releases/download/${APPIMAGE_RUNTIME_TAG}/runtime-x86_64" \
  && printf '%s  %s\n' \
    "${APPRUN_SHA256}" AppRun-x86_64 \
    "${LINUXDEPLOY_SHA256}" "linuxdeploy-${LINUXDEPLOY_COMMIT}-x86_64.AppImage" \
    "${APPIMAGE_PLUGIN_SHA256}" linuxdeploy-plugin-appimage.AppImage \
    "${APPIMAGE_RUNTIME_SHA256}" runtime-x86_64 \
    | sha256sum -c - \
  && printf '%s\n' "${TAURI_CLI_VERSION}" > tauri-cli-version \
  && chmod -R a-w .

# linuxdeploy is an AppImage itself; containers have no FUSE, so it unpacks itself instead.
ENV APPIMAGE_EXTRACT_AND_RUN=1
# The plugin passes this file to appimagetool as --runtime-file.
ENV LDAI_RUNTIME_FILE=/opt/appimage-tools/runtime-x86_64

COPY linux-build-inside.sh /usr/local/bin/riggverk-linux-build
