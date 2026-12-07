<p align="center"><img src="docs/images/banner.svg" alt="NFC Movie Player: tap a card and the TV plays it" width="100%"></p>

# NFCMP: NFC Movie Player

Put a movie or show on an NFC card. Tap the card on the player and your TV turns on and starts it, in Netflix, Disney+, Jellyfin and more. Titles are picked in the **NFCMP** iPhone app and stored on the card itself.

- **Tap to play.** Each card holds its own title, so it works on any player and with any TV the player is set up for.
- **Search everything.** The app searches your own Jellyfin library and every streaming service (through TMDB), and shows where each title streams in the US.
- **Set up from a phone.** A new player opens its own Wi-Fi network. The app joins it, puts the player on your home Wi-Fi, finds your TV and pairs with it. No typing on the board, no config files.
- **Roku and Google TV.** The player turns the TV on and deep links straight into the title.
- **Optional cartridges.** Print a housing with a push-to-lock slot and cartridges with poster labels, like a tiny video shop.

The player is an ESP32-S3 dev board running Rust firmware, with a PN532 NFC reader.

> [!NOTE]
> This is a personal project shared as-is. What's been tested on real hardware is listed under [What works today](#what-works-today).

## Contents

1. [How it works](#how-it-works)
2. [What works today](#what-works-today)
3. [Bill of materials](#bill-of-materials)
4. [Build the hardware](#build-the-hardware) (steps 1–3)
5. [Install the firmware](#install-the-firmware) (steps 4–6)
6. [Install the iPhone app](#install-the-iphone-app) (step 7)
7. [Set up the player](#set-up-the-player) (step 8)
8. [Make your first card](#make-your-first-card) (steps 9–11)
9. [The housing and cartridges (optional)](#the-housing-and-cartridges-optional)
10. [Updating the firmware](#updating-the-firmware)
11. [What's on a card](#whats-on-a-card)
12. [Troubleshooting](#troubleshooting)
13. [Project layout](#project-layout)
14. [What's next](#whats-next)
15. [Credits and license](#credits-and-license)

---

## How it works

<p align="center"><img src="docs/images/overview.svg" alt="The iPhone app talks to the player over Wi-Fi; the player reads and writes cards and sends play commands to the TV; a Jellyfin or Plex server supplies library search" width="100%"></p>

1. In the **NFCMP** app, search for a title and pick how to play it: your Jellyfin, Netflix, Disney+ and so on.
2. Tap **Write to card** and hold a card to your iPhone, or tap **Write on player** and tap the card on the player.
3. From then on, tapping that card on the player turns on the TV and opens the title in the right app.

Cards never name a TV. A Netflix card holds Netflix's ID for the title, and the player works out how to open it on whichever TV it's set up with: Roku's External Control Protocol, or the Android TV Remote protocol on Google TV (the same one Google's TV remote app uses, with Wake-on-LAN to turn the TV on).

---

## What works today

| | Roku | Google TV |
| --- | --- | --- |
| Turn on the TV | ✅ | ✅ (power key, or Wake-on-LAN from deep sleep) |
| Netflix | ✅ Plays | ✅ Plays |
| Disney+ | ⚠️ Untested | ✅ Plays |
| Jellyfin | ✅ Plays (official Jellyfin app) | ⚠️ Needs a Jellyfin TV app that opens play links; see below |
| Hulu, Prime Video, Apple TV, Max, YouTube | ⚠️ Untested | ⚠️ Untested |
| Plex | ⚠️ Untested | ❌ Not supported yet |

- **Jellyfin on Google TV.** The official Jellyfin Android TV app can't be told to play an item from outside. The author uses a private fork of it that opens `nautilus://play/<item id>` links. Until something like that is public, Jellyfin cards play on Roku only.
- **Samsung** TVs are listed in the app as coming soon.
- **Tested on hardware:** setup over the player's own Wi-Fi, Google TV discovery, pairing, power and playback, card reading and writing with the PN532 and with an iPhone 16 Pro Max, Jellyfin sign-in and library search. **Not yet retested since the move to Rust:** a real Roku, Plex, and the blank-card "learn" shortcut.

---

## Bill of materials

<p align="center"><img src="docs/images/parts.svg" alt="ESP32-S3 dev board, PN532 NFC module, NTAG215 cards, four jumper wires and a USB-C data cable" width="100%"></p>

| Part | Qty | Notes | Link |
| --- | :-: | --- | --- |
| Waveshare ESP32-S3 Wi-Fi dev board (ESP32-S3-WROOM-1, **N16R8**: 16 MB flash, 8 MB PSRAM) | 1 | The brains. Laid out like Espressif's ESP32-S3-DevKitC-1. Other ESP32-S3 boards with 16 MB flash should work. | [Amazon](https://www.amazon.com/dp/B0DLWGVXCS) |
| AITRIP PN532 NFC RFID module V3 | 1 | The card reader, used in I2C mode. | [Amazon](https://www.amazon.com/dp/B0GTNRDXYB) |
| NTAG215 NFC cards or stickers | as many as you like | Your movie cards. About 500 bytes each, plenty for one title. | any |
| Female-to-female jumper wires | 4 | Or solder the wires, as the housing needs. | any |
| USB-C cable | 1 | **Must carry data**, not just charging. | any |
| USB power adapter | 1 | Any phone charger, once the player is set up. | any |

**You also need**

| Thing | Why |
| --- | --- |
| A Roku or Google TV | Plays the titles. The streaming apps must be installed and signed in on it. |
| 2.4 GHz Wi-Fi | The ESP32 can't join 5 GHz networks. Most home Wi-Fi has both. |
| A Mac | To build and flash the firmware and the app. Linux works for the firmware too. |
| An iPhone with Xcode | To install the NFCMP app. Writing cards with the iPhone itself needs a paid Apple Developer account (see step 7). |
| Jellyfin or Plex (optional) | For searching your own library. |

> [!TIP]
> The white S50 card that comes with many PN532 kits is MIFARE Classic, not NTAG215. It's fine for checking the reader works, but it can't hold a title.

---

## Build the hardware

### Step 1: Set the PN532 to I2C

<p align="center"><img src="docs/images/pn532-switches.svg" alt="PN532 mode switches: switch 1 ON, switch 2 OFF for I2C" width="90%"></p>

1. Find the two tiny switches beside the PN532 chip.
2. Push **switch 1 to ON** and **switch 2 to OFF**.
3. Check against the table printed on the board: I2C is `1 0`.

> [!WARNING]
> Only flip the switches with the board unpowered. The PN532 reads them when it starts.

### Step 2: Wire the PN532 to the ESP32

<p align="center"><img src="wiring/pn532-esp32-wiring.png" alt="Wiring: PN532 GND to ESP32 GND, VCC to 3V3, SDA to GPIO 8, SCL to GPIO 9" width="80%"></p>

Hold the ESP32 with the **USB-C port at the bottom**. Then connect:

| Wire | PN532 pin | ESP32-S3 pin | Where on the ESP32 |
| --- | --- | --- | --- |
| Red | VCC | **3V3** | Left header, top pin |
| Black | GND | **GND** | Right header, top pin (the bottom-left GND works too) |
| Blue | SDA | **GPIO 8** | Left header, 12th pin from the top |
| Orange | SCL | **GPIO 9** | Left header, 15th pin from the top |

> [!CAUTION]
> Use **3V3**, not **5V**. At 5V the PN532 can pull the data lines above what the ESP32's pins can take.

> [!TIP]
> Go by the pin labels printed on your PN532, not by position. Building the housing? Solder the wires instead of using jumpers; see [the housing section](#the-housing-and-cartridges-optional).

### Step 3: Plug the board into your Mac

1. Connect the ESP32's USB-C port to your Mac. A red **PWR** light comes on.
2. Check the Mac can see it:

   ```sh
   ls /dev/cu.usbmodem*
   ```

   The Waveshare board shows up twice: its USB-serial chip (used for flashing) and the ESP32's own USB (which carries the log).

> [!TIP]
> No port listed? The cable is probably charge-only. Try another one.

---

## Install the firmware

<p align="center"><img src="docs/images/firmware.svg" alt="Build on the Mac, flash over USB-C the first time, then update over Wi-Fi. The player has two app slots and keeps its settings through updates." width="100%"></p>

### Step 4: Install the tools

The firmware is Rust on Espressif's ESP-IDF, through [esp-idf-svc](https://github.com/esp-rs/esp-idf-svc). You need Python 3, git and Rust's installer:

```sh
xcode-select --install                 # git and the compilers, if you don't have them
brew install rustup && rustup-init -y  # or follow https://rustup.rs
cargo install espup espflash ldproxy
espup install --targets esp32s3        # the Xtensa Rust toolchain; writes ~/export-esp.sh
```

### Step 5: Get the code and flash it

```sh
git clone https://github.com/orangeflow95/NFCmp.git
cd NFCmp/firmware
./flash.sh
```

`flash.sh` builds the firmware and writes it over USB. The first build downloads and compiles ESP-IDF, which takes several minutes; later builds take about a minute. If more than one port is listed, pick the one ending in a letter-and-number serial (the USB-serial chip), or pass it: `./flash.sh /dev/cu.usbmodem1234ABCD1`.

> [!TIP]
> **"Failed to connect":** put the board in download mode by hand: hold **BOOT**, tap **RST**, let go of **BOOT**, then run `./flash.sh` again.
>
> <img src="docs/images/esp32-download-mode.svg" alt="Download mode: hold BOOT, tap RST, let go of BOOT" width="85%">

### Step 6: Watch it start (optional)

```sh
espflash monitor --port /dev/cu.usbmodem…   # the ESP32's own USB port
```

On a new board you'll see:

```text
NFCMP player 0.4 (Rust)
Setup mode: join the Wi-Fi network 'NFC Movie Player' (or open http://192.168.4.1/).
```

> [!TIP]
> `PN532 not found` means the reader didn't answer. Recheck steps 1 and 2, then unplug the board for 10 seconds and plug it back in.

---

## Install the iPhone app

### Step 7: Put NFCMP on your iPhone

1. Install [XcodeGen](https://github.com/yonaskolb/XcodeGen) (`brew install xcodegen`).
2. In `ios/project.yml`, change `DEVELOPMENT_TEAM` to your Apple Developer team ID and the bundle IDs (`com.orangeflow.nfcplayer` and `com.orangeflow.nfcplayer.share`) to your own. Then run `cd ios && xcodegen`.
3. Open `ios/NFCPlayer.xcodeproj` in Xcode, plug in your iPhone, pick it at the top of the window and press **▶ Run**.
4. The first time, turn on **Settings → Privacy & Security → Developer Mode** on the iPhone (it restarts), and trust your developer profile under **Settings → General → VPN & Device Management** if asked.

Searching needs no setup: the app gets movie data through NFCMP's TMDB relay ([`relay/`](relay/)), a small Cloudflare service at `nfcmp.pages.dev` that holds the TMDB key so the app doesn't carry one. If you change the app or ship your own build, [run your own relay](relay/README.md): it's free.

> [!IMPORTANT]
> Writing cards with the iPhone's own NFC needs the paid Apple Developer Program. A free Apple ID can't sign that capability. To build with one, remove the `entitlements` block from `ios/project.yml` and run `xcodegen`. **Write on player** still works, but the phone can't touch cards, and the app stops opening after 7 days.

---

## Set up the player

### Step 8: Connect it to your Wi-Fi and TV

Power the player (the Mac or a phone charger). On first launch, NFCMP opens **New player** by itself. To start it again later, use **⋯ → Set up a new player**.

<table>
<tr>
<td width="25%"><img src="docs/images/app-new-plug-in.png" alt="Plug in your player"></td>
<td width="25%"><img src="docs/images/app-new-join.png" alt="Join the player's Wi-Fi"></td>
<td width="25%"><img src="docs/images/app-new-wifi.png" alt="Pick your home Wi-Fi from the networks the player sees"></td>
<td width="25%"><img src="docs/images/app-new-tv-kind.png" alt="What kind of TV do you have?"></td>
</tr>
<tr>
<td><b>1.</b> Tap <b>Connect to the player</b>. The iPhone asks to join <b>NFC Movie Player</b>.</td>
<td><b>2.</b> If it can't join by itself, join it in Settings → Wi-Fi and come back.</td>
<td><b>3.</b> Pick your home Wi-Fi from the networks the player sees, and type its password. The player tests it before saving.</td>
<td><b>4.</b> The app finds the player on your Wi-Fi. Pick your kind of TV.</td>
</tr>
<tr>
<td><img src="docs/images/app-new-choose-tv.png" alt="The player lists the Google TVs on the Wi-Fi"></td>
<td><img src="docs/images/app-new-pair-code.png" alt="Type the code the TV shows"></td>
<td><img src="docs/images/app-new-ready.png" alt="Your player is ready"></td>
<td><img src="docs/images/app-settings.png" alt="Player settings: TV, pairing, media server"></td>
</tr>
<tr>
<td><b>5.</b> The player lists the TVs it finds. Tap yours, or enter its IP address under <b>Not listed?</b></td>
<td><b>6.</b> <b>Google TV only:</b> the TV shows a code. Type it to pair. Rokus need no pairing.</td>
<td><b>7.</b> Done.</td>
<td><b>Later:</b> <b>Player settings</b> (tap the <b>Online</b> badge) changes the TV, adds a media server, tests the TV or moves the player to another Wi-Fi.</td>
</tr>
</table>

- **Media server (optional):** **Player settings → Media server**. Choose Jellyfin or Plex and sign in with the account the TV's app uses. The player finds the server on your network by itself.
- **No iPhone app?** Joining **NFC Movie Player** from any phone opens a setup page that asks for the home Wi-Fi.
- **Wrong password:** the app says so and you try again. The player only saves a Wi-Fi it has joined.
- **The badge** on the home screen reads **Online** when the app can reach the player at `http://nfc-player.local/`. If it says **Offline**, check the phone is on the same Wi-Fi, or set the address under **⋯ → Player address**.

---

## Make your first card

### Step 9: Find the title

<table>
<tr>
<td width="33%"><img src="docs/images/app-home.png" alt="NFCMP home screen with the search box"></td>
<td width="33%"><img src="docs/images/app-results.png" alt="Search results: In your Jellyfin first, then everything else from TMDB"></td>
<td width="33%"><img src="docs/images/app-card-options.png" alt="Card options for Frozen: Your Jellyfin, Disney+, and Netflix marked Not in the US"></td>
</tr>
<tr>
<td><b>1.</b> Search for a movie, show or studio.</td>
<td><b>2.</b> Titles <b>in your Jellyfin</b> come first. A green check marks streaming results you also own.</td>
<td><b>3.</b> Pick a title to see every way to play it. Services that don't stream it in the US have no button.</td>
</tr>
</table>

- **From a streaming app:** share a title from Netflix, Disney+ and so on to NFCMP (or use **⋯ → Paste a share link**) to make a card from its link.

### Step 10: Write it to a card

<table>
<tr>
<td width="50%"><img src="docs/images/app-write-waiting.png" alt="Tap a card on the player"></td>
<td width="50%"><img src="docs/images/app-write-done.png" alt="Card ready"></td>
</tr>
<tr>
<td><b>1.</b> Tap <b>Write to card</b> and hold an NTAG215 card to the top of your iPhone. Or tap <b>Write on player</b>, then tap the card on the player and <b>hold it still for a second</b> (shown here).</td>
<td><b>2.</b> <b>Card ready.</b> The title is stored on the card.</td>
</tr>
</table>

- **Safe to pull away:** a card pulled away mid-write reads as blank, never half old and half new. Just try again.
- **Check a card:** the card icon at the top of the home screen reads a card with the iPhone and shows what's on it.

### Step 11: Play it

Tap the card on the player. The TV turns on and opens the title, usually within a few seconds.

> [!TIP]
> **Jellyfin shortcut, no phone needed:** with a media server set up, tap a **blank** card on the player, then start something in Jellyfin on the TV within 2 minutes. The card learns it. Tap any card to cancel.

> [!NOTE]
> **Netflix asks "Who's watching?":** pick your profile, then tap the card again. Netflix plays on the profile used last, so a Kids profile blocks mature titles.

---

## The housing and cartridges (optional)

<table>
<tr>
<td width="50%"><img src="docs/images/housing.png" alt="The player housing with a cartridge locked in its slot"></td>
<td width="50%"><img src="docs/images/housing-exploded.png" alt="The housing taken apart: base, deck with the latch sled, and lid"></td>
</tr>
<tr>
<td>The player with a cartridge locked in. Push a cartridge in and it locks with its tag over the reader; push again and it pops out.</td>
<td>Base (holds both boards), deck (slot floor and push-push latch) and lid, held together by four M3 screws.</td>
</tr>
</table>

<p align="center"><img src="docs/images/cartridge.png" alt="A cartridge: a 25 mm NTAG215 sticker is sealed inside, and a poster label goes in the recess on top" width="45%"></p>

The models are parametric OpenSCAD in [`hardware/`](hardware/), with STLs ready to print in `hardware/stl/`. Each cartridge seals a 25 mm NTAG215 sticker inside (pause the print to drop it in) and takes an Avery 5395 label on top. The app prints poster labels for them: a title's card options have **Add poster to label sheet**, and **⋯ → Label sheet** lays them out on a sheet.

[`hardware/README.md`](hardware/README.md) has the parts to buy (a spring and six screws), print settings, how the latch works, and board measurements.

> [!WARNING]
> The housing is an early version and still being refined.

---

## Updating the firmware

Once a player is on your Wi-Fi, update it without a cable:

```sh
cd NFCmp
git pull
firmware/update.sh            # or: firmware/update.sh 192.168.1.50
```

The player writes the new firmware to its spare app slot and restarts into it. Settings, TV pairing and the card list are kept. If the new firmware can't get back on the Wi-Fi, the player goes back to the previous one on its next restart.

> [!CAUTION]
> Updates aren't signed yet: anyone on your Wi-Fi can send the player firmware. Don't put a player on a network you don't trust.

To wipe a player and start over, erase it and flash again: `espflash erase-flash`, then `firmware/flash.sh`.

---

## What's on a card

<p align="center"><img src="docs/images/card-record.svg" alt="A card record: v1;svc=netflix;type=show;id=81591296;t=Nobody Wants This" width="100%"></p>

Each card holds one standard NDEF text record, so any NFC app on a phone can read it:

```text
v1;svc=netflix;type=show;id=81591296;t=Nobody Wants This
v1;svc=jellyfin;type=movie;id=183be3c815b9c0e6d1b9882e99439d72;t=Frozen
v1;svc=disney;type=movie;id=04c97b72-504b-47f2-9c6f-fe13d9aea82f;t=Frozen
```

| `svc` | Roku app ID | Google TV link |
| --- | --- | --- |
| `netflix` | 12 | `netflix.com/deeplink?…m=<id>` |
| `disney` | 291097 | `disneyplus.com/play/<id>` |
| `hulu` | 2285 | `hulu.com/watch/<id>` |
| `prime` | 13 | `primevideo.com/detail/<id>` |
| `appletv` | 551012 | `tv.apple.com/movie|show/<id>` |
| `max` | 61322 | `play.max.com/movie|show/<id>` |
| `youtube` | 837 | `youtube.com/watch?v=<id>` |
| `jellyfin` | 592369 | `nautilus://play/<id>` (see [What works today](#what-works-today)) |
| `plex` | 13535 | not yet |

Streaming IDs are the same everywhere, so those cards work on any player. Jellyfin item IDs belong to one server, so Jellyfin cards only play with that server.

The player also keeps a list of the cards it has seen. A card with no record of its own (written before cards carried records) plays from that list and gets its record written onto it.

---

## Troubleshooting

| Problem | Fix |
| --- | --- |
| `PN532 not found` in the log | Switches not on I2C (step 1), or SDA/SCL swapped or loose (step 2). Unplug for 10 seconds after fixing: a PN532 that hung can hold the I2C bus until it loses power. |
| The app can't join **NFC Movie Player** | Join it in Settings → Wi-Fi, then tap **I've joined it**. |
| The player never joins your Wi-Fi | Wrong password, or a 5 GHz-only network. Some mesh routers ignore a device for a few minutes after it restarts many times in a row; wait and it gets back on. |
| App says **Offline** | Phone and player must be on the same Wi-Fi. Open `http://nfc-player.local/` in Safari; if that fails, find the player's IP in your router and set it under **⋯ → Player address**. |
| The TV doesn't turn on (Google TV) | Turn the TV on once by hand and try again; the player learns its Wake-on-LAN address. Check **Player settings → Turn on the TV**. |
| Cards stop working on a Google TV after a TV reset | Pair again: **Player settings → Pairing**. |
| A card does nothing | It may be blank and no media server is set up: write a title to it from the app. |
| Netflix opens on its home screen | It showed "Who's watching?" first. Pick a profile and tap the card again. |
| No **Write to card** button | That service doesn't stream it in the US, or Wikidata has no ID for it. |
| The app won't open | Its signing ran out. Run it from Xcode again (step 7). |

The player's own page, `http://nfc-player.local/`, shows its TV and any sign-in or TV problem.

---

## Project layout

```text
NFCmp/
├── firmware/              Rust firmware for the ESP32-S3 (esp-idf-svc)
│   ├── flash.sh           Build and flash over USB
│   ├── update.sh          Build and update over Wi-Fi
│   ├── partitions.csv     Settings (NVS) + two app slots
│   └── src/
│       ├── main.rs        Start-up, Wi-Fi, the player's web page
│       ├── setup.rs       Setup mode: the player's own Wi-Fi and setup API
│       ├── api.rs         The app's API: TV, pairing, media server, status
│       ├── player.rs      What a tap does: play, write, learn
│       ├── card.rs        The card record (NDEF text) and NTAG reads/writes
│       ├── pn532.rs       PN532 driver over I2C
│       ├── tv.rs          Plays a card on the chosen TV
│       ├── roku.rs        Roku: discovery, power, deep links
│       ├── googletv.rs    Google TV: discovery, pairing, remote, Wake-on-LAN
│       ├── servers.rs     Jellyfin/Plex: discovery, sign-in, search, now playing
│       ├── update.rs      Firmware updates over Wi-Fi
│       └── …              config, settings, http, web helpers
├── ios/                   NFCMP iPhone app (SwiftUI, XcodeGen)
│   ├── NFCPlayer/         The app
│   ├── NFCPlayerShare/    Share extension: make a card from a streaming link
│   └── NFCPlayerUITests/  Walkthroughs that take this README's screenshots
├── relay/                 TMDB relay (Cloudflare, nfcmp.pages.dev): holds the TMDB key
├── hardware/              OpenSCAD housing and cartridge, STLs
├── wiring/                Wiring diagram
└── docs/images/           Pictures for this README
```

The player's HTTP API (all JSON, at `http://nfc-player.local/`): `GET /api/status`, `GET /api/tvs`, `POST /api/tv`, `POST /api/tv/test`, `POST /api/pair/start|finish|cancel`, `POST /api/server`, `GET /library?q=`, `GET|POST /write`, `POST /api/wifi`, `POST /api/update`; in setup mode, `GET /api/setup` and `GET|POST /api/setup/wifi`. Nothing in it is iPhone-specific, so an Android app could use it as is.

---

## What's next

- **Cards that follow titles between services.** Cards would carry the title's TMDB ID. The player would check your own server first, then which of your streaming services has the title now, and rewrite the card when it moves.
- **Samsung TVs.**
- **A cartridge switch,** so the player plays when a cartridge locks and can pause or go home when it's ejected.
- **Signed firmware updates,** checked against GitHub releases from the app.
- **An Android app,** using the same player API.

---

## Credits and license

- This product uses the TMDB API but is not endorsed or certified by TMDB. Movie and show data from [TMDB](https://www.themoviedb.org).
- Where-to-watch data from [JustWatch](https://www.justwatch.com), through TMDB.
- Streaming IDs from [Wikidata](https://www.wikidata.org).
- The Google TV remote protocol's message layouts come from the [androidtvremote2](https://github.com/tronikos/androidtvremote2) project.
- Built with [esp-idf-svc](https://github.com/esp-rs/esp-idf-svc) on Espressif's ESP-IDF.
- ESP32-S3 pin positions from [CircuitState's pinout](https://www.circuitstate.com/pinouts/waveshare-esp32-s3-dev-kit-nxr8-wi-fi-development-board-pinout-diagram-arduino-reference/).

Licensed under the [Apache License, Version 2.0](LICENSE).
