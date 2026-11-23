# CAIRN wallet design

The desktop overview keeps the available balance, funds breakdown, and payment actions together. Activity follows directly beneath them. The header displays the selected network and its connection state as read-only information. The solid dot shows connection health. Chain selection, detailed node information, and operator controls are grouped in Network. The mobile bottom bar keeps payments and wallet navigation within reach.

The flat palette uses lilac-tinted surfaces and mint controls with restrained contrast between layers. Dark mode uses plum charcoal and the same cool accent family. Square borders, consistent insets, and size establish hierarchy. Desktop connection text has no network-specific color. Transient system messages use a small solid dot and a fixed layer at the bottom of the window.

Wallet history uses the transaction ID as its identifier. Desktop tables show a shortened ID and transaction details show the full copyable value. Activity search uses the ID. The list and detail views omit sender and counterparty addresses. The node still validates the public inputs and outputs of each transaction.

Inter 4.1 supplies the reading typeface and unslashed figures. Android enables its OpenType tabular figures. Desktop aligns comparison values at their trailing edge and measures the balance before picking its font size. Identifiers use monospace. The mountain logo comes from the project mark at `branding/mountain.svg`. Both clients use the same Phosphor Fill vector font for navigation, activity, and actions. Each renderer centers the visible glyph in its control slot and rasterizes it at display density. Send uses Arrow Fat Line Up, Receive uses Arrow Fat Line Down, and mined rewards use Cube. The window and launcher icon use the official mountain, with Windows assets generated directly from the curves at ten sizes.

The desktop lock, unlock, and wallet switch controls open a centered dialog without changing the current page. Locking removes private data from the underlying page immediately. The current wallet picker row keeps an unlocked session. Pairing shows a single cached, expiring QR code in a dialog. Transaction details also open over the current view, preserving the activity selection and scroll position.

Credential forms and backup dialogs share the same canvas, text, borders, and focus color. The eye control is part of the field, and the password starts masked. Back and Cancel clear the dialog's entry. Windows uses the official mountain in the title bar, taskbar, and executable icon. Android reuses the same mountain and colors in its adaptive launcher icon.

Visual fixtures cover a long wallet title, an eight-decimal balance with immature rewards, pending activity, a full recipient address, and focused dialogs. They are a build-time option and have no wallet access.
