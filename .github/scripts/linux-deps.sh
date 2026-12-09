#!/usr/bin/env bash
# System libraries needed to build AiN on Debian/Ubuntu (x64). Needs Ubuntu 24.04+: xcap binds
# PipeWire 1.x headers, which 22.04 does not ship.
set -euo pipefail

sudo apt-get update
sudo apt-get install -y --no-install-recommends \
  build-essential \
  cmake \
  pkg-config \
  clang \
  libclang-dev \
  libssl-dev \
  libasound2-dev \
  libdbus-1-dev \
  libpipewire-0.3-dev \
  libspa-0.2-dev \
  libwayland-dev \
  libgbm-dev \
  libegl-dev \
  libxcb1-dev \
  libxcb-randr0-dev \
  libxcb-shm0-dev \
  libxrandr-dev \
  libx11-xcb-dev \
  libxkbcommon-dev \
  libxkbcommon-x11-dev \
  libfontconfig-dev \
  libfreetype-dev \
  libvulkan-dev \
  file \
  patchelf
