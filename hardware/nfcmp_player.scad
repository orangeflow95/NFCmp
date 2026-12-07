// NFCMP player housing
// Waveshare ESP32-S3-DEV-KIT-N16R8 + PN532 V3 (I2C) with a front-loading
// cartridge slot: push the cartridge in and it locks, push again and it ejects.
// The latch is printed: a heart-shaped track under the sled and a springy peg
// in the deck floor. Needs one compression spring and 4 M3 x 25 flat-head screws.
//
// Parts (print each flat as exported, no supports):
//   base  - bottom shell, holds the boards
//   deck  - slot floor, side walls, latch peg
//   lid   - top plate
//   sled  - latch carriage (exported upside down so the track is on top)
//   latch_test - just the latch corner of the deck, to try the sled and
//                spring in a short print before printing the whole deck

/* [Part] */
part = "assembly"; // [assembly, base, deck, lid, sled, latch_test, plate]

/* [Cartridge] (match nfcmp_cartridge.scad) */
cart_w = 68;
cart_l = 96;
cart_t = 9;
// Clearance per side between cartridge and slot
cart_clear = 0.6;
// How far a locked cartridge sticks out of the front
cart_out = 12;
// How much further it comes out when ejected (latch travel)
eject = 15;
// Orientation rib on the slot's left wall (fits the cartridge's side groove)
rib_depth = 2;     // out from the wall
rib_z = 1.5;       // bottom of the rib at the wall, above the slot floor
rib_top = 5;       // top of the rib, above the slot floor

/* [PN532 board] measure yours */
// Along the 8-pin header (measured: 42.89)
pn_x = 42.9;
// Along the 4-pin I2C header (measured: 40.61)
pn_y = 40.6;
pn_t = 1.6;
// Mounting hole centre distance from the board edges (inside the antenna loop).
// The board has two holes, at opposite corners; the other two corners get plain
// support posts. Fitted with the 8-pin header at the back, I2C pins on the left.
pn_hole_in = 7.5;   // measured: hole edge 6 mm from the side, 3 mm hole
// Screw pilot hole (M2.5 self-tapping: 2.2)
pn_pilot = 2.2;
// Clearance between the board's top and the deck. The DIP switch is the tallest
// part (measured 4 mm from the board's back, 2.4 above its top) once the
// right-angle header is removed and the wires are soldered on. Keeping the header
// needs about 10 (taller housing, tag 12 mm from the reader instead of 6).
pn_gap = 4;

/* [ESP32 board] measure yours */
es_x = 25.4;   // measured 25.37
es_y = 63.8;   // measured 63.74
es_t = 1.6;
// Room under the board: 3 mm for wires soldered straight on (no header pins).
// With header pins and jumper plugs, use 15 and raise cavity_h to 22.
es_under = 3;
// USB-C opening: offset from board center, size
usb_off = 0;
usb_w = 12;
usb_h = 7;

/* [Spring] */
// Compressed length at full push. Must stay above the spring's solid length.
// uxcell 5 x 30 mm, 0.5 mm wire (about 14 coils, solid near 7.5 mm): 9.5 mm.
// The shorter this is, the more preload the spring has at rest, which it needs
// to open the hook arm at the end of an eject.
spring_min = 9.5;
spring_pin_d = 3;

/* [Housing] */
wall = 2.5;
wall_left = 6;
divider = 2;
bay_w = 14;
base_plate = 2;
cavity_h = 12;    // inside height of the base; 12 suits soldered wires, 22 for jumper plugs
deck_t = 2;
lid_t = 2.5;
screw_d = 3.4;   // clearance in lid and deck
screw_pilot = 2.6; // M3 self-tapping into the base columns
screw_bite = 11;   // pilot depth in the base
screw_head_d = 6.2;

/* [Latch] */
// Sideways offset of the track's two channels
latch_w = 2.5;
// Peg diameter and track width
peg_d = 1.6;
track_w = 2.2;
// Track depths (deep after each drop, shallow at the end of each ramp)
track_deep = 2.4;
track_shallow = 1.0;
// Peg height above the deck (a bit more than track_deep: preload)
peg_h = 2.8;
// Flexure tongue in the deck floor that carries the peg
tongue_w = 1.8;
tongue_l = 30;

/* [Cartridge hook] */
// Springy arm on the sled with a tooth that holds the cartridge while it's locked
finger_t = 0.6;     // arm thickness (sideways flex): thin enough that the spring can open it
finger_len = 20;    // arm length
tooth_len = 3;      // along the slot
tooth_depth = 1.5;  // how far the tooth reaches into the cartridge's notch
tooth_z = 3;        // tooth bottom above the slot floor
ramp_angle = 30;    // release ramp on the divider (shallow = easier to open)
// Track and peg sit this far right of the sled's center, to make room for the arm
track_x = 1.5;

