<!-- Written by tools/record_run.py from docs/results.json; do not edit by hand. -->
# Test results

How the importer does on the test corpus, measured after every full run: Inventor's parts and
assemblies first, Fusion's designs after them. Each system has its own files, runs and numbers.

## Latest: run 69, 5 December 2026

The plugin sets itself no limit; a process ended by a signal is no result.

### Parts (.ipt)

17716 parts.

| Result | Parts | Share |
|---|---:|---:|
| **Correct** | **13199** | **74.5 %** |
| &emsp;Exact | 7224 | 40.8 % |
| &emsp;Within tolerance | 72 | 0.4 % |
| &emsp;Import only | 5135 | 29.0 % |
| &emsp;No solid in the file | 768 | 4.3 % |
| **Differs (exact solid, no history)** | **3977** | **22.4 %** |
| **Unchecked or failed** | **540** | **3.0 %** |
| &emsp;No reference | 480 | 2.7 % |
| &emsp;Other | 60 | 0.3 % |

Counted by file name instead (11978 distinct parts, each exact only when every copy is): 4507 exact (37.6 %).

### Assemblies (.iam)

8304 assemblies, counted apart from the parts.

| Result | Assemblies | Share |
|---|---:|---:|
| **Exact** | **5842** | **70.4 %** |
| **Incomplete (occurrences left out)** | **1324** | **15.9 %** |
| **Differs** | **5** | **0.1 %** |
| **Unchecked or failed** | **1133** | **13.6 %** |
| &emsp;No reference | 1034 | 12.5 % |
| &emsp;Timeout | 56 | 0.7 % |
| &emsp;Error | 43 | 0.5 % |

Occurrences: 251103 read, 223515 placed, 146 suppressed (not placed, as Inventor shows them), 27020 left out; the most by reason: `part-no-solid` 14428, `part-not-found` 9551, `occurrence-no-document` 2346, `occurrence-over-placements` 471, `part-solid-refused` 167, `document-inside` 25, `occurrence-no-placement` 17, `weld-beads-not-placed` 15.

Placed bodies: 333114; 268244 measured, 63670 placement only, 1227 not compared.

Constraints: 228152 read, 64230 written, 11258 refused by SolidCraft, 152664 not imported.

## All runs

### Parts (.ipt)

Newest first. Shares of all parts in that run.

