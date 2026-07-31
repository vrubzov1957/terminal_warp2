# Benchmark plan

Measure on the fixed release Mac:

- native editor snapshot p95;
- hot-history ghost p95;
- first useful completion batch p95;
- FTS first page at one million entries;
- 100k/1M filesystem tree scan;
- large-repository Git status timeout/cache behavior;
- 10,000 overlay cycles and prompt cycles;
- 200 input events/s with stale-result rejection;
- idle CPU/RSS and byte-to-visible frame latency.

Use release builds and record hardware, OS, refresh rate, repository state and sample count.

## Git Review virtualization fixture

Create a deterministic large working-tree patch:

```bash
python3 scripts/git-review-stress-fixture.py /tmp/nexus-git-review-stress --force
```

The script asserts `2000 additions / 400 deletions` and reports the unified-patch line count. In a
release macOS build, open the fixture, launch Git Review and record scrolling plus unrelated menu
interaction with Instruments. The acceptance condition is that visible-row rendering remains smooth
and no full-patch element tree is rebuilt on mascot/menu/window repaint.