/* [Supports] */
// Snap-off columns under the two spring pins, which stick out sideways
print_supports = true;
// Air gap between a column and its pin (one layer)
support_gap = 0.2;

/* [Hidden] */
$fn = 48;
eps = 0.01;
clr = 0.3;

// ---- derived layout (x across, y front to back, z up; front face at y=0)
slot_w = cart_w + 2*cart_clear;
slot_h = cart_t + 1.2;
x_slot0 = wall_left;
x_slot1 = x_slot0 + slot_w;
x_bay0 = x_slot1 + divider;
x_bay1 = x_bay0 + bay_w;
W = x_bay1 + wall;
xb_c = (x_bay0 + x_bay1) / 2;

z_base = base_plate + cavity_h;       // top of base = bottom of deck
z_floor = z_base + deck_t;           // slot floor
z_roof = z_floor + slot_h;           // underside of lid
H = z_roof + lid_t;

latch_u = eject;                     // sled travel at the latch point
node_u = eject + 3;                  // track ends (C, E)
peg_r = peg_d/2;
track_r = track_w/2;
full_u = node_u + track_r - peg_r - 0.05; // hard stop at full push
tab_t = 5;
y_tab0 = cart_l - cart_out - latch_u; // tab face (cartridge's back) at rest
sled_front = 30;                     // sled body ahead of the tab face
peg_off = 6;                         // peg sits this far ahead of the tab face at rest
y_peg = y_tab0 - peg_off;
y_in = y_tab0 + tab_t + full_u + spring_min; // inside of back wall
D = y_in + wall;

// hook: arm along the sled's left side, tooth at its front end
hook_root = -4;                          // sled-local y where the arm joins the body
hook_tip = hook_root - finger_len;       // front end of the arm (and of the tooth)
x_tooth_tip = x_slot0 + cart_clear + cart_w - tooth_depth;  // engaged
retract = tooth_depth + 0.3;             // sideways travel to clear the cartridge
bump_h = clr + retract;                  // release ramp height off the divider
bump_y0 = y_tab0 + hook_tip - 0.5;       // ramp's flat starts just ahead of the arm at rest
bump_y1 = bump_y0 + 2.5;
bump_y2 = bump_y1 + bump_h / tan(ramp_angle);
x_peg = xb_c + track_x;

// cartridge position when locked
cart_x0 = x_slot0 + cart_clear;
cart_y0 = -cart_out;
tag_c = [cart_x0 + cart_w/2, cart_y0 + cart_l/2];

// boards
pn_z1 = z_base - pn_gap;             // board top
pn_z0 = pn_z1 - pn_t;
es_x0 = W - wall - es_x - 0.5;
es_y0 = y_in - es_y;
es_z0 = base_plate + es_under;
es_z1 = es_z0 + es_t;

// screws: front-left in the thick left wall, front-right in the bay's stop
// block, two at the back behind the cartridge
screws = [[wall_left/2, 7], [xb_c, 10], [10, y_in - 4], [60, y_in - 4]];

echo(str("Housing ", W, " x ", D + cart_out, " (with cartridge) x ", H, " mm; depth without cartridge ", D));
echo(str("PN532 top to tag: ", pn_gap + deck_t, " mm"));

// ---------------------------------------------------------------- base
module base() {
    difference() {
        union() {
            difference() {
                cube([W, D, z_base]);
                translate([wall, wall, base_plate]) cube([W - 2*wall, D - 2*wall, cavity_h + eps]);
            }
            // thick left wall
            cube([wall_left, D, z_base]);
            // screw columns
            for (s = screws) translate([s[0], s[1], 0]) cylinder(d = 7, h = z_base);
            // PN532 standoffs
            for (p = pn_posts()) translate([p[0], p[1], 0]) cylinder(d = 6, h = pn_z0);
            // ESP32 cradle: blocks under both ends, posts at the corners
            for (yy = [es_y0, es_y0 + es_y - 4])
                translate([es_x0, yy, 0]) cube([es_x, 4, es_z0]);
            for (xx = [es_x0 - 1.2, es_x0 + es_x + 0.2], yy = [es_y0, es_y0 + es_y - 4])
                translate([xx, yy, 0]) cube([1, 4, es_z1 + 1]);
        }
        for (s = screws) translate([s[0], s[1], z_base - screw_bite]) cylinder(d = screw_pilot, h = screw_bite + eps);
        for (p = pn_holes()) translate([p[0], p[1], base_plate]) cylinder(d = pn_pilot, h = pn_z0);
        // USB-C
        translate([es_x0 + es_x/2 + usb_off - usb_w/2, y_in - eps, es_z1 + 1.6 - usb_h/2])
            cube([usb_w, wall + 2*eps, usb_h]);
        // feet recesses (optional rubber feet)
        for (fx = [12, W - 12], fy = [12, D - 12])
            translate([fx, fy, -eps]) cylinder(d = 10.5, h = 0.6);
    }
}