| Run | Date | Parts | Correct | Exact | Import only | Differs | No reference | No solid | Other | Plugin gives history |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 69 | 2026-12-05 | 17716 | **74.5 %** | 40.8 % | 29.0 % | 22.4 % | 2.7 % | 4.3 % | 0.3 % | 41.1 % |
| 68 | 2026-12-05 | 17716 | **74.5 %** | 40.8 % | 29.0 % | 22.4 % | 2.7 % | 4.3 % | 0.3 % | 41.1 % |
| 67 | 2026-12-04 | 17716 | **74.5 %** | 40.8 % | 29.0 % | 22.4 % | 2.7 % | 4.3 % | 0.3 % | 41.1 % |
| 66 | 2026-12-02 | 17716 | **74.3 %** | 40.6 % | 29.0 % | 22.6 % | 2.8 % | 4.3 % | 0.3 % | 41.0 % |
| 65 | 2026-12-01 | 17716 | **74.3 %** | 40.6 % | 28.9 % | 22.6 % | 2.8 % | 4.3 % | 0.3 % | 41.0 % |
| 64 | 2026-12-01 | 17716 | **74.2 %** | 40.6 % | 28.9 % | 22.7 % | 2.8 % | 4.3 % | 0.3 % | 40.9 % |
| 63 | 2026-12-01 | 17716 | **74.0 %** | 40.4 % | 28.9 % | 22.9 % | 2.8 % | 4.3 % | 0.3 % | 40.7 % |
| 62 | 2026-12-01 | 17716 | **73.6 %** | 40.3 % | 28.6 % | 22.7 % | 3.4 % | 4.3 % | 0.3 % | 40.7 % |
| 61 | 2026-12-01 | 17716 | **73.4 %** | 40.3 % | 28.4 % | 22.5 % | 3.8 % | 4.3 % | 0.3 % | 40.7 % |
| 60 | 2026-11-30 | 17716 | **72.8 %** | 40.1 % | 28.0 % | 22.5 % | 4.4 % | 4.3 % | 0.3 % | 40.4 % |
| 59 | 2026-11-30 | 17716 | **72.7 %** | 40.1 % | 28.0 % | 22.5 % | 4.4 % | 4.3 % | 0.3 % | 40.4 % |
| 58 | 2026-11-30 | 17716 | **72.7 %** | 40.1 % | 27.9 % | 22.5 % | 4.4 % | 4.3 % | 0.3 % | 40.4 % |
| 57 | 2026-11-28 | 17716 | **72.5 %** | 39.9 % | 27.9 % | 22.4 % | 4.7 % | 4.3 % | 0.4 % | 40.3 % |
| 56 | 2026-11-27 | 17716 | **70.0 %** | 38.4 % | 27.0 % | 21.2 % | 8.4 % | 4.2 % | 0.3 % | 38.8 % |
| 55 | 2026-11-27 | 17716 | **70.0 %** | 38.4 % | 27.0 % | 21.2 % | 8.4 % | 4.2 % | 0.3 % | 38.8 % |
| 54 | 2026-11-27 | 17716 | **70.0 %** | 38.4 % | 27.0 % | 21.2 % | 8.4 % | 4.2 % | 0.3 % | 38.8 % |
| 53 | 2026-11-27 | 17716 | **70.0 %** | 38.4 % | 27.0 % | 21.2 % | 8.4 % | 4.2 % | 0.4 % | 38.8 % |
| 52 | 2026-11-26 | 17716 | **69.6 %** | 38.2 % | 26.9 % | 21.5 % | 8.5 % | 4.2 % | 0.3 % | 38.6 % |
| 51 | 2026-11-26 | 17716 | **69.6 %** | 38.2 % | 26.9 % | 21.5 % | 8.5 % | 4.2 % | 0.4 % | 38.6 % |
| 50 | 2026-11-25 | 17716 | **69.5 %** | 38.1 % | 26.8 % | 21.5 % | 8.6 % | 4.2 % | 0.4 % | 38.5 % |
| 49 | 2026-11-25 | 17716 | **69.5 %** | 38.1 % | 26.8 % | 21.5 % | 8.6 % | 4.2 % | 0.4 % | 38.5 % |
| 48 | 2026-11-24 | 17716 | **69.2 %** | 37.8 % | 26.8 % | 22.0 % | 8.4 % | 4.2 % | 0.4 % | 38.2 % |
| 47 | 2026-11-24 | 17716 | **69.2 %** | 37.8 % | 26.8 % | 22.0 % | 8.4 % | 4.2 % | 0.4 % | 38.2 % |
| 46 | 2026-11-24 | 17716 | **69.2 %** | 37.8 % | 26.8 % | 22.0 % | 8.4 % | 4.2 % | 0.4 % | 38.2 % |
| 45 | 2026-11-24 | 17716 | **69.2 %** | 37.8 % | 26.8 % | 22.0 % | 8.4 % | 4.2 % | 0.4 % | 38.2 % |
| 44 | 2026-11-24 | 17716 | **69.2 %** | 37.8 % | 26.8 % | 22.0 % | 8.4 % | 4.2 % | 0.4 % | 38.2 % |
| 43 | 2026-11-24 | 17716 | **69.2 %** | 37.8 % | 26.8 % | 22.0 % | 8.4 % | 4.2 % | 0.4 % | 38.1 % |
| 42 | 2026-11-23 | 10711 | **66.6 %** | 47.4 % | 15.3 % | 27.2 % | 6.0 % | 3.5 % | 0.3 % | 47.8 % |
| 41 | 2026-11-23 | 10711 | **66.6 %** | 47.4 % | 15.3 % | 27.2 % | 6.0 % | 3.5 % | 0.3 % | 47.8 % |
| 40 | 2026-11-23 | 10711 | **66.6 %** | 47.4 % | 15.3 % | 27.2 % | 6.0 % | 3.5 % | 0.3 % | 47.8 % |
| 39 | 2026-11-23 | 10711 | **66.6 %** | 47.4 % | 15.3 % | 27.2 % | 6.0 % | 3.5 % | 0.3 % | 47.8 % |
| 38 | 2026-11-22 | 10711 | **66.6 %** | 47.4 % | 15.3 % | 27.2 % | 6.0 % | 3.5 % | 0.3 % | 47.8 % |
| 37 | 2026-11-22 | 10711 | **66.1 %** | 47.1 % | 15.1 % | 26.9 % | 6.6 % | 3.5 % | 0.3 % | 47.5 % |
| 36 | 2026-11-22 | 10711 | **66.1 %** | 47.1 % | 15.1 % | 26.9 % | 6.6 % | 3.5 % | 0.4 % | 47.5 % |
| 35 | 2026-11-22 | 10711 | **66.1 %** | 47.1 % | 15.1 % | 27.0 % | 6.6 % | 3.5 % | 0.3 % | 47.5 % |
| 34 | 2026-11-22 | 10711 | **66.0 %** | 47.0 % | 15.1 % | 27.1 % | 6.6 % | 3.5 % | 0.4 % | 47.5 % |
| 33 | 2026-11-21 | 10711 | **65.7 %** | 47.0 % | 15.1 % | 27.4 % | 6.6 % | 3.5 % | 0.4 % | 47.2 % |
| 32 | 2026-11-21 | 10711 | **65.3 %** | 46.7 % | 15.1 % | 27.8 % | 6.6 % | 3.5 % | 0.4 % | 46.7 % |
| 31 | 2026-11-21 | 10711 | **65.3 %** | 46.6 % | 15.1 % | 27.8 % | 6.6 % | 3.5 % | 0.4 % | 46.6 % |
| 30 | 2026-11-21 | 10711 | **65.2 %** | 46.6 % | 15.1 % | 27.8 % | 6.6 % | 3.5 % | 0.4 % | 46.6 % |
| 29 | 2026-11-21 | 10131 | **64.6 %** | 45.7 % | 15.5 % | 28.4 % | 6.6 % | 3.3 % | 0.4 % | 45.7 % |
| 28 | 2026-11-21 | 7629 | **64.7 %** | 50.7 % | 9.5 % | 29.8 % | 5.1 % | 4.3 % | 0.4 % | 50.8 % |
| 27 | 2026-11-21 | 7629 | **64.7 %** | 50.7 % | 9.5 % | 29.8 % | 5.1 % | 4.3 % | 0.4 % | 50.8 % |
| 26 | 2026-11-21 | 7629 | **64.7 %** | 50.7 % | 9.5 % | 29.8 % | 5.1 % | 4.3 % | 0.4 % | 50.7 % |
| 25 | 2026-11-21 | 7629 | **60.0 %** | 50.4 % | 9.5 % | 30.1 % | 9.5 % | – | 0.4 % | 50.3 % |
| 24 | 2026-11-21 | 7629 | **60.0 %** | 50.4 % | 9.5 % | 30.1 % | 9.5 % | – | 0.4 % | 47.7 % |
| 23 | 2026-11-21 | 7629 | **60.0 %** | 50.4 % | 9.5 % | 30.1 % | 9.5 % | – | 0.4 % | 46.9 % |
| 22 | 2026-11-21 | 7629 | **59.2 %** | 49.6 % | 9.5 % | 30.9 % | 9.5 % | – | 0.4 % | 46.9 % |
| 21 | 2026-11-21 | 7629 | **59.2 %** | 49.6 % | 9.5 % | 30.9 % | 9.5 % | – | 0.4 % | – |
| 20 | 2026-11-21 | 7629 | **59.1 %** | 49.5 % | 9.5 % | 31.0 % | 9.5 % | – | 0.4 % | – |
| 19 | 2026-11-21 | 7629 | **57.9 %** | 48.3 % | 9.5 % | 32.2 % | 9.5 % | – | 0.5 % | – |
| 18 | 2026-11-21 | 7629 | **56.6 %** | 47.0 % | 9.5 % | 33.4 % | 9.5 % | – | 0.4 % | – |
| 17 | 2026-11-21 | 7629 | **56.6 %** | 47.0 % | 9.5 % | 32.7 % | 10.2 % | – | 0.4 % | – |
| 16 | 2026-11-20 | 7629 | **56.4 %** | 46.8 % | 9.5 % | 32.4 % | 10.4 % | – | 0.9 % | – |
| 15 | 2026-11-20 | 7629 | **56.3 %** | 46.7 % | 9.5 % | 32.6 % | 10.4 % | – | 0.7 % | – |
| 14 | 2026-11-20 | 7210 | **55.6 %** | 46.2 % | 9.3 % | 32.8 % | 10.7 % | – | 0.9 % | – |
| 13 | 2026-11-20 | 7210 | **54.7 %** | 45.3 % | 9.3 % | 33.9 % | 10.8 % | – | 0.6 % | – |
| 12 | 2026-11-20 | 7210 | **54.0 %** | 44.6 % | 9.2 % | 33.4 % | 12.0 % | – | 0.6 % | – |
| 11 | 2026-11-20 | 7210 | **53.5 %** | 44.2 % | 9.2 % | 33.9 % | 12.0 % | – | 0.6 % | – |
| 10 | 2026-11-20 | 7210 | **53.0 %** | 43.9 % | 8.9 % | 31.2 % | 15.2 % | – | 0.6 % | – |
| 9 | 2026-11-20 | 7210 | **51.2 %** | 42.3 % | 8.9 % | 32.9 % | 15.2 % | – | 0.7 % | – |
| 8 | 2026-11-20 | 7210 | **49.6 %** | 40.7 % | 8.9 % | 34.5 % | 15.2 % | – | 0.7 % | – |
| 7 | 2026-11-20 | 7210 | **39.5 %** | 39.5 % | – | 44.6 % | 15.2 % | – | 0.7 % | – |
| 6 | 2026-11-20 | 4979 | **39.8 %** | 39.8 % | – | 46.4 % | 13.1 % | – | 0.6 % | – |
| 5 | 2026-11-20 | 4979 | **36.1 %** | 36.1 % | – | 50.0 % | 13.2 % | – | 0.7 % | – |
| 4 | 2026-11-20 | 4979 | **35.9 %** | 35.9 % | – | 50.7 % | 13.5 % | – | 0.0 % | – |
| 3 | 2026-11-20 | 4979 | **27.4 %** | 27.4 % | – | 59.2 % | 13.5 % | – | 0.0 % | – |
| 2 | 2026-11-20 | 4979 | **21.1 %** | 21.1 % | – | 65.5 % | 13.5 % | – | 0.0 % | – |
| 1 | 2026-11-20 | 4979 | **15.4 %** | 15.4 % | – | 59.9 % | 24.7 % | – | 0.0 % | – |

