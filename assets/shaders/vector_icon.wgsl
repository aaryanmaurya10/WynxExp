struct Globals {
    screen_size: vec2<f32>,
    anim_time: f32,
    border_glow_strength: f32,
    border_glow_a: vec4<f32>,
    border_glow_b: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> u_globals: Globals;

struct VectorIconInstance {
    @location(0) rect: vec4<f32>,   // x, y, w, h
    @location(1) color: vec4<f32>,  // r, g, b, a
    @location(2) params: vec4<f32>, // kind_id, stroke_px, 0, 0
};

struct VertexOutput {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,       // -0.5 .. +0.5 centered normalized space
    @location(1) box_size: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) params: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32, inst: VectorIconInstance) -> VertexOutput {
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 1.0),
    );
    let c = corners[vid];
    let pad = 1.0;
    let pos = inst.rect.xy - vec2<f32>(pad, pad) + c * (inst.rect.zw + vec2<f32>(pad * 2.0, pad * 2.0));
    let ndc = vec2<f32>(
        (pos.x / u_globals.screen_size.x) * 2.0 - 1.0,
        1.0 - (pos.y / u_globals.screen_size.y) * 2.0,
    );

    let center = inst.rect.xy + inst.rect.zw * 0.5;
    var out: VertexOutput;
    out.clip_pos = vec4<f32>(ndc, 0.0, 1.0);
    out.uv = (pos - center) / max(inst.rect.zw, vec2<f32>(1.0));
    out.box_size = inst.rect.zw;
    out.color = inst.color;
    out.params = inst.params;
    return out;
}

fn sd_segment(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let pa = p - a;
    let ba = b - a;
    let h = clamp(dot(pa, ba) / max(dot(ba, ba), 1e-6), 0.0, 1.0);
    return length(pa - ba * h);
}

fn sd_ring(p: vec2<f32>, c: vec2<f32>, r: f32) -> f32 {
    return abs(length(p - c) - r);
}