// Seen from above with the 8-pin header at the back: holes at back left and front right
function pn_posts() = [for (dx = [-1, 1], dy = [-1, 1])
    [tag_c[0] + dx*(pn_x/2 - pn_hole_in), tag_c[1] + dy*(pn_y/2 - pn_hole_in)]];
function pn_holes() = [for (dx = [-1, 1]) [tag_c[0] + dx*(pn_x/2 - pn_hole_in), tag_c[1] - dx*(pn_y/2 - pn_hole_in)]];

// ---------------------------------------------------------------- deck
module deck(supports = print_supports) {
    difference() {
        union() {
            // floor
            translate([0, 0, z_base]) cube([W, D, deck_t]);
            // left wall
            translate([0, 0, z_floor]) cube([wall_left, D, slot_h]);
            // right wall
            translate([x_bay1, 0, z_floor]) cube([wall, D, slot_h]);
            // back wall
            translate([0, y_in, z_floor]) cube([W, wall, slot_h]);
            // divider: full height ahead of the hook's travel, then a low wall
            // under the tooth's path, ending before the tab's travel
            translate([x_slot1, 0, z_floor]) cube([divider, bump_y0, slot_h]);
            translate([x_slot1, 0, z_floor]) cube([divider, y_tab0 - 0.5, tooth_z - 0.5]);
            // release ramp: holds the hook open while the sled is at rest
            translate([0, 0, z_floor]) linear_extrude(tooth_z - 0.5)
                polygon([[x_bay0 - eps, bump_y0], [x_bay0 + bump_h, bump_y0], [x_bay0 + bump_h, bump_y1],
                         [x_bay0 - eps, bump_y2]]);
            // bay stop block (sled's front stop at rest)
            translate([x_bay0, 0, z_floor]) cube([bay_w, y_tab0 - sled_front, slot_h]);
            // tab's back stop at full push
            translate([x_slot1 - 9, y_tab0 + tab_t + full_u, z_floor])
                cube([x_bay0 - (x_slot1 - 9), y_in - (y_tab0 + tab_t + full_u), slot_h]);
            // orientation rib, with a 45 degree underside so the deck prints without supports
            translate([x_slot0 - eps, y_tab0 + 10, z_floor]) rotate([90, 0, 0])
                linear_extrude(y_tab0 + 10)
                    polygon([[0, rib_z], [rib_depth, rib_z + rib_depth], [rib_depth, rib_top], [0, rib_top]]);
            // screw columns at the back
            for (s = [screws[2], screws[3]]) translate([s[0], s[1], z_floor]) cylinder(d = 7, h = slot_h);
            // spring pin on the back wall
            translate([xb_c, y_in + eps, z_floor + slot_h/2]) rotate([90, 0, 0]) cylinder(d = spring_pin_d, h = 4);
        }
        for (s = screws) translate([s[0], s[1], z_base - eps]) cylinder(d = screw_d, h = slot_h + deck_t + 2*eps);
        // entry chamfer on the floor
        translate([x_slot0, 0, z_floor]) rotate([45, 0, 0]) cube([slot_w, 1.2, 1.2], center = false);
        // tongue cutout
        translate([0, 0, z_base - eps]) linear_extrude(deck_t + 2*eps) tongue_gap();
    }
    // snap-off column under the spring pin, on a thin neck so it breaks at the floor
    if (supports)
        translate([xb_c, y_in - 2.1, z_floor])
            snap_column(slot_h/2 - spring_pin_d/2 - support_gap, 2.6, neck = true);
    // peg, with a small chamfer: enough to slide up the ramps, too small
    // to climb the drops
    translate([x_peg, y_peg, z_floor - eps]) cylinder(d = peg_d, h = peg_h - 0.25 + eps);
    translate([x_peg, y_peg, z_floor + peg_h - 0.25]) cylinder(d1 = peg_d, d2 = peg_d - 0.5, h = 0.25);
}

