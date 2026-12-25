# Where the installers are built, so that they run on any Linux with glibc 2.35 or newer:
#   docker build -t trickshot-build tools
FROM ubuntu:22.04
RUN apt-get update && apt-get install -y --no-install-recommends gcc libc6-dev libasound2-dev libwayland-dev gcc-mingw-w64-x86-64 \
 && rm -rf /var/lib/apt/lists/*
