#!/usr/bin/env bash
# Local development targets for the Windows bench.
#
# Copy this file to `scripts/dev-env.local.sh` and fill in your machine. The local file is
# ignored by git, so host names, users and checkout paths never enter the published repository.
# `scripts/windows-check.sh` sources it automatically; every value can also be exported directly
# in the shell for a single run.
#
#     cp scripts/dev-env.example.sh scripts/dev-env.local.sh
#     $EDITOR scripts/dev-env.local.sh

# SSH host or IP of the Windows machine that runs the build/test bench.
export NEXUS_WIN_HOST="windows-bench.local"

# SSH user on that machine.
export NEXUS_WIN_USER="your-user"

# Repository checkout on the Windows machine, in Git Bash form.
export NEXUS_WIN_REPO="/d/dev/terminal_warp2"

# Git for Windows bash executable (the default is usually correct).
# export NEXUS_WIN_BASH="C:/Program Files/Git/bin/bash.exe"