// Gap around the tongue: narrow at the root, wide at the tip so the peg can
// swing latch_w to either side.
module tongue_gap() {
    tip = y_peg - 2.5;
    root = y_peg + tongue_l;
    difference() {
        polygon([
            [x_peg - tongue_w/2 - 0.6, root],
            [x_peg + tongue_w/2 + 0.6, root],
            [x_peg + tongue_w/2 + latch_w + 1.2, tip],
            [x_peg - tongue_w/2 - latch_w - 1.2, tip],
        ]);
        // the tongue itself, with a pad under the peg
        translate([x_peg - tongue_w/2, y_peg]) square([tongue_w, tongue_l + eps]);
        translate([x_peg, y_peg]) circle(d = peg_d + 1.4);
    }
}

// A support column for a sideways pin: 1.6 mm wide, `len` long (along y),
// `h` tall, centered on x = 0, y = 0. With neck, its first 0.6 mm is only
// 0.5 mm wide so it snaps off cleanly where it meets the part.
module snap_column(h, len, neck = false) {
    n = neck ? 0.6 : 0;
    if (neck) translate([-0.25, -len/2, 0]) cube([0.5, len, n + eps]);
    translate([-0.8, -len/2, n]) cube([1.6, len, h - n]);
}

// ---------------------------------------------------------------- lid
module lid() {
    // guide rail for the sled, in the groove on its top
    translate([xb_c - 0.6, y_tab0 - sled_front, z_roof - 1.5]) cube([1.2, y_in - (y_tab0 - sled_front), 1.5 + eps]);
    difference() {
        translate([0, 0, z_roof]) cube([W, D, lid_t]);
        for (s = screws) translate([s[0], s[1], z_roof - eps]) {
            cylinder(d = screw_d, h = lid_t + 2*eps);
            // countersink for flat-head screws
            translate([0, 0, lid_t - (screw_head_d - screw_d)/2 + eps]) cylinder(d1 = screw_d, d2 = screw_head_d, h = (screw_head_d - screw_d)/2);
        }
        // slot mouth chamfer
        translate([x_slot0, 0, z_roof]) rotate([45, 0, 0]) cube([slot_w, 1.2, 1.2]);
        // logo
        translate([W/2, D/2 + 10, H - 0.6]) linear_extrude(0.6 + eps)
            text("NFCMP", size = 9, font = "Liberation Sans:style=Bold", halign = "center", valign = "center");
    }
}

// ---------------------------------------------------------------- sled
// Local frame: y = 0 at the tab face, z = 0 at the sled's bottom.
sled_x = bay_w - 2*clr;
sled_h = slot_h - clr;
tab_reach = 6;                                  // how far the tab reaches into the slot
tab_x = x_bay0 + clr - (x_slot1 - tab_reach);

module sled_local(hook_shift = 0) {
    L = -sled_x/2;                 // left face
    union() {
        difference() {
            union() {
                translate([L, -sled_front, 0]) cube([sled_x, sled_front + tab_t, sled_h]);
                // tab into the slot
                translate([L - tab_x, 0, 0.5]) cube([tab_x + 1, tab_t, sled_h - 0.5]);
                // spring pin
                translate([0, tab_t - eps, sled_h/2]) rotate([-90, 0, 0]) cylinder(d = spring_pin_d, h = 3);
            }
            translate([track_x, 0, -eps]) track();
            // front corner cut back so it passes the release ramp
            translate([L - eps, -sled_front - eps, -eps]) cube([bump_h + 0.5 + eps, sled_front + hook_tip + eps, sled_h + 2*eps]);
            // gap that frees the hook arm
            translate([L + finger_t, hook_tip - eps, -eps]) cube([retract + 0.2, finger_len + eps, sled_h + 2*eps]);
            // the arm itself is added back below (so it can be shown bent open)
            translate([L - eps, hook_tip - eps, -eps]) cube([finger_t + 2*eps, finger_len + eps, sled_h + 2*eps]);
            // groove for the lid's guide rail
            translate([-0.8, -sled_front - eps, sled_h - 1.8]) cube([1.6, sled_front + tab_t + 2*eps, 1.8 + eps]);
        }
        translate([hook_shift, 0, 0]) {
            // the arm, with a chamfer on its front corner where it meets the ramp
            difference() {
                translate([L, hook_tip, 0]) cube([finger_t, finger_len + eps, sled_h]);
                translate([L, hook_tip, -eps]) rotate([0, 0, 45]) cube([0.6, 0.6, sled_h + 2*eps]);
            }
            // tooth: reaches into the cartridge's notch; its top is a 45 degree slope
            // so it prints upside down without support
            reach = (xb_c + L) - x_tooth_tip;
            translate([0, hook_tip + tooth_len, 0]) rotate([90, 0, 0]) linear_extrude(tooth_len)
                polygon([[L + finger_t, tooth_z], [L - reach, tooth_z], [L - reach, sled_h - reach], [L + finger_t, sled_h]]);
        }
    }
}

