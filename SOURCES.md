# Protocol and dependency sources

- FIPS 204 specifies ML-DSA signatures used for transactions and node identity. Verification is covered by NIST ACVP vectors in `tests/vectors`. [FIPS 204](https://csrc.nist.gov/pubs/fips/204/final)
- FIPS 203 specifies ML-KEM, used by Cairn’s TLS adapter in the ML-KEM-1024 parameter set. NIST lists a potential erratum alongside the standard. The ACVP conformance tests run against the pinned implementation. [FIPS 203](https://csrc.nist.gov/pubs/fips/203/final)
- FIPS 205 specifies SLH-DSA. Cairn uses the SHAKE-256s parameter set for offline release manifests. [FIPS 205](https://csrc.nist.gov/pubs/fips/205/final)
- RFC 10024 specifies the SecP384r1MLKEM1024 TLS group and share layout. Cairn verifies the negotiated group and uses a separate ML-DSA proof bound to the TLS exporter. [RFC 10024](https://www.rfc-editor.org/rfc/rfc10024.html) · [RFC 8446](https://www.rfc-editor.org/rfc/rfc8446.html)
- RFC 9106 describes Argon2. Cairn uses Argon2d for public mining inputs and Argon2id for wallet password protection. The suites check published test vectors. The mining configuration uses public inputs. [RFC 9106](https://www.rfc-editor.org/rfc/rfc9106.html)
- FIPS 202 specifies the SHA-3 functions used by the ledger and commitments. RFC 8452 describes AES-GCM-SIV used for encrypted wallet files. [FIPS 202](https://csrc.nist.gov/pubs/fips/202/final) · [RFC 8452](https://www.rfc-editor.org/rfc/rfc8452.html)

Primary specifications were checked during the December 2026 release pass. The pinned Cargo lockfiles and generated software inventories record exact dependency versions and licences. The validation report records the dates and scope of advisory queries.
