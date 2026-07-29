# Semantic protocol

Nexus accepts standard OSC 133 A/B/C/D and OSC 7 with ST or BEL termination. A private OSC 633 marker carries integration version, current Nexus session identity and a compact shell catalog. The private marker is ignored unless its session identifier exactly matches the PTY environment value. Invalid transitions degrade metadata but never stop PTY parsing.
