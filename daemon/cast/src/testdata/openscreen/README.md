# Real Cast device credentials

Certificate chains and signatures from real Cast devices, used to check that the
device authentication accepts what certified receivers present.

Source: Open Screen, https://chromium.googlesource.com/openscreen at revision
`578a644ef817a38124a1423177ee934ec03d9e4a`, under
`test/data/cast/common/certificate/`. Each PEM chain is split into one DER file
per certificate, leaf first (`-0`):

| Files | From |
|---|---|
| `gen1-*.der` | `certificates/chromecast_gen1.pem` (Eureka root, SHA-1) |
| `gen2-*.der` | `certificates/chromecast_gen2.pem` (Cast root, intermediate expired 2025-03-09) |
| `audio-*.der` | `certificates/chromecast_audio.pem` (audio-only policy) |
| `vizio-*.der` | `certificates/vizio.pem` (SHA-256) |
| `unchained-0.der` | `certificates/unchained.pem` |
| `gen1-message.bin`, `gen1-signature-sha1.bin`, `gen1-signature-sha256.bin` | `signeddata/2ZZBG9_FA8FCA3EF91A.pem`, signed by `gen1-0.der`'s key |

Copyright The Chromium Authors, under the BSD-style license in `LICENSE`, copied
from the same revision.
