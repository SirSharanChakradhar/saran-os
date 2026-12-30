# Saran design guide

Saran is an iPod Classic for today: a music-first, button-driven OS for a 4:3 handheld,
drawn in the spirit of Apple's current design language (Liquid Glass, iOS 27, the
side-placed controls of iPhone Duo). This guide distils Apple's Human Interface
Guidelines (all 173 pages, read in December 2026) into rules that fit a 1024×768
screen with no touch: a D-pad, A/B/X/Y, L1/R1, START, SELECT, MENU, volume and power.

Rules, not a redesign. Screens change one element at a time, on the real device.

## 1. Units

- 1 Apple point ≈ **2.4 px** on the Brick (1024×768 at about 3.2″, ≈400 ppi).
- Use Apple's sizes as **floors**, not as a layout to copy: text that is smaller than
  the floor gets bigger; nothing is re-laid out just to match a number.

| Role | Apple | Brick floor |
|---|---|---|
| Smallest text anywhere | 11 pt | 26 px |
| Body / list rows | 17 pt | 34–40 px is ideal; never below 28 px for reading text |
| Line / stroke | 1–2 pt | 2–5 px |
| Standard margin | 16 pt | 36–40 px (24 px in tight groups) |
| Space between focus targets | 16 pt | ≥ 16 px gap, so a focused item can grow without touching a neighbour |

## 2. Glass is for controls, never for content

Apple: "Don't use Liquid Glass in the content layer." "Use Liquid Glass effects sparingly."

- **Glass layer**: the side rail, the status band, sheets, menus, alerts, Control Centre,
  the volume HUD, and the *focused* item. Nothing else.
- **Content layer**: lists, text, album art, numbers. Sits on the wallpaper (with a dark
  scrim where the wallpaper is bright), grouped by **space and alignment**, not boxes.
- **No boxes inside boxes.** Apple warns that nested boxes make a screen feel "busy and
  constrained". A group may have a faint fill with no rim; only one level.
- **Glass has no colour of its own.** It takes colour from what is behind it. At most
  **one** tinted control per screen (Play in Now Playing, Done in a sheet).
- Brand colour lives in content (art, accents in a chart), not on controls.
- Over busy images, a glass control gets a thin top-lit rim (white ~25 % at the top
  fading to ~5 %) and a soft shadow so it stays readable.
- Keep two or three elevations only: wallpaper/content → rail and status → sheets and
  menus. When a sheet opens, the screen behind dims and blurs.
- Corner radii are **concentric**: inner radius = outer radius − padding.
- Prefer round shapes: circles for icon-only buttons, capsules for rows and chips,
  large radii (≥ 24 px) for any panel. Apple: rounded items are easier to "look steadily at".

**Applies to apps first.** Home keeps its current cards and the side rail.

## 3. The side rail (iPhone Duo pattern)

Apple's iPhone Duo guidance puts navigation and tool bars on the vertical axis at the
side of the screen. Order from the top: **Back/Close first, then the main action, then
the other items in small groups.** Vertical bars are icon-only; names appear on focus.

Saran's rail as shipped (keep this spec):

- Right edge, glass capsule 74 px wide, 24 px from the edge; icons 48 px, 62 px apart.
- Dock apps at the top; **round Settings and Power** buttons at the foot as their own group.
- The focused item's name shows in a dark tag to the left of the rail, drawn over the
  content.
- Wallpaper and art run **under** the rail; content never sits under it.
- The rail never moves while pages change: it is the screen's fixed point.

Inside apps (next step, one app at a time): the same rail carries the app's controls —
B Back at the top, then the A main action, then X / Y items — instead of a hint strip
along the bottom.

## 4. Focus is light and lift, not colour

Apple (tvOS): "Avoid using only color to indicate focus. Subtle scaling and responsive
animation are the primary ways." Every focusable thing has five states:

| State | Look |
|---|---|
| Unfocused | flat, no rim, label at 85 % |
| Focused | does NOT grow (user, 28 Dec), a soft white glow (no rim), soft shadow, slight shine on the top edge |
| Pressed (A down) | back to 1.0× for ~60 ms, then settles |
| Selected / on | filled glyph (heart, toggle fill) at normal size |
| Unavailable | flat, 35 % label, focus skips it |

- **List rows don't grow** (they would overlap): the focused row gets a full-width
  rounded highlight. The row you came from stays faintly highlighted when you return.
