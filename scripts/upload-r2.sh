#!/bin/sh
set -eu
# aws fails on an AWS_PROFILE missing from this machine's config, even with the key variables set.
unset AWS_PROFILE
export AWS_DEFAULT_REGION=auto
exec python3 "$(dirname "$0")/downloads/upload.py" "$@"
