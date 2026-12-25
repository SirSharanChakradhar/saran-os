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
| Focused | grows 1.06–1.10×, brighter rim, soft shadow, slight shine on the top edge |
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
- L1/R1 = previous/next track. Fixed action order wherever a song appears:
  Play, Play Next, Add to Queue, Favourite.
- Lyrics read as a transcript with the current line highlighted.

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
- StandBy: huge rounded numerals on black, two or three live facts, no cards; red at night.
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

## 18. App chrome, from a real iPhone (iOS 27, Dec 2026)

Patterns seen across Apple's own apps, and what each means on the Brick (buttons, no touch):

- **Floating tab bar**: a glass capsule floating above the bottom edge, never full width;
  the chosen tab sits in a darker inner capsule with a tinted icon and label (Clock, Files,
  Shazam, Measure). On the Brick: L1/R1 move the inner capsule.
- **Round glass buttons in the top corners**: Back is a circle on the left; actions are a
  circle (…) or a capsule ("Select", "… 🔍" pair) on the right. Nothing else in a top bar.
- **Big bold title** under those buttons, left-aligned, then a capsule search field with a
  mic at its end.
- **Grouped lists**: rounded dark panels, rows with an icon, a label and a chevron, hairlines
  inset to the text; section headers big and bold with a collapse chevron (Files Browse).
- **One main action floats**: a single round button centred at the bottom (Voice Memos red
  record, Shortcuts +), or bottom right (To Do +). On the Brick: Y or X.
- **Search**: suggestions panel (4 × 2 apps in a glass card), then app shortcuts as a list,
  search capsule just above the keyboard.
- **App Library folders**: a glass rounded square per category, 3 big icons + a 2 × 2 of small
  ones in the last corner, name below.
- **Now Playing**: background coloured from the cover, big cover with a soft shadow, title
  scrolls, quality line in the middle of the time row ("Streaming • FLAC • 1653 kbps"), a row
  of capsule toggles (shuffle, repeat, infinity, lyrics, history) on the queue page.
- **Detail views**: content edge to edge; tools float as two glass capsules at the bottom.

## Sources

Apple Human Interface Guidelines (developer.apple.com/design/human-interface-guidelines),
"Preparing your app for iPhone Duo", Apple Design Resources and the Apple Design Awards
pages, read December 2026. Quotations are short and attributed; this guide is an
independent interpretation.
