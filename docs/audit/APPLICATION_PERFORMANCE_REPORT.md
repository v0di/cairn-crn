# Application refresh and rendering

The Android Network status response previously called `renderStatus()` every seven seconds. That route called `setContentView`, which installed a fresh activity shell and recreated the whole page tree. A no-change poll completed the same path. Home rebuilt on a wallet read or a change to the chain status. The application restored scroll coordinates after rebuilding, which still required layout and could interrupt interaction. This is a confirmed reconstruction path. A physical-device frame trace is required to attribute the reported visible blink and its frequency under the owner's conditions.

The background callbacks now update the same header and selected card, balance amounts, freshness, and visible history widgets. Recent activity reuses its rows unless the number of visible entries changes. Identical text avoids `setText`. Explicit navigation and theme changes still assemble their corresponding screens. Background delivery respects activity scope and foreground state. Status requests capture their network context on the UI thread before entering the worker.

Desktop's immediate-mode view uses a stable report scope and the pre-existing serialized background service. The new clickable header reports synchronization without adding a polling worker. iOS publishes a small equality-checked synchronization snapshot on its existing active-session task. Its source requires Apple build verification.

Android's JVM tests cover exact amount display, scope transitions, and status vocabulary. The final APK installed over the prior build on a physical Samsung and passed two cold starts. Device frame-time percentiles across real node updates, energy draw, and a device-specific before-and-after refresh trace remain open.

The final Windows test wallet opened with an isolated application directory and exited normally. Its main window appeared after 574 ms in that scan. The separate DX12 worker started and scanned 524,288 hashes on each of the local Intel UHD 620 and NVIDIA MX110 devices. This is a cold-start smoke check with synthetic work. The elapsed GPU figures include device start and shader setup.

The narrow Windows Network fixture exposed a cached peer count presented as **Connected peers** after the wallet endpoint went offline. The Network view now labels that count **Last known peer count** and only shows **Next block work** while connected. The regular package and separate visual fixture were rebuilt from the correction.

The final Windows fixture shows Overview and Network in both themes at 1,100 × 760, and the corrected offline Network view at 680 × 748. The separate synthetic Audit Preview ran on the physical Samsung and produced six native 1,080 × 2,400 images covering Home, Activity and Network in both themes. The Preview screens exercise the presentation. The regular Android app's cold-start test exercises the installed build. Both kinds of evidence are packaged separately from the applications.

The Windows activity render test measured 100 headless frames for each of 50, 100 and 1,000 history records. The 95th-percentile CPU render times were 0.696, 0.709 and 0.697 ms. Each sample drew 104 shapes at the tested viewport. The measurements cover egui layout and paint-list construction before GPU or display presentation.
