# CAIRN wallet design

The overview keeps the available balance and payment actions together. A separate node summary answers whether the numbers are current. The history table follows beneath both. The desktop rail anchors account navigation and the mobile bottom bar leaves the balance in the first viewport.

The palette uses a cool canvas, ink surfaces, and mineral teal. The balance is the only gradient panel. Its light treatment uses pale mineral and stone colors, and its dark treatment uses ink and slate. A fine contour stays at the trailing edge. Borders and spacing define the remaining surface hierarchy. Status labels use a filled dot before the text. Green means positive, yellow means attention, and red indicates a failure. Neutral states use a labeled gray indicator.

Inter 4.1 supplies the reading typeface and unslashed figures. Android enables its OpenType tabular figures. Desktop aligns comparison values at their trailing edge and measures the balance before picking its font size. Identifiers use monospace. The mountain logo comes from the independent project mark at `branding/mountain.svg` with its shape and colors intact. The interface icons use an original 24-unit outline grid covered by the repository's MIT license.

The lock screen uses the Cairn brand, wallet name, network, and credential form on one centerline. It covers wallet data immediately when a session closes and opens the wallet as soon as authentication succeeds.

Credential forms and backup dialogs share the same canvas, text, borders, and focus color. The eye control is part of the field, and the password starts masked. Back and Cancel clear the dialog's entry. Windows uses the official mountain in the title bar, taskbar, and executable icon. Android reuses the same mountain and colors in its adaptive launcher icon.

Visual fixtures cover a long wallet title, an eight-decimal balance, pending activity, a lagging test node, a full recipient address, and the locked screen. They are a build-time option and have no wallet access.
