# 0031 The computer is kept awake while agents work, if its person says so
**Decision.** A setting, off until it is chosen: while agents work, or only while they work and the computer is not on its battery. The host holds it, as agents outlive the window. It starts the system's own program for it on the one spawn path (SI-7), by its whole path and with fixed arguments of the host's: `/usr/bin/caffeinate -i` on macOS (`-s` for "plugged in", which by its own manual holds only then) with `-w` and the host's process, and `/usr/bin/systemd-inhibit --what=idle:sleep --mode=block` on Linux. There is one for all runs. It is let go of 30 seconds after the last, when the setting changes, and with the host, however that ends.

**What counts as work.** A run that is on, unless its agent has waited ten minutes for an answer: nothing goes on until its person comes, and they wake the computer by coming.

**Outside the sandbox.** Neither program can do its work inside one. It is the person's own choice, as an editor or a terminal of theirs is (0019, 0022), and the token for it is made for that alone. No agent can ask for it, and nothing an agent says is among its arguments. Each time it is held is on record (SI-23), under a session it is held for.

**What it does not do.** A closed lid still puts the computer to sleep. On Linux the system may ask before it sleeps at a person's own word while it is held: `idle` alone would leave that be, but some desktops suspend by a timer of their own, and that `idle` stops it is not known. If the program is not there, or ends by itself (there is no logind), that is said in Settings and not tried over and over.

**Windows** has no program for it; the call it has instead (`SetThreadExecutionState`) needs `unsafe`, which belongs in `axiom-spawn` and in front of somebody who can run it. Until then it is "unavailable" there, in words.

**Verified.** With a stand-in for the program, on Linux: held once for many runs, let go of, kept over a restart, gone with the host. Neither real program has been seen to keep a computer awake. **Look again** when it has.
