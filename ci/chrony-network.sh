#!/usr/bin/env bash
#===----------------------------------------------------------------------===#
# Copyright (c) 2026 Dedalus Labs, Inc. and its contributors
# SPDX-License-Identifier: MIT
#===----------------------------------------------------------------------===#

# Point chronyd at public NTP servers only. Hosted runners ship it following
# the hypervisor's hardware clock, which publishes no error bound, so the Ntp
# provider rightly refuses it. CI runs it as root on a throwaway runner.
set -euo pipefail

readonly CONFIG=/etc/chrony/chrony.conf

cat > "$CONFIG" <<'CONF'
pool ntp.ubuntu.com iburst maxsources 4
driftfile /var/lib/chrony/chrony.drift
makestep 1 3
rtcsync
CONF
rm -f /etc/chrony/conf.d/*.conf /etc/chrony/sources.d/*
systemctl restart chrony
