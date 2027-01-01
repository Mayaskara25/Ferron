# Dynamic Island and top bar AI button

**Intent:** settle where Ferron AI lives on the desktop before building its conversation UI.

**Behaviour**
- Ferron AI settings has a Dynamic Island switch, off by default. It applies live.
- Off: an AI orb button sits left of the clock, beside the status icons. It highlights on hover; clicking does nothing yet.
- On: the button is gone and a blank black island (about 120 px wide) is centred in the top bar on every monitor. It is attached to the top edge of the screen; only its bottom corners are rounded.
- App menus that would reach the island are hidden. If status icons reach it, the island hides on that screen.

**Constraints:** only on Ferron OS (`ID=ferron` or `ferron-os`), or in builds with the `ai-preview` feature. This Fedora machine uses `ai-preview` builds of both Settings and the shell for testing.

**Conversation (second step)**
- A Super+Alt tap, or a click on the island or the button, opens the island with a spring animation.
- An animated listening blob sits on the left, the text input on the right, answers below.
- Enter sends to `ferron-ai serve`. The island keeps the keyboard the whole time. "This window" means the active window of the focused workspace.
- Escape or Super+Alt closes it.

**Voice (third step)**
- Microphone and volume buttons sit at the right of the input, volume last.
- With the microphone on, the island listens, sends each sentence after a pause, and listens again after the answer. It never listens while it speaks.
- With the volume on, answers are read aloud. Muted answers start no speech model.
- Speech programs run only while the island is open. The microphone is off after login; the volume setting is kept.
- Settings has Speech to text and Text to speech cards with local models, downloads and a custom API.

**Non-goals:** wake word, listening while the island is closed.

**Approaches**
- *Draw both in the existing bar (chosen):* reuses layout, hover and live settings reload.
- *Separate overlay surface for the island:* useful once it expands, unnecessary for an empty pill.
- *Top bar extension:* extensions are optional, user-removable and cannot be centred.

**Builder's calls:** the preference is its own file, so saving model settings cannot overwrite it.