Before run 8, import-only parts were counted in Differs, so Correct is lower there. Before run 26, files with no solid body were counted in No reference.

### Assemblies (.iam)

Newest first. Shares of all assemblies in that run; runs without a row measured parts only.

| Run | Date | Assemblies | Exact | Incomplete | Differs | No reference | Timeout | Error | Occurrences placed | Bodies measured | Constraints written | Plugin exact |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 69 | 2026-12-05 | 8304 | **70.4 %** | 15.9 % | 0.1 % | 12.5 % | 0.7 % | 0.5 % | 223515 of 251103 | 268244 of 333114 | 64230 of 228152 | – |
| 68 | 2026-12-05 | 8304 | **70.4 %** | 16.2 % | 0.1 % | 12.5 % | 0.5 % | 0.5 % | 226028 of 254079 | 286655 of 526524 | 64432 of 232825 | – |
| 67 | 2026-12-04 | 8304 | **70.3 %** | 15.9 % | 0.1 % | 12.5 % | 0.7 % | 0.5 % | 224965 of 252610 | 271455 of 335664 | 64021 of 230081 | – |
| 66 | 2026-12-02 | 8304 | **70.4 %** | 16.5 % | 0.1 % | 12.5 % | 0.1 % | 0.5 % | 231152 of 259700 | 310686 of 540117 | 64479 of 238703 | – |
| 65 | 2026-12-01 | 8304 | **70.4 %** | 16.5 % | 0.1 % | 12.5 % | 0.1 % | 0.5 % | 231822 of 260383 | 308820 of 542904 | 64589 of 239074 | – |
| 64 | 2026-12-01 | 8304 | **70.4 %** | 16.4 % | 0.1 % | 12.5 % | 0.2 % | 0.5 % | 231822 of 260383 | 308170 of 541242 | 64589 of 239074 | – |
| 63 | 2026-12-01 | 8304 | **70.4 %** | 16.4 % | 0.1 % | 12.5 % | 0.2 % | 0.5 % | 231415 of 259955 | 308004 of 541046 | 64589 of 238616 | – |
| 62 | 2026-12-01 | 8304 | **69.2 %** | 17.6 % | 0.1 % | 12.5 % | 0.2 % | 0.5 % | 231822 of 260383 | 307922 of 541242 | 64319 of 239074 | – |
| 61 | 2026-12-01 | 8304 | **68.9 %** | 17.8 % | 0.1 % | 12.5 % | 0.2 % | 0.5 % | 229583 of 258324 | 307619 of 534972 | 63850 of 237399 | – |
| 60 | 2026-11-30 | 8304 | **67.2 %** | 19.6 % | 0.1 % | 12.5 % | 0.1 % | 0.5 % | 226324 of 260537 | 299105 of 528434 | 64073 of 239313 | – |
| 59 | 2026-11-30 | 8304 | **67.2 %** | 19.6 % | 0.1 % | 12.5 % | 0.1 % | 0.5 % | 226324 of 260537 | 299105 of 528434 | 64073 of 239313 | – |
| 58 | 2026-11-30 | 8304 | **67.2 %** | 19.6 % | 0.1 % | 12.5 % | 0.1 % | 0.5 % | 226993 of 261243 | 299105 of 528434 | 64073 of 240173 | – |
| 57 | 2026-11-28 | 8304 | **67.0 %** | 19.9 % | 0.1 % | 12.5 % | 0.1 % | 0.5 % | 227241 of 261522 | 306841 of 529877 | 68263 of 240554 | – |
| 56 | 2026-11-27 | 8304 | **63.6 %** | 19.1 % | 0.1 % | 16.7 % | 0.1 % | 0.5 % | 206573 of 259716 | 281044 of 490869 | 56013 of 238512 | – |
| 55 | 2026-11-27 | 8304 | **63.6 %** | 19.1 % | <0.1 % | 16.7 % | 0.1 % | 0.5 % | 203824 of 255067 | 281034 of 490191 | 56000 of 231436 | – |
| 54 | 2026-11-27 | 8304 | **63.6 %** | 19.1 % | <0.1 % | 16.7 % | 0.2 % | 0.5 % | 203728 of 254930 | 282379 of 486149 | 55802 of 231727 | – |
| 53 | 2026-11-27 | 8304 | **63.6 %** | 19.0 % | <0.1 % | 16.7 % | 0.2 % | 0.5 % | 202300 of 254342 | 282379 of 481284 | 54312 of 231362 | – |
| 52 | 2026-11-26 | 8304 | **63.4 %** | 19.2 % | 0.1 % | 16.7 % | 0.2 % | 0.5 % | 204080 of 256121 | 281354 of 486114 | 54684 of 234257 | – |
| 51 | 2026-11-26 | 8304 | **63.4 %** | 19.2 % | 0.1 % | 16.7 % | 0.2 % | 0.5 % | 203081 of 255031 | 279879 of 480849 | 54447 of 233346 | – |
| 50 | 2026-11-25 | 8304 | **63.0 %** | 18.9 % | 0.1 % | 16.7 % | 0.9 % | 0.5 % | 183305 of 233124 | 240951 of 256698 | 51896 of 206397 | – |
| 49 | 2026-11-25 | 8304 | **63.0 %** | 19.3 % | 0.1 % | 16.7 % | 0.4 % | 0.5 % | 198853 of 249974 | 269427 of 469856 | 39099 of 96418 | – |
| 48 | 2026-11-24 | 8304 | **61.9 %** | 20.5 % | 0.1 % | 16.8 % | 0.2 % | 0.5 % | 205022 of 257150 | 110144 of 482794 | 40959 of 97506 | – |
| 47 | 2026-11-24 | 8304 | **61.1 %** | 21.4 % | 0.1 % | 16.7 % | 0.2 % | 0.5 % | 206908 of 259941 | 109670 of 484958 | 40962 of 98395 | – |
| 46 | 2026-11-24 | 8304 | **61.9 %** | 20.5 % | 0.1 % | 16.7 % | 0.2 % | 0.5 % | 206665 of 259668 | 109641 of 484927 | 40962 of 98166 | – |
| 45 | 2026-11-24 | 8304 | **61.9 %** | 20.4 % | 0.2 % | 16.7 % | 0.2 % | 0.5 % | 207420 of 260125 | 109231 of 847646 | 41021 of 98232 | – |
| 44 | 2026-11-24 | 8304 | **61.9 %** | 20.3 % | 0.2 % | 16.7 % | 0.4 % | 0.5 % | 204429 of 257015 | 108577 of 839437 | 40359 of 97297 | – |
| 43 | 2026-11-24 | 8304 | **61.9 %** | 19.6 % | 0.1 % | 16.7 % | 1.1 % | 0.5 % | 192197 of 243383 | 105099 of 808882 | 37327 of 96049 | – |
| 42 | 2026-11-23 | 5219 | **58.8 %** | 21.0 % | 0.7 % | 18.4 % | 1.0 % | 0.2 % | 121067 of 159863 | 87939 of 673840 | 29302 of 77328 | – |

