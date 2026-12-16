# Third-party notices

## Card data (`crates/keycove-core/data/cards.bin`)

`cards.bin` is built by `scripts/build_card_data.py` from the sources below. Keycove reads it on the
device to show a card's bank and network; card numbers are never sent anywhere.

- **binlist-data** by Techbuddie Solutions — <https://github.com/Techbuddie-Solutions/binlist-data>
  Licensed under the [Creative Commons Attribution 4.0 International License](https://creativecommons.org/licenses/by/4.0/).
  It merges two CC BY 4.0 sources:
  - **binlist-data** by Ian Nuttall — <https://github.com/iannuttall/binlist-data>
  - **bin-list-data** by Venelin Kochev — <https://github.com/venelinkochev/bin-list-data>

  Changes: issuer names were normalised, overlapping ranges were flattened, and only the issuer,
  card program, network, card type and business/virtual flags were kept.

- **turkey-binlist-json** by mamuk0 — <https://github.com/mamuk0/turkey-binlist-json>
  Licensed under the Apache License, Version 2.0 (<https://www.apache.org/licenses/LICENSE-2.0>).
  Changes: bank names were mapped to their common Turkish names and merged with the data above,
  taking precedence for Turkish ranges.

The data is provided as is; a bank or program shown for a card number may be wrong or out of date.
