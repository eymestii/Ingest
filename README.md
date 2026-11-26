# Ingest

Servicio de ingesta SRT que recibe MPEG-TS y lo publica como **HLS / LL-HLS** sin transcodificar.

El pipeline es:

```
SRT caller -> ingest-srt -> TS passthrough -> HLS/LL-HLS (HTTP) -> reproductor
```

No hay re-encoding: el TS que llega del capturador se segmenta y se sirve tal cual (H.264 + AAC).

## Build

```sh
cargo build --release
```

El binario queda en `target/release/ingest-srt`.

## Run

Ejemplo mínimo para recibir SRT y servir HLS:

```sh
INGEST_LISTEN=0.0.0.0:9010 \
INGEST_LATENCY_MS=300 \
INGEST_SINK=file \
INGEST_FILE=/recordings/ingest.ts \
INGEST_HLS=1 \
INGEST_HLS_BIND=0.0.0.0:3333 \
INGEST_HLS_SEGMENTS=5 \
INGEST_HLS_SEGMENT_MS=2000 \
INGEST_HLS_PART_MS=500 \
./target/release/ingest-srt
```

## Variables de entorno

| Variable | Default | Descripción |
|---|---|---|
| `INGEST_LISTEN` | `0.0.0.0:9000` | Dirección UDP/SRT donde escucha |
| `INGEST_LATENCY_MS` | `200` | Latencia SRT en ms |
| `INGEST_PASSPHRASE` | — | Passphrase SRT (opcional) |
| `INGEST_SINK` | `null` | `null` descarta; `file` escribe el TS |
| `INGEST_FILE` | `/tmp/ingest.ts` | Prefijo del archivo TS (se añade `.id`) |
| `INGEST_BUF_SIZE` | `1048576` | Buffer de lectura por conexión |
| `INGEST_CPU` | — | Core al que fijar el hilo worker |
| `INGEST_HLS` | `false` | Activa el servidor HLS/LL-HLS |
| `INGEST_HLS_BIND` | `0.0.0.0:3333` | Bind HTTP del servidor HLS |
| `INGEST_HLS_SEGMENTS` | `5` | Segmentos conservados en la ventana |
| `INGEST_HLS_SEGMENT_MS` | `2000` | Duración objetivo del segmento |
| `INGEST_HLS_PART_MS` | `500` | Duración objetivo del part LL-HLS |

## Endpoints HTTP

- `GET /health` → `ok`
- `GET /app/<stream>/llhls.m3u8` (o `index.m3u8`) → playlist LL-HLS
- `GET /app/<stream>/seg<N>.ts` → segmento completo
- `GET /app/<stream>/part<N>.<M>.ts` → parte parcial

Soporta recarga bloqueante (`_HLS_msn`, `_HLS_part`), `EXT-X-PART`, `EXT-X-PRELOAD-HINT`, `EXT-X-SKIP` y `EXT-X-SERVER-CONTROL`.

El `streamid` SRT se usa para enrutar: `default/app/live` se publica en `/app/live/`.

## Despliegue

El binario enlaza dinámicamente con `libsrt.so.1.5` y `libcrypto.so.4`. En un contenedor hay que copiar ambas librerías y definir:

```sh
ENV LD_LIBRARY_PATH=/opt/srt-ingest/lib
```

Para ingesta en vivo conviene:

- buffers UDP del kernel grandes (`net.core.rmem_max`, `net.core.rmem_default`),
- `network_mode: host` para evitar `docker-proxy` y pérdida de datagramas,
- publicar el HTTP solo detrás de un reverse proxy (por ejemplo Caddy con `flush_interval -1`).
