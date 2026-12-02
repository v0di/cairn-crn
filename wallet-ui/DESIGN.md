# Cairn wallet design

Cairn uses a flat, paper-and-ink visual system. The light theme pairs a warm canvas with a blue available-balance surface. The dark theme uses layered graphite and a lighter blue accent. The mountain is the official project mark. The Windows and Android apps use Inter with an unslashed zero. Dense numeric rows use tabular spacing. The iOS app uses system typography with monospaced digits. The shared Phosphor Fill font supplies action and navigation icons.

| Role | Light | Dark |
| --- | --- | --- |
| Canvas | #F5F4EF | #131E27 |
| Surface | #FFFEFA | #1B2A34 |
| Balance surface | #DCEBEE | #243D4B |
| Primary action | #174F66 | #A4D9EA |

Use an 8-unit base spacing rhythm, with 14–24 units inside cards and 8–12 units for corner radii. Primary actions use a filled background. Secondary and quiet actions keep a readable label and visible interaction feedback. Solid dots and descriptive text communicate success, ongoing warnings, and errors. Recent activity and the full history identify transactions by ID. The full ID and receiving addresses remain selectable or copyable.

Desktop navigation keeps operator controls in a sidebar. The account overview places available funds first, alongside payment actions and connection details when width allows. Narrow layouts stack these areas. The mobile bottom bar stays reachable on the primary screens. The mobile client can pair with a running node, and desktop manages nodes and mining. The iOS Rust bridge supports one encrypted wallet per network and restores from a compatible encrypted backup.

Locking clears private values before the backdrop is drawn. On desktop, a locked wallet opens directly to the centered password prompt over the blurred interface. Dismissing the prompt from a private page opens Network. Wallet management opens from the desktop header. On narrow desktop windows, the mining controls appear above the node and session details. Button, toolbar, navigation, and row hover states use a visible fill change. Keyboard focus remains visible. Context switches discard drafts and pending reviews. Offline balances display the cached snapshot's timestamp where available. Payment reviews show amount, fee, and total debit in exact atomic units. The result identifies an uncertain submission and offers a status check for that transaction.

The Windows visual fixture uses the same renderer as the wallet. The Android preview variant uses a separate application identifier with synthetic data. Production packages exclude the test fixtures. Use disposable profile folders for any runtime workflow validation and redact invitations, authentication data, and wallet files from evidence.
