# Project cards: tint and icons

Status: the owner asked for project cards "in different shades, so they are
easier to tell apart" and for "icons for projects" (2026-12-11). From the
variants page (`project-colours-2026-12-11/index.html` in the project's shared
files: A card tint, B coloured left edge, C tinted head, D colour on the mark
only; letters, unique letters or icons) the owner picked **A + icons**.

## Why

With several projects open every block was the same grey and only the 22 px
mark had a colour. Colour alone cannot carry it: Ovra has eight hues (a ninth
project repeats one), neighbouring hues of a faint tint are about 1 ΔE apart,
and red–green pairs merge for a deuteranope. Two projects could also share
their two letters (spark-ios and swishhoop_ios both read SI).

## What it is

1. **Unique marks.** `projectMarks` gives every open project its own two
   letters, in list order: the first keeps `projectMark`, a later one takes
   its first letter with the next letter or digit of its name that makes a
   free pair (swishhoop_ios after spark-ios is SW), then a number. Every
   place that draws a mark (list, Needs you, Home's hand-offs, phone) uses it.
2. **Card tint.** A block's card (`.block.boxed`) is the theme's own `--s2`
   at chroma 0.02 in the project's hue: `oklch(from var(--s2) l 0.02
   var(--hue))`. Same lightness, so text keeps its contrast; quiet one-line
   blocks have no card and stay untinted; groups stay neutral. `checkTheme`
   holds every theme (built-in, own or agent-made) to text and secondary text
   at 4.5:1 and icons at 3:1 on all eight tinted cards.
3. **Icons.** The mark's square shows, in this order:
   - what the person picked: a symbol (the task-kind icons), an emoji or an
     image of their own (shrunk to 64 px);
   - else the project's own icon, found by Ovra in the repository: an iOS
     `AppIcon.appiconset` (beside an `.xcodeproj`, or Flutter's
     `ios/Runner`), Android `mipmap-*/ic_launcher.png`, Tauri
     `src-tauri/icons`, Flutter `web/icons`, a web `public/` or `static/`
     favicon or apple-touch icon, `assets/` or root `icon`/`logo` files;
   - else the unique letters.
     The search reads only those few places through `fs.list_dir` and
     `fs.read_file`, once a day at most per project; the result is kept in the
     window's storage with the hues (`ovra.projects.icons`). The phone keeps
     its letters.
4. **Icon and colour…** in a block's ⋯ menu opens a small popover under the
   head: "From the project" (when one was found), the symbols, the eight hues,
   Emoji…, Choose an image…, Letters. A press applies at once (reversible, no
   confirmation).

## Not in this

Icons for groups, icons on the phone, a project's icon in the top bar or the
window's title, hues beyond eight.

## Tests

`projectMarks` with look-alike, one-letter, non-Latin and letterless names
(no pair repeats); `checkTheme` card rules and a check that the CSS tint is
the one the rules use; the icon search on a fake transport for each kind of
project and for none; the picker's choices stored and drawn.
