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
