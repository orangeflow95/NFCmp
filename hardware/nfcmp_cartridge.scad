// NFCMP movie cartridge
// Holds a 25 mm NTAG215 sticker and an Avery 5395 (2-1/3 x 3-3/8 in)
// label on top. Fits nfcmp_player.scad. Print bottom-down, no supports.
// With tag_mode = "embedded" the tag is sealed inside: add a pause in the
// slicer at the top of the pocket (1.0 mm by default), press the sticker
// into the pocket, and resume.

/* [Label] */
// Label width (Avery 5395: 59.3 mm)
label_w = 59.3;
// Label length (Avery 5395: 85.7 mm)
label_l = 85.7;
// Label corner radius
label_r = 3.2;
// Recess depth for the label
label_depth = 0.4;
// Extra room around the label
label_clear = 0.5;

/* [NFC tag] */
// embedded: pause the print, stick the tag down, print over it (sealed in).
// bottom: an open pocket underneath, stick the tag in after printing.
tag_mode = "embedded"; // [embedded, bottom]
// Tag diameter (round sticker)
tag_d = 25;
// Pocket depth (sticker thickness plus a little; keep it a multiple of your layer height)
tag_depth = 0.4;
// Embedded: plastic under the tag (keep it a multiple of your layer height)
tag_floor = 0.6;

/* [Spine] */
// Text on the spine (the end you hold); leave blank for grip ridges only
spine_text = "";
spine_font = "Liberation Sans:style=Bold";
spine_size = 4.5;

/* [Cartridge] (must match the player) */
cart_w = 68;
cart_l = 96;
cart_t = 9;
corner_r = 3;
edge_chamfer = 0.8;
// Orientation groove in the left side, for the rib on the player's slot wall.
// Its top is a 45 degree slope, so it prints without bridging or supports.
key_floor = 1.5;   // groove bottom, above the cartridge's bottom
key_depth = 2;     // into the side
key_height = 4;    // groove height at its back wall
// Notch in the right side, near the leading edge, for the player's hook tooth
// (holds the cartridge while it's locked). Its top is a 45 degree slope.
notch_from_back = 20.5; // start, measured from the leading edge
notch_len = 4;
notch_depth = 2;
notch_floor = 2.5;
notch_top = 6;          // at the notch's back wall

/* [Hidden] */
$fn = 64;
eps = 0.01;
// Label sits this far from the leading (back) edge; the rest of the
// border is left at the spine for grip ridges.
label_lead = 2.5;

module rrect(w, l, r, h) {
    linear_extrude(h)
        offset(r) offset(-r) square([w, l]);
}

module body() {
    // Rounded vertical corners, chamfered top and bottom edges.
    hull() {
        translate([edge_chamfer, edge_chamfer, 0])
            rrect(cart_w - 2*edge_chamfer, cart_l - 2*edge_chamfer, corner_r - edge_chamfer, cart_t);
        translate([0, 0, edge_chamfer])
            rrect(cart_w, cart_l, corner_r, cart_t - 2*edge_chamfer);
    }
}

// Local frame: x across, y from the spine (0) to the leading edge (cart_l),
// z up. The label reads with its top at the leading edge.
module cartridge() {
    lw = label_w + 2*label_clear;
    ll = label_l + 2*label_clear;
    difference() {
        body();
        // label recess
        translate([(cart_w - lw)/2, cart_l - label_lead - ll, cart_t - label_depth])
            rrect(lw, ll, label_r + label_clear, label_depth + eps);
        // tag pocket, centered on the cartridge
        if (tag_mode == "embedded")
            translate([cart_w/2, cart_l/2, tag_floor])
                cylinder(d = tag_d + 0.8, h = tag_depth);
        else
            translate([cart_w/2, cart_l/2, -eps])
                cylinder(d = tag_d + 0.8, h = tag_depth + eps);
        // orientation groove in the left side, open at both ends
        translate([0, cart_l + eps, 0]) rotate([90, 0, 0])
            linear_extrude(cart_l + 2*eps)
                polygon([[-eps, key_floor], [key_depth, key_floor], [key_depth, key_floor + key_height],
                         [-eps, key_floor + key_height + key_depth + eps]]);
        // hook notch in the right side
        translate([cart_w, cart_l - notch_from_back - notch_len, 0]) rotate([90, 0, 0]) mirror([0, 0, 1])
            linear_extrude(notch_len)
                polygon([[eps, notch_floor], [-notch_depth, notch_floor], [-notch_depth, notch_top],
                         [eps, notch_top + notch_depth + eps]]);
        // grip ridges on the top border at the spine
        spine_border = cart_l - label_lead - ll;
        for (i = [0 : 2])
            translate([cart_w/2 - 20, 1.6 + i * (spine_border - 2.4) / 3, cart_t - 0.6])
                cube([40, 1.0, 0.6 + eps]);
        // spine text
        if (spine_text != "")
            translate([cart_w/2, 0.6, cart_t/2])
                rotate([90, 0, 0])
                    linear_extrude(0.6 + eps)
                        text(spine_text, size = spine_size, font = spine_font,
                             halign = "center", valign = "center");
    }
}

if (tag_mode == "embedded")
    echo(str("Pause the print when it reaches ", tag_floor + tag_depth,
             " mm: in Bambu Studio, add a pause on the first layer above ", tag_floor + tag_depth, " mm."));

cartridge();
