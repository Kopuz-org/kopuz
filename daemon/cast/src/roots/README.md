# Cast device trust anchors

The two roots every certified Google Cast device chains to, as Chrome and Open
Screen trust them. Kopuz refuses to cast to a receiver whose device certificate
does not chain to one of them.

| File | Subject | Expires | SHA-256 |
|---|---|---|---|
| `cast_root_ca.der` | CN=Cast Root CA, OU=Cast, O=Google Inc | 2034-03-28 | `809af14700b3fe2611ad597eb1584d6354313b64ccdb3390f097fa3e5826d6ca` |
| `eureka_root_ca.der` | CN=Eureka Root CA, OU=Google TV, O=Google Inc | 2032-12-12 | `caf6d1e37b532203e01a76bf07187bb731ccd38801565ab2211a2c0ab7f3bc46` |

Source: Open Screen, https://chromium.googlesource.com/openscreen at revision
`578a644ef817a38124a1423177ee934ec03d9e4a`, files
`cast/common/certificate/cast_root_ca_cert_der-inc.h` (`kCastRootCaDer`) and
`cast/common/certificate/eureka_root_ca_der-inc.h` (`kEurekaRootCaDer`). The
bytes of each C array are written out unchanged as DER.

Copyright The Chromium Authors, under the BSD-style license in `LICENSE`, copied
from the same revision.
