#!/bin/sh
# Decoys named python, python3, node, and nodejs (in host.sh also the MariaDB client) in front of the PATH of the
# `karat` process (M6 acceptance 1): a call to one is recorded in TRIPWIRE_LOG and fails, and then the calling script
# fails the run.
echo "$0 $*" >>"${TRIPWIRE_LOG:?}"
exit 97
