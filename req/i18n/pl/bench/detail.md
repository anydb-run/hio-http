### Linux x86_64

#### Linux x86_64 · 4 rdzenie

Reaktor zdarzeń: io_uring. Jednostka czasu: nanosekundy (ns); współczynnik przyspieszenia = medianowy czas wykonania konkurencji / medianowy czas wykonania hio.

| Scenariusz | najszybsza implementacja hio | medianowy czas wykonania hio | najlepszy konkurent | medianowy czas wykonania konkurencji | współczynnik przyspieszenia |
| --- | --- | ---: | --- | ---: | ---: |
| req/http_body_64k | hio-req | 123,404.5 | hyper-mt | 90,155.7 | 0.7 |
| req/http_concurrent_16 | hio-req | 19,669.4 | hyper-mt | 13,300.8 | 0.7 |
| req/http_keepalive | hio-req | 67,682.6 | hyper-mt | 62,306.9 | 0.9 |
| req/https_keepalive | hio-req | 89,090.3 | hyper-mt | 71,408.4 | 0.8 |

#### Linux x86_64 · 8 rdzeni

Reaktor zdarzeń: io_uring. Jednostka czasu: nanosekundy (ns); współczynnik przyspieszenia = medianowy czas wykonania konkurencji / medianowy czas wykonania hio.

| Scenariusz | najszybsza implementacja hio | medianowy czas wykonania hio | najlepszy konkurent | medianowy czas wykonania konkurencji | współczynnik przyspieszenia |
| --- | --- | ---: | --- | ---: | ---: |
| req/http_body_64k | hio-req | 108,134.8 | hyper-mt | 71,360.5 | 0.7 |
| req/http_concurrent_16 | hio-req | 12,303.6 | hyper-mt | 6,637 | 0.5 |
| req/http_keepalive | hio-req | 49,426.2 | hyper-mt | 43,977.9 | 0.9 |
| req/https_keepalive | hio-req | 63,664.5 | hyper-mt | 51,612.3 | 0.8 |

#### Linux x86_64 · 8 rdzeni

Reaktor zdarzeń: io_uring. Jednostka czasu: nanosekundy (ns); współczynnik przyspieszenia = medianowy czas wykonania konkurencji / medianowy czas wykonania hio.

| Scenariusz | najszybsza implementacja hio | medianowy czas wykonania hio | najlepszy konkurent | medianowy czas wykonania konkurencji | współczynnik przyspieszenia |
| --- | --- | ---: | --- | ---: | ---: |
| req/http_body_64k | hio-req | 1,341,151 | hyper-ct | 823,209.2 | 0.6 |
| req/http_concurrent_16 | hio-req | 2,360,158 | hyper-mt | 56,306 | 0 |
| req/http_keepalive | hio-req | 697,905.6 | hyper-mt | 899,603 | 1.3 |
| req/https_keepalive | hio-req | 769,466.3 | hyper-ct | 672,170.9 | 0.9 |

#### Linux x86_64 · 4 rdzenie

Reaktor zdarzeń: io_uring. Jednostka czasu: nanosekundy (ns); współczynnik przyspieszenia = medianowy czas wykonania konkurencji / medianowy czas wykonania hio.

| Scenariusz | najszybsza implementacja hio | medianowy czas wykonania hio | najlepszy konkurent | medianowy czas wykonania konkurencji | współczynnik przyspieszenia |
| --- | --- | ---: | --- | ---: | ---: |
| req/http_body_64k | hio-req | 176,664 | hyper-mt | 100,149.2 | 0.6 |
| req/http_concurrent_16 | hio-req | 11,834.9 | hyper-mt | 8,622.1 | 0.7 |
| req/http_keepalive | hio-req | 52,927.9 | hyper-ct | 35,006.8 | 0.7 |
| req/https_keepalive | hio-req | 57,342.7 | hyper-mt | 40,266.2 | 0.7 |

#### Linux x86_64 · 8 rdzeni

Reaktor zdarzeń: io_uring. Jednostka czasu: nanosekundy (ns); współczynnik przyspieszenia = medianowy czas wykonania konkurencji / medianowy czas wykonania hio.

| Scenariusz | najszybsza implementacja hio | medianowy czas wykonania hio | najlepszy konkurent | medianowy czas wykonania konkurencji | współczynnik przyspieszenia |
| --- | --- | ---: | --- | ---: | ---: |
| req/http_body_64k | hio-req | 85,946.3 | hyper-mt | 74,748.7 | 0.9 |
| req/http_concurrent_16 | hio-req | 13,901.3 | hyper-mt | 8,171.6 | 0.6 |
| req/http_keepalive | hio-req | 54,837.8 | hyper-mt | 51,491.2 | 0.9 |
| req/https_keepalive | hio-req | 67,190.5 | hyper-ct | 58,952.3 | 0.9 |

### Linux aarch64

#### Linux aarch64 · 6 rdzeni

Reaktor zdarzeń: io_uring. Jednostka czasu: nanosekundy (ns); współczynnik przyspieszenia = medianowy czas wykonania konkurencji / medianowy czas wykonania hio.

