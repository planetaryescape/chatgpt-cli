# Embedding on Linux is far slower than on the Mac

**Open.** Recorded on 2026-11-30 with 0.2.8 on an AMD Ryzen 5 3600 (6 cores, 12 threads).

The daemon restarted at 22:14:53 UTC with 3,018 of 50,239 chunks embedded. Its worker (`nice` 10) then reached 3,258 in 547 CPU seconds: about 2.3 CPU seconds a chunk. Saves come 16 at a time, so the count can be short by 16. The load average was about 35 because other jobs were running. [The Mac run](../explanation/embeddings.md#bounding-cpu) took about 0.04 seconds a chunk.

Load explains waiting, and CPU seconds exclude waiting, so load alone does not explain the gap. Nobody has measured an idle Linux machine or profiled the worker.

Next: run the same fixture on an idle x86_64 Linux machine, and check which tract kernels the release build selects.
