# Dynamic Island and top bar AI button

**Intent:** settle where Ferron AI lives on the desktop before building its conversation UI.

**Behaviour**
- Ferron AI settings has a Dynamic Island switch, off by default. It applies live.
- Off: an AI orb button sits left of the clock, beside the status icons. It highlights on hover; clicking does nothing yet.
- On: the button is gone and a blank black pill (about 120 px wide) is centred in the top bar on every monitor.
- App menus that would reach the island are hidden. If status icons reach it, the island hides on that screen.

**Constraints:** only on Ferron OS (`ID=ferron` or `ferron-os`), or in builds with the `ai-preview` feature. This Fedora machine uses `ai-preview` builds of both Settings and the shell for testing.

**Non-goals:** island content, animation, click actions, voice, conversation UI.

**Approaches**
- *Draw both in the existing bar (chosen):* reuses layout, hover and live settings reload.
- *Separate overlay surface for the island:* useful once it expands, unnecessary for an empty pill.
- *Top bar extension:* extensions are optional, user-removable and cannot be centred.

**Builder's calls:** the preference is its own file, so saving model settings cannot overwrite it.
