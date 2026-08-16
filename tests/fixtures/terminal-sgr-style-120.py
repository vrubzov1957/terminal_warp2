#!/usr/bin/env python3
"""Manual SGR style fixture for iteration 120 visual acceptance.

The labels deliberately keep one attribute active at a time before exercising valid
combinations. A terminal renderer must not turn bold into faint/italic or vice versa.
"""

ESC = "\x1b["
RESET = f"{ESC}0m"

cases = [
    ("plain", "", "plain foreground"),
    ("bold-only", f"{ESC}1m", "bold only"),
    ("dim-only", f"{ESC}2m", "dim only"),
    ("italic-only", f"{ESC}3m", "italic only"),
    ("bold+italic", f"{ESC}1;3m", "bold italic"),
    ("bold+dim", f"{ESC}1;2m", "bold dim"),
]

for label, sgr, text in cases:
    print(f"{label:12} | {sgr}{text}{RESET} | after-reset")

print(f"ansi-green   | {ESC}32mgreen{RESET} | {ESC}1;32mbold green{RESET}")
print(f"ansi-cyan    | {ESC}36mcyan{RESET} | {ESC}1;36mbold cyan{RESET}")
print(f"bright-white | {ESC}97mbright white{RESET}")