fn sd_box_outline(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - b + vec2<f32>(r, r);
    return abs(min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0))) - r);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let p = in.uv * in.box_size;
    let s = min(in.box_size.x, in.box_size.y) * 0.5;
    let kind = i32(round(in.params.x));
    let stroke = max(in.params.y, 1.25);

    var d = 1e5;

    if kind == 0 {
        // Back arrow (<)
        d = min(d, sd_segment(p, vec2<f32>(s * 0.25, -s * 0.48), vec2<f32>(-s * 0.28, 0.0)));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.28, 0.0), vec2<f32>(s * 0.25, s * 0.48)));
    } else if kind == 1 {
        // Forward arrow (>)
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.25, -s * 0.48), vec2<f32>(s * 0.28, 0.0)));
        d = min(d, sd_segment(p, vec2<f32>(s * 0.28, 0.0), vec2<f32>(-s * 0.25, s * 0.48)));
    } else if kind == 2 {
        // Up arrow
        d = min(d, sd_segment(p, vec2<f32>(0.0, s * 0.48), vec2<f32>(0.0, -s * 0.45)));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.42, -s * 0.05), vec2<f32>(0.0, -s * 0.48)));
        d = min(d, sd_segment(p, vec2<f32>(s * 0.42, -s * 0.05), vec2<f32>(0.0, -s * 0.48)));
    } else if kind == 3 {
        // Close (X)
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.42, -s * 0.42), vec2<f32>(s * 0.42, s * 0.42)));
        d = min(d, sd_segment(p, vec2<f32>(s * 0.42, -s * 0.42), vec2<f32>(-s * 0.42, s * 0.42)));
    } else if kind == 4 {
        // Minimize (-)
        d = sd_segment(p, vec2<f32>(-s * 0.46, 0.0), vec2<f32>(s * 0.46, 0.0));
    } else if kind == 5 {
        // Maximize (square)
        d = sd_box_outline(p, vec2<f32>(s * 0.48, s * 0.48), s * 0.12);
    } else if kind == 6 {
        // Plus (+)
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.48, 0.0), vec2<f32>(s * 0.48, 0.0)));
        d = min(d, sd_segment(p, vec2<f32>(0.0, -s * 0.48), vec2<f32>(0.0, s * 0.48)));
    } else if kind == 7 {
        // Search magnifier
        d = min(d, sd_ring(p, vec2<f32>(-s * 0.12, -s * 0.12), s * 0.44));
        d = min(d, sd_segment(p, vec2<f32>(s * 0.20, s * 0.20), vec2<f32>(s * 0.58, s * 0.58)));
    } else if kind == 8 {
        // Panel / Inspector right sidebar icon
        d = min(d, sd_box_outline(p, vec2<f32>(s * 0.58, s * 0.48), s * 0.14));
        d = min(d, sd_segment(p, vec2<f32>(s * 0.16, -s * 0.46), vec2<f32>(s * 0.16, s * 0.46)));
    } else if kind == 9 {
        // Sliders / Options icon
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.54, -s * 0.34), vec2<f32>(s * 0.54, -s * 0.34)));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.54, 0.0), vec2<f32>(s * 0.54, 0.0)));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.54, s * 0.34), vec2<f32>(s * 0.54, s * 0.34)));
        d = min(d, max(length(p - vec2<f32>(-s * 0.20, -s * 0.34)) - s * 0.14, -1.0));
        d = min(d, max(length(p - vec2<f32>(s * 0.22, 0.0)) - s * 0.14, -1.0));
        d = min(d, max(length(p - vec2<f32>(-s * 0.10, s * 0.34)) - s * 0.14, -1.0));
    } else if kind == 10 {
        // Undo arrow
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.45, -s * 0.12), vec2<f32>(s * 0.25, -s * 0.12)));
        d = min(d, sd_segment(p, vec2<f32>(s * 0.25, -s * 0.12), vec2<f32>(s * 0.42, s * 0.12)));
        d = min(d, sd_segment(p, vec2<f32>(s * 0.42, s * 0.12), vec2<f32>(s * 0.25, s * 0.36)));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.48, -s * 0.12), vec2<f32>(-s * 0.18, -s * 0.40)));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.48, -s * 0.12), vec2<f32>(-s * 0.18, s * 0.16)));
    } else if kind == 11 {
        // Redo arrow
        d = min(d, sd_segment(p, vec2<f32>(s * 0.45, -s * 0.12), vec2<f32>(-s * 0.25, -s * 0.12)));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.25, -s * 0.12), vec2<f32>(-s * 0.42, s * 0.12)));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.42, s * 0.12), vec2<f32>(-s * 0.25, s * 0.36)));
        d = min(d, sd_segment(p, vec2<f32>(s * 0.48, -s * 0.12), vec2<f32>(s * 0.18, -s * 0.40)));
        d = min(d, sd_segment(p, vec2<f32>(s * 0.48, -s * 0.12), vec2<f32>(s * 0.18, s * 0.16)));
    } else if kind == 12 {
        // Folder outline for sidebar
        d = min(d, sd_box_outline(p + vec2<f32>(0.0, -s * 0.06), vec2<f32>(s * 0.56, s * 0.40), s * 0.12));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.52, -s * 0.34), vec2<f32>(-s * 0.12, -s * 0.34)));
    } else if kind == 13 {
        // Drive / Disk icon
        d = min(d, sd_box_outline(p, vec2<f32>(s * 0.54, s * 0.38), s * 0.14));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.46, s * 0.10), vec2<f32>(s * 0.46, s * 0.10)));
    } else if kind == 14 {
        // Cut (crossed scissors)
        d = min(d, sd_ring(p, vec2<f32>(-s * 0.34, s * 0.36), s * 0.18));
        d = min(d, sd_ring(p, vec2<f32>(s * 0.34, s * 0.36), s * 0.18));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.22, s * 0.22), vec2<f32>(s * 0.36, -s * 0.44)));
        d = min(d, sd_segment(p, vec2<f32>(s * 0.22, s * 0.22), vec2<f32>(-s * 0.36, -s * 0.44)));
    } else if kind == 15 {
        // Copy (layered sheets)
        d = min(d, sd_box_outline(p - vec2<f32>(s * 0.14, s * 0.14), vec2<f32>(s * 0.38, s * 0.42), s * 0.10));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.48, s * 0.18), vec2<f32>(-s * 0.48, -s * 0.48)));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.48, -s * 0.48), vec2<f32>(s * 0.18, -s * 0.48)));
    } else if kind == 16 {
        // Paste (clipboard)
        d = min(d, sd_box_outline(p - vec2<f32>(0.0, s * 0.08), vec2<f32>(s * 0.44, s * 0.48), s * 0.10));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.22, -s * 0.44), vec2<f32>(s * 0.22, -s * 0.44)));
    } else if kind == 17 {
        // Rename (edit pencil)
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.40, s * 0.40), vec2<f32>(s * 0.34, -s * 0.34)));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.44, s * 0.44), vec2<f32>(-s * 0.18, s * 0.40)));
        d = min(d, sd_segment(p, vec2<f32>(s * 0.20, -s * 0.44), vec2<f32>(s * 0.44, -s * 0.20)));
    } else if kind == 18 {
        // Trash / Delete
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.48, -s * 0.32), vec2<f32>(s * 0.48, -s * 0.32)));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.18, -s * 0.48), vec2<f32>(s * 0.18, -s * 0.48)));
        d = min(d, sd_box_outline(p - vec2<f32>(0.0, s * 0.12), vec2<f32>(s * 0.34, s * 0.38), s * 0.08));
    } else if kind == 19 {
        // Path link / Copy path
        d = min(d, sd_ring(p, vec2<f32>(-s * 0.22, s * 0.18), s * 0.24));
        d = min(d, sd_ring(p, vec2<f32>(s * 0.22, -s * 0.18), s * 0.24));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.10, s * 0.10), vec2<f32>(s * 0.10, -s * 0.10)));
    } else if kind == 20 {
        // Properties / Info circle
        d = min(d, sd_ring(p, vec2<f32>(0.0, 0.0), s * 0.52));
        d = min(d, sd_segment(p, vec2<f32>(0.0, -s * 0.06), vec2<f32>(0.0, s * 0.28)));
        d = min(d, length(p - vec2<f32>(0.0, -s * 0.28)) - s * 0.04);
    } else if kind == 21 {
        // Share (tray + upward arrow)
        d = min(d, sd_segment(p, vec2<f32>(0.0, s * 0.16), vec2<f32>(0.0, -s * 0.46)));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.26, -s * 0.20), vec2<f32>(0.0, -s * 0.46)));
        d = min(d, sd_segment(p, vec2<f32>(s * 0.26, -s * 0.20), vec2<f32>(0.0, -s * 0.46)));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.46, s * 0.16), vec2<f32>(-s * 0.46, s * 0.48)));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.46, s * 0.48), vec2<f32>(s * 0.46, s * 0.48)));
        d = min(d, sd_segment(p, vec2<f32>(s * 0.46, s * 0.48), vec2<f32>(s * 0.46, s * 0.16)));
    } else if kind == 22 {
        // Filter (3 tapering bars)
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.50, -s * 0.30), vec2<f32>(s * 0.50, -s * 0.30)));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.32, 0.0), vec2<f32>(s * 0.32, 0.0)));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.14, s * 0.30), vec2<f32>(s * 0.14, s * 0.30)));
    } else if kind == 23 {
        // Sort (up + down arrows)
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.24, s * 0.40), vec2<f32>(-s * 0.24, -s * 0.40)));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.44, -s * 0.18), vec2<f32>(-s * 0.24, -s * 0.40)));
        d = min(d, sd_segment(p, vec2<f32>(s * 0.24, -s * 0.40), vec2<f32>(s * 0.24, s * 0.40)));
        d = min(d, sd_segment(p, vec2<f32>(s * 0.44, s * 0.18), vec2<f32>(s * 0.24, s * 0.40)));
    } else if kind == 24 {
        // Hamburger Menu (3 bars for WynxExp pill)
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.48, -s * 0.30), vec2<f32>(s * 0.48, -s * 0.30)));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.48, 0.0), vec2<f32>(s * 0.48, 0.0)));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.48, s * 0.30), vec2<f32>(s * 0.48, s * 0.30)));
    } else if kind == 25 {
        // Home (roof + house base)
        d = min(d, sd_segment(p, vec2<f32>(0.0, -s * 0.54), vec2<f32>(-s * 0.58, -s * 0.04)));
        d = min(d, sd_segment(p, vec2<f32>(0.0, -s * 0.54), vec2<f32>(s * 0.58, -s * 0.04)));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.40, -s * 0.16), vec2<f32>(-s * 0.40, s * 0.50)));
        d = min(d, sd_segment(p, vec2<f32>(s * 0.40, -s * 0.16), vec2<f32>(s * 0.40, s * 0.50)));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.40, s * 0.50), vec2<f32>(s * 0.40, s * 0.50)));
    } else if kind == 26 {
        // Pin / Bookmark (vertical stem + head bar)
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.28, -s * 0.46), vec2<f32>(s * 0.28, -s * 0.46)));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.20, -s * 0.46), vec2<f32>(-s * 0.34, s * 0.06)));
        d = min(d, sd_segment(p, vec2<f32>(s * 0.20, -s * 0.46), vec2<f32>(s * 0.34, s * 0.06)));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.44, s * 0.06), vec2<f32>(s * 0.44, s * 0.06)));
        d = min(d, sd_segment(p, vec2<f32>(0.0, s * 0.06), vec2<f32>(0.0, s * 0.54)));
    } else if kind == 28 {
        // Downloads (downward arrow into open tray)
        d = min(d, sd_segment(p, vec2<f32>(0.0, -s * 0.52), vec2<f32>(0.0, s * 0.16)));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.28, -s * 0.10), vec2<f32>(0.0, s * 0.18)));
        d = min(d, sd_segment(p, vec2<f32>(s * 0.28, -s * 0.10), vec2<f32>(0.0, s * 0.18)));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.50, s * 0.16), vec2<f32>(-s * 0.50, s * 0.48)));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.50, s * 0.48), vec2<f32>(s * 0.50, s * 0.48)));
        d = min(d, sd_segment(p, vec2<f32>(s * 0.50, s * 0.48), vec2<f32>(s * 0.50, s * 0.16)));
    } else if kind == 29 {
        // Documents (dog-ear folded page with ruled lines)
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.38, -s * 0.54), vec2<f32>(-s * 0.38, s * 0.52)));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.38, s * 0.52), vec2<f32>(s * 0.38, s * 0.52)));
        d = min(d, sd_segment(p, vec2<f32>(s * 0.38, s * 0.52), vec2<f32>(s * 0.38, -s * 0.22)));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.38, -s * 0.54), vec2<f32>(s * 0.06, -s * 0.54)));
        d = min(d, sd_segment(p, vec2<f32>(s * 0.06, -s * 0.54), vec2<f32>(s * 0.38, -s * 0.22)));
        d = min(d, sd_segment(p, vec2<f32>(s * 0.06, -s * 0.54), vec2<f32>(s * 0.06, -s * 0.22)));
        d = min(d, sd_segment(p, vec2<f32>(s * 0.06, -s * 0.22), vec2<f32>(s * 0.38, -s * 0.22)));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.18, s * 0.04), vec2<f32>(s * 0.18, s * 0.04)));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.18, s * 0.26), vec2<f32>(s * 0.10, s * 0.26)));
    } else if kind == 30 || kind == 31 {
        // Eye (30 = show hidden, 31 = hide hidden with diagonal slash)
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.56, 0.0), vec2<f32>(-s * 0.26, -s * 0.28)));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.26, -s * 0.28), vec2<f32>(s * 0.26, -s * 0.28)));
        d = min(d, sd_segment(p, vec2<f32>(s * 0.26, -s * 0.28), vec2<f32>(s * 0.56, 0.0)));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.56, 0.0), vec2<f32>(-s * 0.26, s * 0.28)));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.26, s * 0.28), vec2<f32>(s * 0.26, s * 0.28)));
        d = min(d, sd_segment(p, vec2<f32>(s * 0.26, s * 0.28), vec2<f32>(s * 0.56, 0.0)));
        d = min(d, sd_ring(p, vec2<f32>(0.0, 0.0), s * 0.15));
        if kind == 31 {
            d = min(d, sd_segment(p, vec2<f32>(-s * 0.44, s * 0.40), vec2<f32>(s * 0.44, -s * 0.40)));
        }
    } else if kind == 32 {
        // Refresh (open circular loop + clockwise arrowhead)
        d = min(d, sd_ring(p, vec2<f32>(0.0, 0.0), s * 0.44));
        let gap = sd_segment(p, vec2<f32>(s * 0.22, -s * 0.14), vec2<f32>(s * 0.62, s * 0.18));
        if gap < s * 0.18 && p.x > 0.0 && p.y > -s * 0.10 {
            d = 1e5;
        }
        d = min(d, sd_segment(p, vec2<f32>(s * 0.16, -s * 0.46), vec2<f32>(s * 0.46, -s * 0.22)));
        d = min(d, sd_segment(p, vec2<f32>(s * 0.46, -s * 0.22), vec2<f32>(s * 0.20, -s * 0.10)));
    } else if kind == 33 {
        // Extra large icons (single large screen/card)
        d = min(d, sd_box_outline(p - vec2<f32>(0.0, -s * 0.08), vec2<f32>(s * 0.56, s * 0.44), s * 0.10));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.34, s * 0.52), vec2<f32>(s * 0.34, s * 0.52)));
    } else if kind == 34 {
        // Large icons (medium-large card with bottom stand)
        d = min(d, sd_box_outline(p - vec2<f32>(0.0, -s * 0.10), vec2<f32>(s * 0.46, s * 0.38), s * 0.08));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.28, s * 0.46), vec2<f32>(s * 0.28, s * 0.46)));
    } else if kind == 35 {
        // Medium icons (compact card with caption lines)
        d = min(d, sd_box_outline(p - vec2<f32>(0.0, -s * 0.16), vec2<f32>(s * 0.38, s * 0.28), s * 0.07));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.32, s * 0.30), vec2<f32>(s * 0.32, s * 0.30)));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.24, s * 0.50), vec2<f32>(s * 0.24, s * 0.50)));
    } else if kind == 36 {
        // Small icons (2x2 grid)
        d = min(d, sd_box_outline(p - vec2<f32>(-s * 0.28, -s * 0.28), vec2<f32>(s * 0.20, s * 0.20), s * 0.05));
        d = min(d, sd_box_outline(p - vec2<f32>(s * 0.28, -s * 0.28), vec2<f32>(s * 0.20, s * 0.20), s * 0.05));
        d = min(d, sd_box_outline(p - vec2<f32>(-s * 0.28, s * 0.28), vec2<f32>(s * 0.20, s * 0.20), s * 0.05));
        d = min(d, sd_box_outline(p - vec2<f32>(s * 0.28, s * 0.28), vec2<f32>(s * 0.20, s * 0.20), s * 0.05));
    } else if kind == 37 {
        // List (2-column compact rows)
        for (var i = 0; i < 3; i = i + 1) {
            let yy = (-s * 0.34) + f32(i) * (s * 0.34);
            d = min(d, sd_segment(p, vec2<f32>(-s * 0.52, yy), vec2<f32>(-s * 0.10, yy)));
            d = min(d, sd_segment(p, vec2<f32>(s * 0.10, yy), vec2<f32>(s * 0.52, yy)));
        }
    } else if kind == 38 {
        // Details (4 crisp horizontal bars)
        for (var i = 0; i < 4; i = i + 1) {
            let yy = (-s * 0.39) + f32(i) * (s * 0.26);
            d = min(d, sd_segment(p, vec2<f32>(-s * 0.52, yy), vec2<f32>(s * 0.52, yy)));
        }
    } else if kind == 39 {
        // Tiles (2 large circles + adjacent text bars)
        d = min(d, sd_ring(p, vec2<f32>(-s * 0.32, -s * 0.26), s * 0.16));
        d = min(d, sd_segment(p, vec2<f32>(0.0, -s * 0.26), vec2<f32>(s * 0.54, -s * 0.26)));
        d = min(d, sd_ring(p, vec2<f32>(-s * 0.32, s * 0.26), s * 0.16));
        d = min(d, sd_segment(p, vec2<f32>(0.0, s * 0.26), vec2<f32>(s * 0.54, s * 0.26)));
    } else if kind == 40 {
        // Content (3 small circles + detailed lines)
        for (var i = 0; i < 3; i = i + 1) {
            let yy = (-s * 0.36) + f32(i) * (s * 0.36);
            d = min(d, sd_ring(p, vec2<f32>(-s * 0.36, yy), s * 0.10));
            d = min(d, sd_segment(p, vec2<f32>(-s * 0.08, yy), vec2<f32>(s * 0.52, yy)));
        }
    } else {
        // File document outline
        d = min(d, sd_box_outline(p, vec2<f32>(s * 0.42, s * 0.52), s * 0.10));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.20, -s * 0.14), vec2<f32>(s * 0.20, -s * 0.14)));
        d = min(d, sd_segment(p, vec2<f32>(-s * 0.20, s * 0.14), vec2<f32>(s * 0.20, s * 0.14)));
    }

    let half_w = stroke * 0.5;
    let alpha = 1.0 - smoothstep(half_w - 0.70, half_w + 0.70, d);
    if alpha <= 0.002 {
        discard;
    }
    return vec4<f32>(in.color.rgb, in.color.a * alpha);
}