// Track in (x, u) space, where u is how far the sled is pushed in.
// The peg sits at local y = -peg_off - u.
//   A (rest) -> C (full push, right) -> D (locked) -> E (full push, left) -> A
// Every segment ramps from deep to shallow and drops into the next node,
// so the peg can only go round one way.
function tp(p) = [p[0], -peg_off - p[1]];
A = [latch_w, 0];
C = [latch_w, node_u];
Dn = [0, latch_u];
E = [-latch_w, node_u];
M = [-latch_w, 8];

module ramp(pts, d0, d1, n = 16) {
    // polyline with depth going linearly from d0 to d1 by length
    lens = [for (i = [0 : len(pts) - 2]) norm(pts[i+1] - pts[i])];
    total = csum(lens, len(lens));
    samples = [for (i = [0 : len(pts) - 2], k = [0 : n - 1])
        let(t = k / n, p = pts[i] + (pts[i+1] - pts[i]) * t,
            s = csum(lens, i) + lens[i] * t)
        [p, d0 + (d1 - d0) * s / total]];
    last = [pts[len(pts) - 1], d1];
    all = concat(samples, [last]);
    for (i = [0 : len(all) - 2])
        hull() {
            translate(tp(all[i][0])) cylinder(r = track_r, h = all[i][1] + eps);
            translate(tp(all[i+1][0])) cylinder(r = track_r, h = all[i+1][1] + eps);
        }
}

// sum of the first n entries
function csum(v, n) = n <= 0 ? 0 : v[n-1] + csum(v, n-1);

module track() {
    ramp([A, C], track_deep, track_shallow);
    ramp([C, Dn], track_deep, track_shallow);
    ramp([Dn, E], track_deep, track_shallow);
    ramp([E, M, A], track_deep, track_shallow);
    for (p = [A, C, Dn, E]) translate(tp(p)) cylinder(r = track_r, h = track_deep + eps);
}

// The sled as printed (upside down): a column under its spring pin, standing
// on the bed, which lifts away after printing.
module sled_print() {
    sled_local();
    if (print_supports)
        translate([0, tab_t + 1.75, sled_h/2 + spring_pin_d/2 + support_gap])
            snap_column(sled_h/2 - spring_pin_d/2 - support_gap, 2.5);
}

// How far the release ramp bends the arm open at sled travel u (for drawing)
function ramp_x(y) = y <= bump_y1 ? x_bay0 + bump_h
    : y >= bump_y2 ? x_bay0 : x_bay0 + bump_h * (bump_y2 - y) / (bump_y2 - bump_y1);
function hook_open(u) = max(0, ramp_x(y_tab0 + u + hook_tip) - (x_bay0 + clr));

module sled_at(u, bent = false) {
    translate([xb_c, y_tab0 + u, z_floor]) sled_local(bent ? hook_open(u) : 0);
}

// ---------------------------------------------------------------- views
module cartridge_ghost() {
    %translate([cart_x0, cart_y0, z_floor]) cube([cart_w, cart_l, cart_t]);
}

if (part == "assembly") {
    base();
    deck(supports = false);
    sled_at(latch_u);
    translate([0, 0, 8]) lid();
    cartridge_ghost();
} else if (part == "base") {
    base();
} else if (part == "deck") {
    translate([0, 0, -z_base]) deck();
} else if (part == "lid") {
    translate([0, D, H]) rotate([180, 0, 0]) lid();
} else if (part == "sled") {
    translate([0, 0, sled_h]) rotate([180, 0, 0]) sled_print();
} else if (part == "latch_test") {
    x0 = x_slot1 - 10;
    y0 = y_tab0 - sled_front - 8;
    translate([-x0, -y0, -z_base]) intersection() {
        deck();
        translate([x0, y0, 0]) cube([W - x0, D - y0, H]);
    }
} else if (part == "plate") {
    base();
    translate([W + 10, 0, -z_base]) deck();
    translate([0, 2*D + 10, H]) rotate([180, 0, 0]) lid();
    translate([2*W + 30, 40, sled_h]) rotate([180, 0, 0]) sled_print();
}
