# Bundled fonts

Embedded via `include_bytes!` in `markit-core` so text watermarks render
identically on every OS, regardless of what's installed on the end user's
machine (the same reasoning as bundling ffmpeg rather than relying on
whatever happens to be on `PATH`).

| Family | Files | License | Source |
|---|---|---|---|
| Roboto (sans) | Regular, Bold, Italic, BoldItalic | Apache 2.0 | Google Fonts / Flutter SDK |
| Roboto Mono (mono) | Regular, Bold | Apache 2.0 | Google Fonts / Flutter SDK |
| Merriweather (serif) | Regular, Italic, BoldItalic | SIL OFL 1.1 | Google Fonts |
| Abril Fatface (display) | Regular only | SIL OFL 1.1 | Google Fonts |
| Libre Franklin (sans) | Regular, Bold | SIL OFL 1.1 | Google Fonts |
| Raleway (sans) | Regular, SemiBold | SIL OFL 1.1 | Google Fonts |

Not every family has every style file — some (e.g. Abril Fatface, a
single-weight display face; Raleway and Libre Franklin, no italic cut)
genuinely don't have one to bundle. `text.rs`'s `FontFamily::bytes()`
falls back gracefully (e.g. no italic file → renders the upright weight;
no bold file → falls back to regular, or to the closest heavier weight
where one exists, like Raleway SemiBold standing in for "bold").

License texts are alongside each font (`Roboto-LICENSE.txt`,
`Merriweather-OFL.txt`, `AbrilFatface-OFL.txt`, `LibreFranklin-OFL.txt`,
`Raleway-OFL.txt`). Both licenses explicitly permit embedding/redistribution
in software.

To add another family or style: drop a `.ttf`/`.otf` + its license file
here, add it to `FontFiles`/`FontFamily` in `crates/markit-core/src/text.rs`.
