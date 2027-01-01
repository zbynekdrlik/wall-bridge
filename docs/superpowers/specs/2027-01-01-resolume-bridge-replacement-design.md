# wall-bridge in the place of Resolume's composition `Bridge`

Ticket #69. Written 1.1.2027. Mockup of the page: `docs/mockups/nahrada-bridge-v1.html`.

**Wider since the evening of 1.1.2027:** the owner wants everything that Resolume is used for, large events such as Goodfest included, and the work on it starts at once. What this document says about the wall of the hall stands. The rest is in the last section, and its designs are on the tickets named there.

## Intent

The owner, 1.1.2027: wall-bridge was the layer between Resolume and the screens. Now it takes over what Resolume Arena does with the composition `Bridge`, in full, so that Resolume is not needed for the wall. wall-songs did the same for the songs.

The owner left the design to this session ("chod do toho"), with one rule of their own: what other projects need too is kept in the stack projects.

What is not said by the owner is marked **(call)**: it was decided here and can be changed.

## What there is today

The findings are on #69. In short:

- Arena on songs-snv composes the wall at 2580x360, 60 pictures a second, and sends it as one NDI source, `SONGS-SNV (Arena - bridge)`. cam3 cuts it in three parts of 860x360 and its card makes each one 1920x1080 large.
- One deck of 25 was used from 22.12. to 31.12.2026, and 14 of its 27 columns.
- The Stream Deck starts a scene by its name. SongPlayer and Presenter write words into it. wall-songs and SongPlayer give pictures.
- Between two Sundays people change the films behind the scenes and the texts of some of them.
- Arena takes 7.45 GB of the computer's 15.3 GB and was seen at 56 to 58 pictures a second.

## Goals

1. Every scene used in the services plays from wall-bridge, as good as today or better.
2. A person without knowledge of Resolume prepares a Sunday on a page, also on a phone: picks films, writes texts, and sees the wall as it will be.
3. The look (letters, colours, shadows) is set in one place and counts for all scenes.
4. The Stream Deck, Presenter, SongPlayer and wall-songs are used as today.
5. The wall holds 60 pictures a second, and the program takes less than 1.5 GB of memory **(call)**.
6. Until the owner says that Resolume may go, the way back to it is one change on cam3 plus the start of Arena.

## Not goals