- **Art and icons grow**, never shadow without scale.
- If the focused item disappears, focus goes to its nearest neighbour, never nowhere.
- Screens are focus groups: content on the left, the rail on the right. Right at the
  content's edge enters the rail; Left returns.
- A white-filled focus (white pill, black text — the Apple TV look) is an option to try,
  not the default.

## 5. Buttons

Saran's current map stays; apps never redefine the system keys.

| Button | Meaning |
|---|---|
| D-pad | move focus; hold = repeat, speeding up the longer it's held |
| A | open / do the focused thing |
| B | back one level (by hierarchy, not history); cancel in sheets |
| X / Y | the screen's own extra actions, always shown with their letter |
| L1 / R1 | previous / next section, tab, page or track |
| MENU | Home (system) |
| SELECT | Control Centre (system) |
| START, extra keys | to decide |
| Volume, power | system only |

- Media keys mean the same in every app. Play/pause always goes to the music session.
- Destructive actions need a confirmation or an Undo, never a single unguarded press.
- Holding a button can show what every button does on this screen, instead of
  permanent instruction text.

## 6. Lists: the iPod soul

- Text belongs in lists, pictures in grids. Never masonry.
- Drill-down slides right-to-left; B slides back (~250 ms). Rows that drill in end in a
  chevron; choice lists use a checkmark.
- On a wide 4:3 screen, show list | detail side by side (Artists | Albums | Songs is
  the iPod hierarchy made wide). At most two or three levels in view.
- No scroll bars: focus drives scrolling, the next row peeks at the edge.
- Long lists: hold Up/Down to accelerate; show a big letter while flying (A–Z jump).
- Truncate long names in the middle ("Shine On You…(Pt. 1)").
- Every app reopens where you left it: same screen, same row.

## 7. Type

- One sans family, plus its rounded cut for clocks and big numbers.
- Hierarchy by size and weight, not by many greys. Four text levels only:
  primary 100 %, secondary ~60 %, tertiary ~30 % (unavailable), quaternary ~18 %.
- Contrast at least 4.5:1 for normal text, 3:1 for large or bold text; add a scrim
  behind text on bright wallpaper.
- No thin or light weights for small text.
- Indic scripts (Telugu, Devanagari) one step larger than Latin beside them.

## 8. Colour

- Dark first. Apple's dark system values as the base: background rgb(28,28,30),
  raised (44,44,46), pressed (58,58,60), separator (72,72,74).
- Accents: blue (0,145,255), green (48,209,88), red (255,66,69), orange (255,146,48),
  plus Saran's saffron.
- Never colour alone for state: pair it with a glyph or word (battery low = red and a
  changed glyph).
- Colour meaning is cultural: in Panchang, saffron/kumkum red mean auspicious, not error.
- At night (StandBy) everything turns dim monochrome red.

## 9. Motion

- Focus moves 100–150 ms ease-out, no bounce. Screen changes ~250 ms.
- Panels leave the way they came in.
- Any key press interrupts an animation.
- No slow pulsing loops. Reduce Motion swaps slides for short cross-fades.
- Motion is never the only signal.

## 10. Sound and feel

- A quiet click-wheel tick on every focus move (optional, obeys silent mode); ticks
  merge when scrolling fast; tiny pitch variation so it doesn't sound robotic.
- A small, consistent vocabulary: success, error, start/stop, end-of-list bump.
- One master volume; apps only duck. Headphones out = pause. Music resumes only after
  interruptions that allow it (alarm, timer, announcement); another player starting
  pauses it for good.
- Silent mode mutes UI sounds and games, never music or alarms.

## 11. Now Playing

- Show Now Playing as soon as audio is ready; title and progress first, art fades in.
- Never autoplay, except resuming after an interruption.
- The full-screen player hides chrome after a few seconds idle; any press brings it back.
- L1/R1 = previous/next track while music plays. On Home with nothing playing they turn the
  page: Widgets, Home's pages, App Library. Fixed action order wherever a song appears:
  Play, Play Next, Add to Queue, Favourite.
- Lyrics read as a transcript with the current line highlighted.

### Dark and light

- Draw for dark, with the shared colours. In light mode `ui/src/mode.rs` turns every neutral
  colour over as it is painted, and text picks dark or light ink from what is behind it.
- Natural (`none`) shades only what reading needs: cards are clear glass over a dark picture,
  lightly smoked over a mixed one and milky over a bright one (`Gfx::clear_body`), so that one
  card never mixes black and white text. A page of text gets the wallpaper softened.
