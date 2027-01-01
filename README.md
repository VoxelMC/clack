# Clack

A writing app where every sentence is a card. Lay your thoughts out on a canvas, link them in any order, then **click** them together into paragraphs. Read it back, mark what needs work, and **clack** it all apart again.

## The cycle

1. **Write.** Double-click the canvas and type. Enter starts the next sentence, already linked. Shift+Enter tries the same sentence another way.
2. **Click** (⌘↩ or Ctrl ↩). Linked cards snap into paragraphs, right there on the canvas, and anything in the way moves over.
3. **Review.** Click a sentence to mark it keep, rework or cut. Drag across words to highlight them. If a sentence leads to several others, you see every version of the paragraph: untick the ones you don't want.
4. **Clack** (the same keys). Your ticked versions come back as cards, with the marks still on them. "to fix" takes you through them one by one.

Every paragraph has a bar on top with its ¶ number and its own Click or Clack button, so you can read one while the rest are still cards. ⇧⌘↩ (Ctrl ⇧ ↩) does the same for the paragraph you're in. The bar counts its words, and gives a range when the versions differ. Drag the bar, or the edge of a clicked paragraph, to move all of it. Dragging a card moves only that card.

The round tick on the bar (⌘D) marks a paragraph as done and turns its bar green. Done paragraphs stay clicked together when you go back to **Write**; their own Clack button still opens them. It stays done if you reword it, but not if you add a sentence. The bottom bar counts how many are done, and splits the total word count into happy words (in done paragraphs) and WIP (everything else, loose cards included).

The × in a card's corner removes it and joins up what's on either side. Removed sentences go to the **Shelf**, and so do versions you don't keep. You can put any of them back.

A paragraph has a × of its own, which moves all of it to the Shelf. The … beside it, or a right-click, opens a menu to copy its text, duplicate it, join it onto the paragraph before, recolour it, tidy its cards, clear its marks or unlink its sentences.

Paragraphs read left to right across the canvas, then top to bottom. The ¶ numbers show the order. A card with no links stays out of the text unless you right-click it and choose "Use as its own paragraph". Copied and exported text leaves out sentences marked cut.

Cards and paragraphs share one width, which you set in **Look** in `ch`: how many characters fit on a line. Change it and everything keeps its place next to everything else. Text size is there too, along with a switch to justify paragraphs.

Drag on empty canvas to select several cards, holding Shift to add to what's selected. Drag with the right button to move around, and turn the mouse wheel to zoom in on the pointer. On a trackpad, two fingers move around and a pinch zooms. ⇧ with the wheel moves sideways. ⌘C copies the card or sentence you clicked, or the whole of a clicked paragraph. **Find** (⌘F) lights up every match, in cards and paragraphs alike. ↩ goes to the next one and ⇧↩ to the one before. All the shortcuts are under **Keys**.

### Spelling

Misspelled words get a wavy red line, in cards and in clicked paragraphs. Right-click one for suggestions, or to add it to your dictionary. The word you're typing is left alone until you move on. Choose American, Canadian or British English in **Look**, or turn it off. Clack starts with the one your computer is set to. The dictionaries are part of Clack, so this works offline and nothing you write is sent anywhere.

## Install

