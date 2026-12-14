# Test-only Cast PKI

Generated for these tests with OpenSSL; trusted nowhere else. `root.der` signs
`ica.der`, which signs `device.der` (key `device.key.der`). `other_ica.der` and
`other_device.der` chain to a root no test trusts. All are valid 2029 to 2049;
the receiver's TLS certificate (`../receiver.der`) is valid 2030-01-01 to
2030-01-03, so tests verify at 2030-01-02.