- Pictures, covers and icons are never changed. Anything else that must keep its greys holds
  `let _keep = mode::as_is();`: a switch's knob, the status bar, Now Playing, Weather's sky.
- Names on the wallpaper stay white with their shadow in both modes, as on iPhone.
- A widget is the same card on Home and on the Widgets page (`design::widget_card`); Rounds has no card (§18).

### Home's pages and the wallpaper

- Page 1 has the widgets, 11 apps and Settings; an extra page holds 24 apps. An app stands where
  it was put, with empty places between; nothing else moves for it unless its place is taken.
  Hold A for edit mode; an app carried past the edge goes to the next page or starts one; an empty page goes.
- The wallpaper is shown bright: dull colours lifted, skin and reds left nearly as they are.
  A name on the wallpaper has a soft shadow; nothing else is darkened for it.

## 12. Sheets, menus, alerts

- One modal at a time, centred (never rising from the bottom), always closable with B.
- Alerts: short title, one sentence, ≤ 3 buttons stacked vertically, verbs as labels
  ("Delete", not "Yes"); the safe choice is focused first; destructive items in red.
- Prefer Undo over confirmation for undoable actions ("Removed · Y Undo", 5 s).
- Context menus: the focused item lifts over a dimmed screen; most-used action
  nearest; destructive last in red; one submenu level at most; menus need 3+ items.
- Information is a status, not an alert. Offline is not an error: show a small
  offline glyph and what's downloaded.

## 13. Loading and empty states

- Under 2 s: show nothing. Longer: skeleton placeholders where the content will be,
  then real content fades in. Spinners only when there is no layout to show.
- Determinate progress whenever the total is known; it always keeps moving.
- Empty screens always offer a next step ("No songs yet" + Browse Library).

## 14. Widgets, StandBy, lock

- One idea per widget; a press opens that exact item, not the app's root.
- "Updated 10 min ago" when data can be stale; updates animate in ≤ 2 s.
- StandBy is the Duo lock screen left on: the wallpaper, the time large and low, four rounds down the
  right edge. L1 and R1 change the clock; the others are huge numerals or shapes with two rounds.
- Special days (festivals from Panchang) get a special accent.

## 15. Writing

- Short, warm, plain. "You", never "we". No "oops", no jokes in errors.
- Buttons and menu items are verbs ("Play", "Save", "Connect"). Title Case for buttons,
  sentence case for everything else.
- Errors say what happened and how to fix it: "Can't reach your music server. Check
  Wi-Fi or try again." — never a code.
- Say "Press A", never "tap" or "click".
- Recommendations state facts: "Because you played …", not "Because you love …".

## 16. Typing

- Avoid it: pickers, lists, recents and presets first.
- Long text (server address, passwords) comes from a phone: QR code + short link.
- When a keyboard is unavoidable: a grid keyboard, the Return key named for its action
  ("Join", "Search"), results updating beside it.

## 17. Personality

- Commit to the iPod-for-today idea the way award-winning retro apps do: tactile,
  confident, functional first.
- Big bold numerals in Clock, Calculator and Battery.
- Indian art only where it belongs (Panchang), the rest monochrome.
- No Apple logo or Apple product names in Saran's own names or art.

## 18. Rounds (from iPhone Duo's lock screen)

- A **round** is a circle with one short fact: a ring and a number, a small word over a big
  one, or a symbol over a number. `design::round` draws it; nothing else does.
- Use it for a value you read at a glance. Names and sentences stay as text; lists stay lists.
- The big thing stands on the left, rounds down the right edge or in a small group, and the
  wallpaper is left empty round them.
- Glass on Home, the lock screen and StandBy; the app's own card colour inside an app.
- Two rounds and a gap are one small widget wide, so they line up with everything else.

## Sources

Apple Human Interface Guidelines (developer.apple.com/design/human-interface-guidelines),
"Preparing your app for iPhone Duo", Apple Design Resources and the Apple Design Awards
pages, read December 2026. Quotations are short and attributed; this guide is an
independent interpretation.

# Songs: loved and plays

- A song always shows whether it is loved and how often you played it. In a list use
  `wd::song_marks` (the heart at the right edge, the count before it, both in columns that line
  up from row to row); in Now Playing every style uses its own `loved` mark, a heart then
  "124 plays". A song never played shows no count.
- Loved is the accent colour everywhere, never a pink typed by hand.
- One round alone stands in the place of an app and its name, over the middle of it, at the same size
  as in the widget. It moves, goes and glows like an app.