Download the file for your computer from the [latest release](https://github.com/VoxelMC/clack/releases/latest).

**Mac:** open `Clack.dmg` and drag Clack to Applications. Opened straight from the disk image, it can't update itself. If the build wasn't signed with an Apple developer certificate, macOS will refuse to open it the first time. Go to System Settings → Privacy & Security and choose **Open Anyway**.

**Windows:** put `Clack-windows.exe` in a folder of your own and run it. If SmartScreen appears, choose More info → Run anyway.

**Linux:** make `Clack-linux` executable (`chmod +x Clack-linux`) and run it.

### Updates

Clack looks for a new version on GitHub when it opens and every few hours after that. It downloads it, checks it, and puts it in place while you write. The new version starts the next time you open Clack, or right away with **Restart now**. **Check for updates** is in the title menu, and on a Mac in the Clack menu too. To turn updates off, untick **Keep Clack up to date** in **Look**. If Clack can't write to the folder it's in, it offers the download instead.

## Your files

Everything you write stays on your computer and saves as you type. Each piece is a JSON file:

- Mac: `~/Library/Application Support/io.github.VoxelMC.Clack/writing`
- Windows: `%APPDATA%\VoxelMC\Clack\data\writing`
- Linux: `~/.local/share/clack/writing`

Deleted pieces move to a `deleted` folder beside it. Words you add to the dictionary are in `words.txt` there too, one on each line.

Clack keeps everything you write by itself. To have a piece as a file of your own, press ⌘S and choose where. You get one `.clck` file with everything in it: cards, links, marks and the Shelf. From then on, changes save to that file by themselves, and ⌘S saves right away without asking. **Open a file…** (⌘O) opens one to work in, and changes go back to it. **Save as…** (⇧⌘S) carries on in a new file and leaves the old one as it was.

If the file is moved, or something else changes it, Clack leaves it alone, tells you, and keeps your work until you choose where to save it.

## If it crashes

Clack saves a text file with the error, where in the code it happened, your system, and your last 30 actions, such as "Click paragraph". It hides anything the error quotes, so your writing stays out of it. Nothing is sent anywhere. **Show crash files** in the title menu opens the folder, `crashes`, which keeps the newest 20.

## Build it yourself

Install [Rust](https://rustup.rs), then run `cargo run --release`. On Linux you also need `libasound2-dev`. `./packaging/mac.sh && ./packaging/sign.sh` makes the Mac disk image, signed with your Developer ID if its certificate is in your keychain.

### Putting out a new version

Raise `version` in `Cargo.toml`, run `cargo check` so `Cargo.lock` follows, and merge that to `main`. Once the builds pass, GitHub makes the release and every copy of Clack picks it up. Merges that leave the number alone release nothing.

### Signing the Mac builds

GitHub signs each Mac build, and has Apple notarize it, once these are in the repository under Settings → Secrets and variables → Actions:

| Secret | What it is |
| --- | --- |
| `MAC_CERT_P12` | Your **Developer ID Application** certificate and its key, exported from Keychain Access as a `.p12`, as base64: `base64 -i cert.p12 \| pbcopy` |
| `MAC_CERT_PASSWORD` | The password you gave that `.p12` |
| `NOTARY_KEY` | All the text of the `.p8` file for a team API key from App Store Connect, under Users and Access → Integrations |
| `NOTARY_KEY_ID` | That key's ID |
| `NOTARY_ISSUER_ID` | The issuer ID shown above the list of keys |

Without them, builds still work but macOS warns about them.

`cargo test` runs everything, including tests that drive the real interface. Set `CLACK_SHOTS=some/folder` to save screenshots from them.

| File | What it does |
| --- | --- |
| `src/model.rs` | Sentences, links, versions, the shelf. No interface code. |
| `src/canvas.rs` | The canvas: cards, links, making room |
| `src/review.rs` | Clicked paragraphs: versions, marks, highlights |
| `src/app.rs` | Window, panels, shortcuts, undo, saving |
| `src/theme.rs` | Colours and grain |
| `src/menu.rs` | The Mac's menu bar, and what each thing in it does |
| `src/audio.rs` | The click, the clack and the smaller sounds, made in code |
| `src/fonts.rs`, `src/store.rs` | System fonts, files |
| `src/crash.rs` | Crash files |
| `src/spell.rs` | Spelling |
| `src/update.rs` | Finding and fetching newer versions |

Lora is included under the SIL Open Font License (`assets/Lora-OFL.txt`), and so are the key signs, which are a small cut of Inter (`assets/Keys-OFL.txt`). The English dictionaries come from SCOWL (`assets/words/LICENSE.txt`).