| Scenariusz | najszybsza implementacja hio | medianowy czas wykonania hio | najlepszy konkurent | medianowy czas wykonania konkurencji | współczynnik przyspieszenia |
| --- | --- | ---: | --- | ---: | ---: |
| req/http_body_64k | hio-req | 551,643.1 | hyper-ct | 443,968.5 | 0.8 |
| req/http_concurrent_16 | hio-req | 41,843.9 | hyper-mt | 47,913.7 | 1.1 |
| req/http_keepalive | hio-req | 286,496.8 | hyper-mt | 256,848.6 | 0.9 |
| req/https_keepalive | hio-req | 583,183.5 | hyper-ct | 270,600.9 | 0.5 |

#### Linux aarch64 · 1 rdzeń

Reaktor zdarzeń: epoll. Jednostka czasu: nanosekundy (ns); współczynnik przyspieszenia = medianowy czas wykonania konkurencji / medianowy czas wykonania hio.

| Scenariusz | najszybsza implementacja hio | medianowy czas wykonania hio | najlepszy konkurent | medianowy czas wykonania konkurencji | współczynnik przyspieszenia |
| --- | --- | ---: | --- | ---: | ---: |
| req/http_body_64k | hio-req | 477,815.1 | hyper-mt | 373,430.7 | 0.8 |
| req/http_concurrent_16 | hio-req | 244,306 | hyper-mt | 207,510.6 | 0.8 |
| req/http_keepalive | hio-req | 245,203.4 | hyper-mt | 174,178.6 | 0.7 |
| req/https_keepalive | hio-req | 317,781 | hyper-mt | 206,444.9 | 0.6 |

### macOS aarch64

#### macOS aarch64 · 12 rdzeni

Reaktor zdarzeń: kqueue. Jednostka czasu: nanosekundy (ns); współczynnik przyspieszenia = medianowy czas wykonania konkurencji / medianowy czas wykonania hio.

| Scenariusz | najszybsza implementacja hio | medianowy czas wykonania hio | najlepszy konkurent | medianowy czas wykonania konkurencji | współczynnik przyspieszenia |
| --- | --- | ---: | --- | ---: | ---: |
| req/http_body_64k | hio-req | 47,726.4 | hyper-mt | 39,549.5 | 0.8 |
| req/http_concurrent_16 | hio-req | 12,389.5 | hyper-ct | 10,826 | 0.9 |
| req/http_keepalive | hio-req | 25,139.2 | hyper-ct | 25,250.1 | 1 |
| req/https_keepalive | hio-req | 26,190 | hyper-ct | 24,744.9 | 0.9 |

#### macOS aarch64 · 12 rdzeni

Reaktor zdarzeń: kqueue. Jednostka czasu: nanosekundy (ns); współczynnik przyspieszenia = medianowy czas wykonania konkurencji / medianowy czas wykonania hio.

| Scenariusz | najszybsza implementacja hio | medianowy czas wykonania hio | najlepszy konkurent | medianowy czas wykonania konkurencji | współczynnik przyspieszenia |
| --- | --- | ---: | --- | ---: | ---: |
| req/http_body_64k | hio-req | 42,453.6 | hyper-mt | 40,871.6 | 1 |
| req/http_concurrent_16 | hio-req | 11,579.1 | hyper-ct | 11,473.1 | 1 |
| req/http_keepalive | hio-req | 24,863.2 | hyper-mt | 25,691.2 | 1 |
| req/https_keepalive | hio-req | 26,097.5 | hyper-ct | 26,682.1 | 1 |

### Windows x86_64

#### Windows x86_64 · 8 rdzeni

Reaktor zdarzeń: iocp. Jednostka czasu: nanosekundy (ns); współczynnik przyspieszenia = medianowy czas wykonania konkurencji / medianowy czas wykonania hio.

| Scenariusz | najszybsza implementacja hio | medianowy czas wykonania hio | najlepszy konkurent | medianowy czas wykonania konkurencji | współczynnik przyspieszenia |
| --- | --- | ---: | --- | ---: | ---: |
| req/http_body_64k | hio-req | 119,614.7 | hyper-mt | 93,915.9 | 0.8 |
| req/http_concurrent_16 | hio-req | 46,410.4 | hyper-mt | 25,334 | 0.5 |
| req/http_keepalive | hio-req | 55,916.9 | hyper-mt | 48,445.6 | 0.9 |
| req/https_keepalive | hio-req | 63,194.2 | hyper-ct | 59,189.4 | 0.9 |

### Windows aarch64

#### Windows aarch64 · 8 rdzeni

Reaktor zdarzeń: iocp. Jednostka czasu: nanosekundy (ns); współczynnik przyspieszenia = medianowy czas wykonania konkurencji / medianowy czas wykonania hio.

| Scenariusz | najszybsza implementacja hio | medianowy czas wykonania hio | najlepszy konkurent | medianowy czas wykonania konkurencji | współczynnik przyspieszenia |
| --- | --- | ---: | --- | ---: | ---: |
| req/http_body_64k | hio-req | 172,110.9 | hyper-mt | 169,244.3 | 1 |
| req/http_concurrent_16 | hio-req | 100,410.6 | hyper-mt | 43,223.9 | 0.4 |
| req/http_keepalive | hio-req | 95,453.5 | hyper-mt | 124,723.9 | 1.3 |
| req/https_keepalive | hio-req | 127,337.2 | hyper-mt | 111,767.3 | 0.9 |
