# Security

CodeMozo must never run or change the code it reads, use the network, or put source code or setting values
in its map or its page. The file `codemozo.db.facts` that `codemozo index` keeps next to the map is not the map:
it holds strings of the code, and is meant to stay on the computer that made it. If you find a way around one of these, please do not open a public issue. Open the
**Security** tab of this repository and choose **Report a vulnerability**, so that only the maintainers
can read it.

Fixes go into the newest version.
