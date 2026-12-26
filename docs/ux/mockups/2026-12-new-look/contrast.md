# Contrast of the kit, measured

`contrast.mjs` draws each pair in Chrome with the colours a theme really gets (its file, `tokens.css` and `deriveColours`), layer upon
layer, and reads the pixel. 33 looks: Nightfall, the 27 starter looks in the schemes they have, High contrast, Large text, Slate and
Sand. The floor is 4.5 for text and 3 for
shapes and edges.

**The first run found two faults of the drawing, both mended here.** The main button's gradient was lightened with white at its top, which
put its words under 4.5 in all of the 29 looks measured then (lowest 3.69): it now runs between the two brand colours alone, as the window's does today. The
amber fill stood out from a light card by 1.52 at the least and amber meters from their track by 1.27: the fill now has an edge in
the theme's amber for text, and meters use that amber too.

| Pair | Floor | Lowest | In | Looks under the floor |
| --- | --- | --- | --- | --- |
| Text on card | 4.5 | 10.53 | Gruvbox, light | 0 |
| Muted on card | 4.5 | 5.92 | Gruvbox, light | 0 |
| Muted on canvas | 4.5 | 5.74 | Gruvbox, light | 0 |
| Muted in the bar | 4.5 | 5.29 | Gruvbox, light | 0 |
| Muted in a field | 4.5 | 4.53 | Gruvbox, light | 0 |
| Muted on a soft chip | 4.5 | 5.32 | Nightfall, dark | 0 |
| Muted on the chosen row | 4.5 | 4.50 | Gruvbox, light | 0 |
| Muted on a soft button | 4.5 | 4.74 | Nightfall, dark | 0 |
| Amber fill, ink | 4.5 | 11.01 | Nightfall, dark | 0 |
| Amber edge beside the card | 3 | 5.56 | Gruvbox, light | 0 |
| Amber edge beside the bar | 3 | 4.97 | Gruvbox, light | 0 |
| Amber text on card | 4.5 | 5.56 | Gruvbox, light | 0 |
| Amber line round a card | 3 | 3.10 | Arctic, light | 0 |
| Working text on card | 4.5 | 5.79 | sand, light | 0 |
| Finished text on card | 4.5 | 5.74 | sand, light | 0 |
| Failed text on card | 4.5 | 5.71 | Dracula, dark | 0 |
| Filled red button, ink | 4.5 | 5.15 | Dracula, dark | 0 |
| Muted on a request card | 4.5 | 5.43 | Gruvbox, light | 0 |
| Muted in the red question | 4.5 | 4.94 | Gruvbox, light | 0 |
| Red bar on its track | 3 | 3.84 | Dracula, dark | 0 |
| Idle ring on card | 3 | 5.39 | Nightfall, dark | 0 |
| Away ring on card | 3 | 3.36 | Dracula, dark | 0 |
| Red button text | 4.5 | 4.73 | Dracula, dark | 0 |
| Red notice text | 4.5 | 5.82 | Gruvbox, dark | 0 |
| Main button text, start | 4.5 | 4.51 | slate, dark | 0 |
| Main button text, middle | 4.5 | 4.55 | slate, dark | 0 |
| Main button text, end | 4.5 | 4.52 | Meadow, light | 0 |
| Tinted button text | 4.5 | 5.55 | Gruvbox, light | 0 |
| Accent icon on the chosen row | 3 | 3.73 | Mint, light | 0 |
| Unread badge | 4.5 | 5.48 | Mint, light | 0 |
| Meter fill on its track | 3 | 4.40 | Nightfall, dark | 0 |
| Amber meter on its track | 3 | 4.68 | Gruvbox, light | 0 |
| Red meter on its track | 3 | 4.27 | Dracula, dark | 0 |
| Progress on its track | 3 | 4.71 | sand, light | 0 |
| Switch off, knob | 3 | 4.74 | Nightfall, dark | 0 |
| Label violet | 4.5 | 5.81 | Gruvbox, dark | 0 |
| Label teal | 4.5 | 5.20 | Gruvbox, light | 0 |
| Label sky | 4.5 | 5.47 | Gruvbox, light | 0 |
| Label mint | 4.5 | 4.90 | Gruvbox, light | 0 |
| Label slate | 4.5 | 6.08 | Gruvbox, dark | 0 |
