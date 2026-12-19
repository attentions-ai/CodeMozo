#!/bin/sh
# prepare.sh <corpus folder>
#
# Deletes the example apps and the copies of other libraries that the Objective-C corpus holds, as
# CocoaAsyncSocket's copy of CocoaLumberjack, so that each library is in the corpus once and a use
# of it means its own repository. Run it once, after fetch.sh. It only deletes folders.
set -e
[ $# -eq 1 ] || { echo "usage: prepare.sh <corpus folder>" >&2; exit 2; }
for d in YapDatabase/Examples CocoaLumberjack/Demos CocoaAsyncSocket/Examples CocoaAsyncSocket/Source/Vendor \
    AFNetworking/Example AFOAuth2Manager/Carthage AFNetworkActivityLogger/Carthage XMPPFramework/Xcode/Examples; do
  if [ -d "$1/$d" ]; then echo "deleted $d"; rm -rf "$1/$d"; fi
done