- Not another Resolume to look at: no grid of clips, and nobody has to know which layer something is on. What Arena can do with a picture is offered where it is used in the owner's shows.
- Nothing that wall-songs does (the band's songs), Presenter (verses, countdown) or SongPlayer (clips and their words).

## What would make it a failure

- Somebody has to know which layer something is on.
- A film or a word changes on the wall while it is only being prepared.
- The wall goes black because a source is gone or the program restarts.
- A part that wall-songs also has is written a second time and kept here.

## Approaches

**Approach 1 (chosen): a program with scenes of its own, drawn by shared parts from vstack.** The parts that wall-songs has (films, letters, the card) move to vstack and both use them. wall-bridge holds the scenes, their preparation and the connections. Trade-off: the parts must first be taken out of wall-songs, and the card is driven through wgpu, as in wall-songs, not through Direct3D 11.

**Approach 2: the same, drawn with Direct3D 11 in wall-bridge.** It is the row of the house stack for Windows, and the Spout receiver is here already. Rejected: letters, films and effects would be written a second time beside those of wall-songs, they could not go to Linux, and the owner's rule of 1.1.2027 is against it.

**Approach 3: scenes as web pages, drawn by Chromium,** as Presenter does for the stream. Rejected: the shared Chromium part is for Linux only, it takes more memory than the computer has to spare, and it cannot play the DXV films that are there.

**Approach 4: wall-songs draws the whole wall.** Rejected: the owner asked for it in wall-bridge, and a fault in a song's visuals must not take down the sermon.

## The parts

| Part | Where it is kept | Today |
|---|---|---|
| Playing films (DXV) and pictures | vstack | `ws-loops` of wall-songs, nearly ready to move |
| Letters: fonts, shaping, distance fields, fitting into a box | vstack | inside `ws-engine`, tied to songs; has to be opened up |
| The card: opening it, reading pictures back | vstack | `card`, `ring`, `still` of `ws-engine` |
| Putting layers together: place, crop, blend, fade, blur, vignette, shadow, colour | vstack | nowhere whole; written for this, as a crate that stands alone |
| Spout receiving | vstack, beside the sender | `wb-spout` here; it goes there |
| NDI sending and receiving on Windows | vstack (`av-ndi`) with `nstack` | `av-ndi` is for Linux; `sp-ndi` of songplayer and `ws-ndi` do it on Windows |
| The page's files, look, tray icon, state over WebSocket | wstack | there |
| Scenes, Sundays, the look of this wall, sources, buttons | wall-bridge | new |

The layers are first written here as a crate without any dependency on wall-bridge, and handed to vstack after that, the way airuleset decided for the Spout sender on 31.12.2026 (zbynekdrlik/wall-songs#112). Then the copy here is deleted.

## How it works

**A scene** is a name and a list of elements, from back to front. An element has a source, a place and an appearance:

- Sources: film, picture, text, live picture (SongPlayer, wall-songs), words from Presenter or SongPlayer, countdown.
- Place: a box on the wall in the units of Bridge, 2580x360, so the positions of today carry over. A text fits itself into its box and is kept out of the seams between the screens **(call)**.
- Appearance: by the name of a style (heading, text, verse, place of the verse, subtitles, countdown). The styles are kept in one file, the look of the wall.

**Going from one scene to another:** an element that is the same in both goes on without a blink. What is new comes in and what is gone fades out, in the time of the scene. Times are taken over from Bridge (0.7 to 3 s).

**One gives way to another:** the title of the sermon fades out when a verse comes and comes back after it, as today.

**What a person prepares** is kept apart from the scenes: a Sunday holds, for each scene, the chosen film and the texts. A scene whose content is from last time is marked on the page. Changes of the scene that is on the wall wait until the scene is started again or somebody puts them on the wall.

**Files:** `C:\ProgramData\WallBridge\wall\` with `look.toml`, `scenes\*.toml`, `sundays\*.toml` and `media\`. Every save keeps the one before. A new film is converted to DXV by ffmpeg at the lowest priority, as the owner's script does today.

**Sources**

- Presenter: its live WebSocket (`/live/ws`). It gives the present state at the start and then every verse, clear and countdown. Nothing changes in Presenter.
- SongPlayer: the picture over Spout. For title and subtitles it has no interface with what it puts on the wall; it is asked for one. Arena's interface is not imitated.
- wall-songs: its two Spout sources, `wall-songs TXT` and `wall-songs BG`.
- A source that stops: its last picture stays, then it fades out. The scene goes on.

**Stream Deck:** the Companion module gets an action "scene" and lights the button of the scene that is on the wall, which Arena's module cannot do. During the trial each button presses both programs, so both are always in the same scene.

**Output:** one NDI source of 2580x360, as cam3 takes it today. Larger sizes (3870x540, 5160x720) are possible by a setting, because letters and films are drawn for the size that is sent; what cam3 bears is measured **(call)**.

**When the program ends by itself** the watchdog starts it again and it goes on in the same scene. cam3 keeps the last picture meanwhile.

**The page:** two modes. Preparation never touches the wall. Live shows what is on the wall and starts scenes. The same functions are open over HTTP and MCP, so that Claude can prepare a Sunday from a few sentences.

## Architektúra

- Structure / topology: one service on songs-snv in the workspace that is here. `wb-core` (pure: scenes, Sundays, look, transitions, which pictures are needed), `wb-draw` (layers on the card; goes to vstack), `wb-sources` (Presenter, SongPlayer, wall-songs), `wb-service` (loop, API, files), `wb-ui` (page), `wb-tray`. The drawing thread waits for nobody: sources and files hand it the newest they have.
- Framework: axum + tokio, Leptos with wstack, wgpu through the shared parts of vstack. wgpu instead of Direct3D 11 is a deviation from the house stack; wall-songs and vswitcher have the owner's approval, wall-bridge needs its own.
- What goes away at the end: `wb-scanout`, `wb-topology`, the output presets, the scene keeper for Arena, the freeze at Arena's crash. They drive a wall on a graphics card of its own, which SNV does not have any more since 31.12.2026. This version is 2.0.0.

## Order of work

1. **Proof on songs-snv:** a 4K film, a 4K Spout picture and a text, put together and sent over NDI beside what runs there. Passed: 60 pictures a second for 30 minutes, 99 of 100 pictures drawn and read back in 8 ms, under 1.5 GB. This comes first because the handover of a Spout picture (Direct3D 11) to wgpu has not been done in any of our projects.
2. Scenes, look and Sundays as files, with the page of the preparation and the picture of the wall on it.
3. Live sources: Presenter, SongPlayer, wall-songs. The 14 scenes made and compared picture by picture with Arena's.
4. Stream Deck, then a trial in an empty hall, then a service with Arena ready beside it.
5. The owner says that Resolume may go: the old parts are deleted, 2.0.0.

The moves into vstack run beside 1 and 2.

## Left to whoever builds it

Names of types and files, the format of the preview, how the newest picture is handed over, the exact numbers of blur and shadow as long as the comparison with Arena's picture holds.

## Everything that Resolume is used for

Read from the owner's composition and the 16 output presets on 1.1.2027.

| What | In Arena | Here | Ticket |
|---|---|---|---|
| A stage of panels that hang apart, and where their points go in the outputs | Advanced Output, and the effect Slice Transform that fits a clip onto slices by name | `wall\stage.toml`: panels with a place on the stage and places in outputs; an element lies on panels by their names | #73 |
| Content that runs over the whole stage, without drawing what hangs in the gaps | the plugin StageFlow | each panel is a window onto the stage and is drawn in its own points | #73, #74 |
| Making and rearranging a show | the grid of clips | scenes on the page | #75 |
| Cameras and other computers as sources, masks, mixing modes, effects | layers and effects | elements of a scene | #76, zbynekdrlik/vstack#232, zbynekdrlik/vstack#233 |
| A show played live, and the shows that are there | decks | shows beside the Sundays; the decks are read in | #77 |

**The stage.** A panel has a place on the stage, in any unit as long as it is the same for all, and for each output the box where its points are. So the same content is right on a wall with gaps, and a screen with fine points gets more of them than a coarse one. A panel may hang turned, by a quarter or a little askew, and may reach over the edge of its output. Without the file there is the wall of the hall: three panels beside each other in one output of 2580x360.

**Outputs** are NDI sources, each of its own size. All are drawn in one picture of the card, which has room for 8192x8192 points, and are cut from it. How they get into LED processors is open until it is proven on hardware (#73).
