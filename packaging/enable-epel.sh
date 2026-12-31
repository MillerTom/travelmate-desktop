#!/bin/sh
# Run once on AlmaLinux 10 before installing the rpm: webkit2gtk4.1 comes from EPEL.
set -e
dnf -y install epel-release dnf-plugins-core
dnf config-manager --set-enabled epel crb
