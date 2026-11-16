# Sharing Cairn safely

A normal build does not automatically connect to this computer. Network endpoints and certificates are generated for each operator. There is no built-in connection to the author or this wallet.

Share the allowlisted source archive or ordinary generic builds. Do not share the whole working directory: var, local node data, RPC tokens, gateway sessions, TLS keys, encrypted wallet backups, passwords and LocalAppData profiles are operational/private data. The source packager excludes these paths and rejects private-file extensions.

The personalized local-wifi debug APK is specific to this computer. It includes the public development CA and exact allowed local host address so Android can validate the local gateway. These are not wallet signing keys or pairing/session tokens, but they disclose the configured local endpoint. Keep that APK private; do not publish it as a generic store build.

The Wi-Fi endpoint uses an RFC1918 private address. It is not a public Internet address. Devices on the permitted local subnet can reach the encrypted gateway; wallet queries and transaction relay still require enrollment/session authentication. Wallet keys remain on the signing device. Never share a live enrollment QR/code.

A public P2P node normally reveals its connection address to peers it communicates with. Building the software alone grants no access to another operator. Public operation is separate from the local Wi-Fi wallet setup and remains externally gated.

Generate portable source with the reviewed tools/release.mjs or apps/mobile/tools/package-source.mjs. Generic mobile builds omit the private CA and host configuration unless a local debug property is explicitly supplied. Machine-specific addresses remain in runtime configuration and evidence, which are outside the source release allowlist.

Public P2P address gossip filters private/manual LAN peers by default; manually configuring a private peer authorises dialing it, not disclosure to public peers. The explicit allow-local mode permits private-LAN discovery for isolated testing. Public connections still reveal their source address and are not an anonymity service.

M14 release privacy gates: tools/privacy.mjs checks allowlisted source and optional private machine context; tools/artifact-privacy.mjs scans portable folders in bounded UTF8/UTF16 windows; tools/artifact-privacy.ps1 scans bounded APK/AAB ZIP entries without extraction. Exact published upstream public runtime trust roots are classified separately from unknown/personal certificates; private-key and private-runtime-file findings remain failures. Only locations/categories are reported. These are limited author-written detectors, not proof of no secrets. Generic candidates remain separate from local personalised builds.

Release privacy scope: operational setup chronology was moved to excluded private evidence, and public status/continuation files contain only delivery/validation context. This gate checks the current allowlisted tree and prepared generic artifacts. It does not retroactively clear older archives or Git history; review those separately before sharing. No repository history was rewritten.
