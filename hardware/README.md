# NFCMP player housing and cartridges

> [!WARNING]
> Early version, still being refined. Board sizes and the PN532's holes are measured, and the base has been printed and fitted with the boards.

Two OpenSCAD files, both written for MakerWorld's customizer (Parametric Model Maker):

- `nfcmp_cartridge.scad`: a movie cartridge, 68 × 96 × 9 mm. A 25 mm NTAG215 sticker is sealed inside 0.6 mm above the bottom (pause the print to add it), or goes in an open pocket underneath. An Avery 5395 name-badge label (2⅓ × 3⅜ in) goes in the recess on top. Optional text on the spine.
- `nfcmp_player.scad`: the player. The ESP32-S3 and PN532 sit under a front-loading slot. Push a cartridge in and it locks with the tag over the reader. Push it again and it pops out 15 mm.

## Parts to buy

| Part | Notes |
| --- | --- |
| Compression spring, 5 mm OD × 30 mm, 0.5 mm wire | [uxcell 50-pack, 5 mm × 30 mm](https://www.amazon.com/s?k=uxcell+304+stainless+compression+spring+0.5mm+5mm+OD+30mm) (304 stainless). The housing squeezes it to 9.5 mm at full push (`spring_min`); its solid length is about 7.5 mm. It must fit over the 3 mm pins. |
| 4 × M3 × 25 mm flat-head screws | Down through the lid and deck into the base's columns (self-tapping, or machine screws cut their own thread in the plastic). |
| 2 × M2.5 × 6 mm self-tapping screws | For the PN532, which has only two mounting holes. The ESP32 board sits in a cradle and needs no screws. |
| NTAG215 stickers, 25 mm round | One per cartridge. |
| Avery 5395 labels | Or any 59 × 86 mm label. |

## Printing

All parts print flat as exported, with no slicer supports. The two spring pins (on the deck's back wall and the sled's back) stick out sideways, so each has a snap-off column built in under it, with a one-layer gap: break the deck's off at its thin neck, and lift the sled's off the bed. Turn them off with `print_supports = false`. PETG is best for the **deck**: the latch peg sits on a thin tongue that flexes every time a cartridge goes in. PLA is fine for everything else.

| Part (`part =`) | Notes |
| --- | --- |
| `latch_test` | **Print this first** with the `sled`. It's only the latch corner of the deck. Put the spring on its pins, push the sled in and let go: it should lock, then come out on the next push. Hold the sled down with a finger (the lid does this in the real thing). |
| `base` | Boards go in here. |
| `deck` | Slot floor and walls, latch peg. |
| `lid` | Printed upside down, logo on the bed. |
| `sled` | Printed upside down so the track is on top. PETG: its hook arm is 0.6 mm thick and flexes on every eject. 0.12 mm layers help the track's ramps. |
| cartridge | Bottom down. The tag is sealed inside: in Bambu Studio, right-click the first layer above 1.0 mm on the layer slider and choose **Add pause**. When it pauses, press the sticker into the round pocket (adhesive side down, flat, no bubbles) and resume. For a tag you can swap later, set `tag_mode = "bottom"` (open pocket underneath). Change the filament color at the label recess (8.6 mm) for a two-color look. |

## How the latch works

The sled slides in the bay to the right of the slot. Its tab reaches into the slot, and the cartridge's back edge pushes it. A peg on a springy tongue in the deck floor rides in a heart-shaped track under the sled. The track's floor ramps up and then drops at each corner, so the peg can only go round one way:

The sled also holds the cartridge. A springy arm on its left side has a tooth that reaches through the slot's right wall into a notch in the cartridge's side. A ramp holds the arm open while the sled is at rest, so the cartridge slides in and lifts out freely. As soon as the sled moves in, the arm springs shut and the tooth drops into the notch. While it's locked, pulling on the cartridge pulls on the tooth, the tooth pulls on the sled, and the peg in its notch holds the sled. Only a second push gets it out.

1. **Rest:** the cartridge sticks out 27 mm.
2. **Push in 18 mm, let go:** the peg drops into the notch and the sled stays at 15 mm. The cartridge sticks out 12 mm, with its tag over the PN532.
3. **Push in again, let go:** the peg takes the other side of the loop, and the spring sends the sled and cartridge back out.

`latch_w`, `track_deep`, `track_shallow`, `peg_h` and `tongue_w` tune it. If the peg skips the notch, raise `peg_h` by 0.2 mm for more downward force. If it sticks, lower it.

## Board sizes

Measured on the boards this was built with (set them in the customizer if yours differ):

- **PN532 (red AITRIP/Elechouse V3):** 42.9 × 40.6 mm (`pn_x` along the 8-pin header, `pn_y` along the I2C pins). It has only two mounting holes, at opposite corners inside the antenna loop, 3 mm holes centred 7.5 mm from the edges (`pn_hole_in`). The base has screw posts under those two holes and plain support posts at the other two corners. Fit it components up, with the 8-pin header at the back and the I2C pins on the left. The DIP switch is the tallest part (2.4 mm above the board), inside the 4 mm gap under the deck (`pn_gap`). The right-angle I2C header that comes fitted is 10 mm tall, too tall to fit: clip its pins near the board, pull off the plastic strip and solder the wires to the stubs or pads, keeping them flat.
- **ESP32-S3-DEV-KIT-N16R8:** 63.8 × 25.4 mm (`es_x`, `es_y`), USB-C centred on the end (`usb_off` 0). No header pins: solder the four wires straight onto both boards (3V3, GND, SDA → GPIO 8, SCL → GPIO 9). That keeps the base 12 mm tall inside (`cavity_h`), with 3 mm under the ESP32 (`es_under`), and soldered wires can't shake loose when a cartridge clicks in. For header pins and jumper plugs instead, set `es_under = 15` and `cavity_h = 22` (the housing gets 10 mm taller).

The PN532 sits under the middle of the cartridge, 6 mm below the tag (`pn_gap` + `deck_t`).

## Firmware notes

A locked cartridge stays on the reader. `TapReader` reports it once, so it plays once. Ejecting doesn't stop playback yet. Planned: a lever microswitch the sled closes when the cartridge locks, so the player plays only once it's locked and can pause, go home or turn the TV off on eject.
