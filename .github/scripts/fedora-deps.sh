#!/usr/bin/env bash
# System libraries and tools to build, package (.rpm) and launch-check AiN on Fedora (x64), the
# counterpart of linux-deps.sh. Runs as root in a `fedora` container, or with sudo.
set -euo pipefail

SUDO=""
[ "$(id -u)" -eq 0 ] || SUDO=sudo

$SUDO dnf install -y --setopt=install_weak_deps=False \
  gcc \
  gcc-c++ \
  make \
  cmake \
  pkgconf-pkg-config \
  clang \
  clang-devel \
  git \
  curl \
  unzip \
  xz \
  file \
  patchelf \
  rpm-build \
  openssl-devel \
  alsa-lib-devel \
  dbus-devel \
  pipewire-devel \
  wayland-devel \
  mesa-libgbm-devel \
  mesa-libEGL-devel \
  libxcb-devel \
  libXrandr-devel \
  libX11-xcb \
  libX11-devel \
  libxkbcommon-devel \
  libxkbcommon-x11-devel \
  fontconfig-devel \
  freetype-devel \
  vulkan-loader-devel \
  mesa-vulkan-drivers \
  xorg-x11-server-Xvfb \
  xdpyinfo \
  xwininfo \
  dbus-x11 \
  ImageMagick \
  procps-ng
