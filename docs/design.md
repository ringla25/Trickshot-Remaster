# Trickshot remaster: design (approved 2026-12-25, extended the same day)

**Intent.** Play the 2003 game Trickshot natively on Linux and Windows,
modernised from start to finish while keeping its idea, design and spirit.

**Goals.** Rust, Vulkan. Physics, rules and opponents follow the original code. Layout B: table fills the
screen height, score rail on the left. Artwork upscaled, or recreated by hand when the source is too poor.
All mouse movement counts. **Non-goals.** Speed Ball online, a server of any kind. **Anti-goals.** Different ball behaviour, a new art style.

**Approaches.** 1) Faithful port of the decompiled logic (chosen). 2) New game with the old art: quicker,
but plays differently. 3) Wrapping the x86 code: not a rewrite.

**Constraints.** Every test runs headless and silent. Game data comes from the user's own ISO.

**Structure.** Simulation in original 800x600 units with no I/O; renderer maps it to the screen;
asset tool turns the ISO into original and remastered files.

**Added on request.** Online rooms, Windows build, installers, three screen shapes (wide, original 4:3, original
stretched), picture effects and filters, OpenGL when Vulkan is missing.
No music: the original played CD tracks that are not in its files, and new music was not wanted.

**Online.** No server. The room code gives, through a slow hash, an address in the public BitTorrent DHT and the key for
every packet. Host and guests look each other up there (and on the home network), then send to each other at the same
moment so that both routers let the packets in; the host also asks its router to open the port (UPnP). Everyone talks to
the host, who passes things on and runs the room. The player at the table sends the full state before each stroke and
the result after it; everybody works out the stroke alike, and a difference is corrected from the result.
Limit: when both routers give every connection a new port and the host's refuses UPnP, no link is possible without a server.

**Picture.** Everything is drawn into one picture, 1920 or 1440 wide by 1080; a last pass scales it to the window and
applies glow, filters and the rest. New settings sit on their own lines in the save, so older saves still read right.

**Installer.** The wizard is the game's own drawing code with the program attached to its end, each file with a
checksum. It holds nothing of the original. `src/disc.rs` reads the player's own disc, `src/remaster.rs` makes the
game's data from it. Minimal takes the pictures as they are; Remake first fetches Upscayl's upscaler and two models
(fixed versions, checked by SHA-256), enlarges the pictures and deletes the tools again. Until the data is ready nothing
in the game's folder changes. The installer notes what it puts where; the uninstaller removes exactly that.
