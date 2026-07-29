# Applying the baseline patch

The companion patch was generated from the exact source slice represented by `tw2_a1.txt` to the `0.3.0` tree.

```bash
cd /path/to/terminal_warp2
git status --short                 # must be clean
git apply --check Nexus-Terminal-0.3.0-from-tw2_a1.patch
git apply --binary Nexus-Terminal-0.3.0-from-tw2_a1.patch
python3 scripts/static-validate.py
./scripts/check.sh
```

The full source ZIP is the preferred delivery artifact because it also contains generated binary icons and reference images. The binary patch is provided for review and controlled application.
