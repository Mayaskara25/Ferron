# Dynamic Island and top bar AI button

**Intent:** settle where Ferron AI lives on the desktop before building its conversation UI.

**Behaviour**
- Ferron AI settings has a Dynamic Island switch, off by default. It applies live.
- Off: an AI orb button sits left of the clock, beside the status icons. It highlights on hover; clicking does nothing yet.
- On: the button is gone and a blank black island (about 120 px wide) is centred in the top bar on every monitor. It is attached to the top edge of the screen; only its bottom corners are rounded.
- App menus that would reach the island are hidden. If status icons reach it, the island hides on that screen.

**Constraints:** only on Ferron OS (`ID=ferron` or `ferron-os`), or in builds with the `ai-preview` feature. This Fedora machine uses `ai-preview` builds of both Settings and the shell for testing.

**Conversation (second step)**
- A Ctrl+Alt tap, or a click on the island or the button, opens the island with a spring animation.
- An animated listening blob sits on the left, the text input on the right, answers below.
- Enter sends to `ferron-ai serve`. Keyboard focus returns to the previous window while it works, so "this window" stays correct. If focus moved to another window, the island closes by itself; otherwise it takes the keyboard back for a follow-up.
- Escape or Ctrl+Alt closes it.

**Non-goals:** microphone and voice input.

**Approaches**
- *Draw both in the existing bar (chosen):* reuses layout, hover and live settings reload.
- *Separate overlay surface for the island:* useful once it expands, unnecessary for an empty pill.
- *Top bar extension:* extensions are optional, user-removable and cannot be centred.

**Builder's calls:** the preference is its own file, so saving model settings cannot overwrite it.