## What changed

- **Run 69** (`460cacb`): The plugin sets itself no limit; a process ended by a signal is no result
- **Run 68** (`0978c08`): Visibility carried over: sketches, items hidden by the active design view, kinds switched off by Object Visibility
- **Run 67** (`f19ded4`): SolidCraft 0.54.1 (design document solidcraft/77): 42 parts became exact and 18 no longer; assemblies measured with 4 jobs after the memory cap was reached twice with 6
- **Run 66** (`40d5a14`): the project became one Autodesk import with Inventor as a system; a spline surface's border just beside its faces is written further
- **Run 65** (`f1dfc64`): a hole whose centre lies above the body is drilled from its plane
- **Run 64** (`989a28f`): the copies of the step that makes the body join it (mirror, pattern)
- **Run 63** (`0f2f9e1`): stored solids SolidCraft misread: closed spline edges, bands with no free ruling, torus faces that keep the handle
- **Run 62** (`1b909b5`): an elliptical cone of the stored solid is written as an exact rational net
- **Run 61** (`915ece9`): a whole ring or ball of the stored solid is carried over (face without edge loop); the assembly check compares no box for such a part
- **Run 60** (`f693110`): a hole names the point that stays when SolidCraft 0.52.0 merges two
- **Run 59** (`009de48`): the Rust code formatted with rustfmt (layout only); the same results as run 58
- **Run 58** (`8e381c7`): SolidCraft 0.52.0 (solidcraft/75): sketch points keep their ids, the new wording of a conflict between grounded parts
- **Run 57** (`8e06014`): SolidCraft 0.50.0 (solidcraft/69); the stored solid of releases 2008 to 2013 read; the tool renamed inventor2sc
- **Run 56** (`a6772c1`): a design over the open limit keeps its refused parts
- **Run 55** (`965e586`): the STEP uncertainty stays below the thinnest face (band, cone height, torus radius)
- **Run 54** (`85f19d5`): three time rules for slow assemblies (slow opening, parts refused alone, unfinished parts not compared)
- **Run 53** (`6f0a5e0`): 0.49.1: fillet corners as mitre, STEP uncertainty from the edges' own distance, check fix for same-named parts, design-over-open-limit named
- **Run 52** (`94383bf`): a projected edge names its body where the file says whose edge it is (0.49.1 refuses a point on two bodies' edges)
- **Run 51** (`1b924e9`): SolidCraft 0.49.1 (design format 68); the nested constraints' time limit by a refused opening's own time; 6 jobs
- **Run 50** (`2b0f7f6`): an assembly's own work planes, axes and points written; the constraints and joints of sub-assembly files written once per component
- **Run 49** (`dc23681`): SolidCraft 0.48.1 (design format 66); weld beads placed; a weldment's stand-in without beads is no loss; the pole of a sphere's frame outside its faces; constraint kinds 11 and 12 named
- **Run 48** (`f87dcf8`): an occurrence changed by an assembly feature is placed with the solid the assembly stores for it
- **Run 47** (`8b4b401`): features made in an assembly named as losses; an occurrence they changed is compared with the solid the assembly stores for it, so a part placed uncut makes the assembly incomplete
- **Run 46** (`a96868c`): assembly check: body names as SolidCraft gives them, parts it cannot measure counted as it lists them, over 100000 placements left out and named; one opening shared by the importer's proof and the check
- **Run 45** (`7ca6487`): an assembly's parts follow the Feature history option in the plugin, joints in the plugin; the run keeps the parts as solids: no verdict moved
- **Run 44** (`09aa273`): angle, plane-cylinder tangent and the six joint kinds written (command line); timeouts measured again alone
- **Run 43** (`ce069e2`): corpus extended by 19 published hardware projects (17716 parts, 8304 assemblies); winding faces in half turns; assembly check: constraints proved at open, bodies chosen from the assembly, tolerance rule
- **Run 42** (`d565939`): assemblies measured in every run, apart from the parts (first full assembly run); mate, flush and insert written as constraints
- **Run 41** (`fa1de31`): assembly constraints read and proved on geometry (parts unchanged)
- **Run 40** (`ee15d68`): the plugin's budget for assemblies, a dot-named part left out (parts unchanged)
- **Run 39** (`6d51ef5`): the plugin opens assemblies (parts unchanged)
- **Run 38** (`67afbac`): SolidCraft 0.46.2 (design document solidcraft/64)
- **Run 37** (`f868930`): the part is one component with its iProperties as the component's properties
- **Run 36** (`3cb5845`): The iProperties go into the design's metadata (option file_properties); every part measured again, 8 more slow parts time out
- **Run 35** (`0c224e4`): Small fixes: parameter names SolidCraft reserves, a midpoint on a piece of an origin axis, refused symmetry constraints
- **Run 34** (`fb48c56`): The edge gap SolidCraft reports on the stored solid widens the area limit; import option for the exact solid only
- **Run 33** (`e03273d`): Ellipses and splines of a sketch are drawn as the curves the file holds
- **Run 32** (`2179cd5`): Lofts through profiles of 2D sketches (free ends, no rails) are carried over
- **Run 31** (`2dc3048`): The list of bodies a feature names is read in files from release 2019 on; pieces that meet at one point are bodies of their own
- **Run 30** (`99bb3d1`): Corpus grown to 10711 parts (580 more: 13 Autodesk and NIST sets); a Split that trims a solid at a plane is carried over
- **Run 29** (`da0a161`): Corpus grown to 10131 parts (2502 more from GitHub); a join, cut or hole works on the bodies the file names; parts that differ with nothing lost name the feature where they depart
- **Run 28** (`e679385`): the plugin on large parts: it asks for the fuel and time SolidCraft allows without asking the user (100 billion, 600 s), the importer reads the stored solid once and prunes its searches, and a part still too large gets less of an import instead of none; in the real plugin 8 of 3577 distinct parts get no design (198 before); verdicts unchanged
- **Run 27** (`51fb759`): the plugin gets the script route's helps (owner's decision): a feature SolidCraft refuses in the design is left out and named, a refused fillet is asked another way, within a budget of time and fuel; no design is handed out with a failed feature in it; the plugin would give the history for 3877 parts (50.8 %)
- **Run 26** (`9452693`): the owner's rules: files with no solid body get their own verdict NO SOLID (331, out of No reference); more bodies than the stored solid are equal when its pieces account for them; a mirror or pattern source that makes no geometry is no lost feature and the pattern is built from its other sources; the plugin says when the history was not compared
- **Run 25** (`8c0bbbf`): the plugin's rule (owner's decision): a lost feature that the stored history proves left the solid as it was no longer forces the exact body; the plugin would give the history for 3841 parts (50.3 %); verdicts unchanged
- **Run 24** (`8df2e07`): "Driven Length" of a frame member is a folder an add-in made, with no geometry: set aside, no longer a lost feature; the plugin would give the history for 3641 parts (47.7 %)
- **Run 23** (`97d1382`): the script route builds what the document builds: a join or holes from a sketch on a face reach every body, a sketch whose face pick SolidCraft refuses goes on its own plane; timeouts retried once
- **Run 22** (`e895206`): the check also measures the design document the plugin writes: the plugin would give the history for 3578 parts (46.9 %), import only 679, the exact body 2623, the history unchecked 723; verdicts unchanged
- **Run 21** (`5e957ee`): a refused fillet is asked another way when the result is proven against the file's body after that step (picked edges only, one fillet per edge); a body SolidCraft cannot measure after a fillet is named as a refusal
- **Run 20** (`576286c`): chamfers with two distances or an angle: the file names the face of the first distance, SolidCraft takes the face that looks upwards more; carried over where that can be predicted
- **Run 19** (`b2826de`): extrude extents: kind 4 (up to the next face) ended where the walls end in the feature's own history step, kind 12 (a distance from a plane), ends on faces that are not planes
- **Run 18** (`a7912dc`): stored solid: helix edges and the faces swept along a helix are written as splines (error below 1e-7 mm): 56 parts gained a reference (55 differ, 1 import only; all have coil or thread features that are not converted)
- **Run 17** (`a51d542`): SolidCraft 0.45.0 (was 0.44.1), same importer: 18 parts became exact (the shell of 22-1x Part Bins is built right, VE-150 Top Ring), 2 lost exact (sketch constraints now refused), 22 parts gained a reference; timeouts retried once
- **Run 16** (`3321626`): projected sketch edges read from the body at the sketch's place: 8 parts became exact (GA06.ipt back), 3460 fewer projection losses (curves follow the body again); Cover.ipt x5 back to REBUILD FAILED (refusal limit), 3 more timeouts. Last run on SolidCraft 0.44.1
- **Run 15** (`ad19433`): corpus + 419 Inventor 2014 parts from PapaCAD projects (231 exact, 55 import only, 112 differ, 21 no reference); same importer as run 14; old 7210: 3333 exact (46.2 %), 5 timeouts back to differs after a retry
- **Run 14** (`fa0a3b3`): fillet and chamfer edges located on the body before the feature (edge ids on the stored solid's edges): 71 parts became exact, GA06.ipt lost exact, 10 parts lost within tolerance (a later fillet is refused on the more faithful body), 18 more timeouts (to be retried)
- **Run 13** (`656675c`): a solid that touches itself along an edge is carried over (87 parts gained a reference: 3 exact, 5 import only, 79 differ); one body in several pieces equals the stored bodies when everything else is equal (owner's decision): 44 exact
- **Run 12** (`2d04c7a`): extrudes with a second side carried over; an edge that later features make is no longer projected: 32 parts became exact, none lost; 6 parts DIFFERS to TIMEOUT, 5 Cover.ipt REBUILD FAILED to DIFFERS
- **Run 11** (`0b0afbc`): stored solid: the check counts the kernel's faces and reads the import's remarks, thin flat rings written as two arcs: 240 parts gained a reference (15 exact, 28 import only, 197 differ), 9 lost theirs because SolidCraft turns faces over
- **Run 10** (`658abee`): sweep carried over (path in a 2D sketch; new body, join, cut): 116 parts became exact and 10 within tolerance, none worse
- **Run 9** (`e2b247a`): shell carried over (wall inside or outside, removed faces picked on the body before the shell): 121 parts became exact, none worse
- **Run 8** (`3e38939`): imported and derived bodies brought in as they were at their feature (642 parts are now IMPORT ONLY, counted apart from exact); 4 TIMEOUT to DIFFERS come from the check's cache, not the importer
- **Run 7** (`2eaddce`): corpus + 2231 GitHub parts (old 4979: 2012 exact, 40.4 %; GitHub: 835 exact, 37.4 %); picks trusted again after a through-all stand-in (28 screws exact again)
- **Run 6** (`9b1c5c4`): extrudes to a plane and from one plane to another (215 parts became exact); 28 screws with extent kind 4 went from exact to differs (fixed after the run); 5 rebuild failed
- **Run 5** (`2a722db`): fillet edges named by the two faces that meet there; check: 300 s limit per part (33 timeouts are in Other, all differs or no reference before)
- **Run 4** (`2218b66`): holes, rectangular and circular patterns, history read as a tree, cosmetic and suppressed features set aside
- **Run 3** (`639ee96`): profiles picked by region point, fillet edges through the stored solid, chamfers
- **Run 2** (`bd966ac`): revolves, curves projected from the body; reader: spline surfaces, tolerant edges, elliptical cylinders
- **Run 1** (`b7e6b8a`): first run with the stored-solid check (reader: plane, cylinder, cone, torus, sphere, voids, spline curves)

## What the results mean

Each part's rebuilt history is compared with the solid stored in the file: body count, volume,
surface area, bounding box and centre of mass.

- **Exact**: the rebuilt history equals the stored solid.
- **Within tolerance**: equal within the accuracy of approximated faces stored in the file.
- **Import only**: equal, but the part has no history of its own (its body was imported whole or
  derived from another part in Inventor). Counted in Differs before run 8.
- **Correct** = exact + within tolerance + import only + no solid: what the user gets right.
- **Differs**: the history does not match yet; the plugin gives the exact solid as one body.
- **No reference**: the stored solid cannot be read yet, so the part is not checked.
- **No solid**: the file holds no solid body (sketches, skeletons, surfaces only) and the rebuilt
  history builds none, so there is nothing to compare; counted as correct (never as exact). Older runs
  counted these parts in No reference (a dash).
- **Other**: the check timed out, the rebuild failed, or the file could not be read.
- **Plugin gives history**: the results above are measured on the command script, which is run
  again without what SolidCraft refuses. The plugin writes a design document and has no second
  try; this column is the share of parts whose document, measured once, equals the stored solid
  with no feature lost, so that the plugin hands the user the history (measured since it has a
  number; a dash before).

Runs 1 to 6 used 4979 parts; from run 7 on, 2231 parts from public GitHub projects were added.

Assemblies (`.iam`) are counted on their own, never added to the parts. An assembly has no
stored solid of its own: each placed body is compared with its part's stored solid moved by the
composed placement (docs/inventor/MAPPING.md "Checking an assembly").

- **Exact**: every occurrence of the file is placed and every body is where its part and
  placement put it.
- **Incomplete**: what is placed is right, but occurrences are left out (file not found, no solid
  that can be carried over, ...) or placements not compared.
- **Differs**: a body is elsewhere, missing or extra, or SolidCraft did not open the design.
- **No reference**: nothing could be compared (nothing placed, or no part measured).
- **Bodies measured**: placed bodies SolidCraft measured in the design; the others are checked
  from the document's placements only (their parts are slow to measure).
- **Constraints**: read from the file, written as SolidCraft constraints, refused by SolidCraft,
  and not imported (refused counted apart).
- **Plugin exact**: the same check on the design the plugin would give (only the files below the
  opened assembly's folder); a dash when it was not measured.

Runs 1 to 41 measured parts only.

## Fusion designs (.f3d, .f3z)

A run measures the solids the importer reads from each design, as SolidCraft reads them, then each file written as a design on the command line and opened, and, when the run has that stage, what the plugin gives for each file. Latest: run 6, 5 December 2026, 2383 designs in 691 files.

| Result | Designs | Share |
|---|---:|---:|
| **Solids** | 2155 | 90.4 % |
| Incomplete | 37 | 1.6 % |
| No reference | 80 | 3.4 % |
| No solid | 97 | 4.1 % |
| Timeout | 13 | 0.5 % |
| Error | 1 | <0.1 % |

52942 solid bodies carried over and read by SolidCraft as written.

| Run | Date | Designs | Solids | Incomplete | No reference | No solid | Timeout | Error |
|---:|---|---:|---:|---:|---:|---:|---:|---:|
| 6 | 2026-12-05 | 2383 | **90.4 %** | 1.6 % | 3.4 % | 4.1 % | 0.5 % | <0.1 % |
| 5 | 2026-12-04 | 2383 | **90.4 %** | 1.6 % | 3.3 % | 4.1 % | 0.6 % | <0.1 % |
| 4 | 2026-12-03 | 2383 | **89.8 %** | 1.6 % | 4.4 % | 4.1 % | 0.0 % | <0.1 % |
| 3 | 2026-12-03 | 2383 | **89.8 %** | 1.6 % | 4.4 % | 4.1 % | 0.0 % | <0.1 % |
| 2 | 2026-12-02 | 2383 | **89.8 %** | 1.6 % | 4.4 % | 4.1 % | 0.1 % | <0.1 % |
| 1 | 2026-12-02 | 2383 | **89.6 %** | 1.9 % | 4.4 % | 3.9 % | 0.1 % | <0.1 % |

### Opened as designs

Each file written as one design (a `.f3z` with its member designs) and opened in SolidCraft: 43,366 solid bodies in 68,688 places, 35,081 of 39,839 occurrences placed in run 6.

| Run | Date | Files | Exact | Incomplete | Differs | No reference | No solid | Timeout | Error |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 6 | 2026-12-05 | 691 | **76.0 %** | 19.8 % | 0.0 % | 1.2 % | 1.0 % | 1.9 % | 0.1 % |
| 5 | 2026-12-04 | 691 | **76.0 %** | 19.1 % | 0.0 % | 1.0 % | 1.0 % | 2.7 % | 0.1 % |
| 4 | 2026-12-03 | 691 | **74.7 %** | 22.1 % | 0.0 % | 1.7 % | 1.0 % | 0.1 % | 0.3 % |
| 3 | 2026-12-03 | 691 | **74.7 %** | 21.4 % | 1.2 % | 1.2 % | 1.0 % | 0.4 % | 0.1 % |

- **Exact**: every body and occurrence of the file is in the design, each body where its chain of occurrences has it (volume, area and centre of mass of its stored solid).
- **Incomplete**: what is placed is right; bodies or occurrences are left out, each named.
- **Differs**: a body is not where the file has it, or SolidCraft did not open the design.

### Through the plugin

Each file imported by the installed plugin and its bodies compared with those the command line places, counted apart from the files opened as designs: 520 of 691 files exact in run 6, 120 incomplete, 7 no reference, 7 no solid, 1 refused, 36 timeout.

| Run | Date | Files | Exact | Incomplete | Unchecked | Differs | No reference | No solid | Refused | Timeout | Error |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 6 | 2026-12-05 | 691 | **75.3 %** | 17.4 % | 0.0 % | 0.0 % | 1.0 % | 1.0 % | 0.1 % | 5.2 % | 0.0 % |
| 5 | 2026-12-04 | 691 | **74.4 %** | 19.2 % | 0.0 % | 0.0 % | 1.7 % | 1.0 % | 2.5 % | 1.2 % | 0.0 % |
| 4 | 2026-12-03 | 691 | **73.4 %** | 21.7 % | 0.0 % | 0.0 % | 1.6 % | 1.0 % | 2.3 % | 0.0 % | 0.0 % |
| 3 | 2026-12-03 | – | – | – | – | – | – | – | – | – | – |
| 2 | 2026-12-02 | – | – | – | – | – | – | – | – | – | – |
| 1 | 2026-12-02 | – | – | – | – | – | – | – | – | – | – |

- **Exact**: every body the command line places is in the plugin's design, nothing else, nothing left out.
- **Incomplete**: what is in the design is right; bodies are left out, each named.
- **Unchecked**: as exact or incomplete, but SolidCraft confirmed no body inside the plugin; the import report says so first.
- **Differs**: a body that is not the command line's, or one missing that the report does not name.
- **Refused**: the import ended with a message and no design.

- **Fusion run 6** (`460cacb`): The plugin sets itself no limit: no file refused for its size, no body left out for its work
- **Fusion run 5** (`d2af020`): SolidCraft 0.54.1 (design document solidcraft/77). Timeouts measured again with 2 jobs. PrintNC-V3.0.f3d through the plugin is listed REFUSED but was killed at the run's memory cap (one SolidCraft process over 9.5 GB)
- **Fusion run 4** (`ea584cb`): Through the plugin on every file: no file differs. The report counts the bodies SolidCraft shows, a torus sliver at the axis point is written as itself, thread surfaces cost less fuel, a design whose streams do not fit is refused by the plugin (EnderWire's ERROR is the run's memory cap: alone it is DESIGN INCOMPLETE)
- **Fusion run 3** (`4337918`): each file written as one design and opened; an occurrence the timeline removed is no loss
- **Fusion run 2** (`cbd073d`): a design's bodies are chosen for each component, and only those the design lists
- **Fusion run 1** (`2201daf`): the first run: each design's solids, read by the shared reader, as SolidCraft reads them

- **Solids**: every solid body of the design is carried over, and SolidCraft reads each as it was written (closed, the same number of bodies, no face left out or turned over).
- **Incomplete**: what is carried over is read as written; solid bodies are left out.
- **No reference**: SolidCraft does not read a solid as written, or it cannot be read at all.
- **No solid**: the design holds no solid body (sketches, surfaces, or only other designs).
