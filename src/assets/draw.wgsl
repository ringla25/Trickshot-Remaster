struct Screen { scale: vec2f, offset: vec2f }
@group(0) @binding(0) var<uniform> screen: Screen;
@group(0) @binding(1) var smp: sampler;
@group(1) @binding(0) var tex: texture_2d<f32>;

fn place(p: vec2f) -> vec4f { return vec4f(p * screen.scale + screen.offset, 0.0, 1.0); }
fn hash(p: vec2f) -> f32 { return fract(52.9829189 * fract(dot(floor(p), vec2f(0.06711056, 0.00583715)))); }

struct V { @builtin(position) at: vec4f, @location(0) uv: vec2f, @location(1) color: vec4f, @location(2) pos: vec2f }
@vertex fn vs(@location(0) pos: vec2f, @location(1) uv: vec2f, @location(2) color: vec4f) -> V {
    return V(place(pos), uv, color, pos);
}
@fragment fn fs(v: V) -> @location(0) vec4f {
    let c = textureSample(tex, smp, v.uv) * vec4f(v.color.rgb * v.color.a, v.color.a);
    // Half a step of noise hides the bands of 8-bit gradients.
    return c + (hash(v.at.xy) - 0.5) / 255.0 * step(0.001, c.a);
}
// Woven cloth: two thread directions plus soft uneven nap.
fn value(p: vec2f) -> f32 {
    let i = floor(p); let f = fract(p); let u = f * f * (3.0 - 2.0 * f);
    let h = vec2f(127.1, 311.7);
    let a = fract(sin(dot(i, h)) * 43758.5453); let b = fract(sin(dot(i + vec2f(1.0, 0.0), h)) * 43758.5453);
    let c = fract(sin(dot(i + vec2f(0.0, 1.0), h)) * 43758.5453); let d = fract(sin(dot(i + vec2f(1.0, 1.0), h)) * 43758.5453);
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}
@fragment fn cloth(v: V) -> @location(0) vec4f {
    let c = textureSample(tex, smp, v.uv) * v.color;
    let p = v.pos;
    let warp = value(vec2f(p.x * 0.9 + p.y * 0.25, p.y * 0.12)) - 0.5;
    let weft = value(vec2f(p.x * 0.12, p.y * 0.9 - p.x * 0.2)) - 0.5;
    let nap = value(p * 0.035) - 0.5;
    let k = 1.0 + warp * 0.10 + weft * 0.10 + nap * 0.05;
    return vec4f(c.rgb * k + (hash(v.at.xy) - 0.5) / 255.0, 1.0);
}

@group(1) @binding(0) var sheets: texture_2d_array<f32>;
struct B {
    @builtin(position) at: vec4f, @location(0) q: vec2f,
    @location(1) @interpolate(flat) r: f32,
    @location(2) @interpolate(flat) m0: vec3f, @location(3) @interpolate(flat) m1: vec3f, @location(4) @interpolate(flat) m2: vec3f,
    @location(5) @interpolate(flat) color: vec4f, @location(6) @interpolate(flat) band: vec4f,
    @location(7) @interpolate(flat) disc: vec4f, @location(8) @interpolate(flat) tint: vec4f, @location(9) @interpolate(flat) light: vec4f,
}
@vertex fn ball_vs(@builtin(vertex_index) n: u32, @location(0) at: vec4f, @location(1) m0: vec3f, @location(2) m1: vec3f,
                   @location(3) m2: vec3f, @location(4) color: vec4f, @location(5) band: vec4f, @location(6) disc: vec4f,
                   @location(7) tint: vec4f, @location(8) light: vec4f) -> B {
    let corner = vec2f(f32((n & 1u) * 2u) - 1.0, f32(((n >> 1u) & 1u) * 2u) - 1.0) * (1.0 + 1.5 / at.z);
    return B(place(at.xy + corner * at.z), corner, at.z, m0, m1, m2, color, band, disc, tint, light);
}
// band: u, v origin in sheet pixels, sheet, present. disc: centre u, v, sheet, mode; band's last value 2 means one flat colour.
// light: lamp direction x, y, reflections on, brightness.
@fragment fn ball_fs(b: B) -> @location(0) vec4f {
    let d = length(b.q);
    let cover = clamp((1.0 - d) * b.r + 0.5, 0.0, 1.0);
    let q = b.q / max(1.0, d + 0.0001);
    let z = sqrt(max(0.0, 1.0 - dot(q, q)));
    let n = vec3f(q.x, -q.y, z);
    // Rows of m are the ball's own axes on screen.
    let p = vec3f(dot(n, b.m0), dot(n, b.m1), dot(n, b.m2));
    var c = b.color.rgb;
    let texel = 1.0 / 1024.0;
    let px = 1.0 / b.r;
    // The gradient is taken by hand because the angle wraps around the ball.
    let turn = atan2(p.x, -p.z) / 6.2831853;
    let g = 0.7 * px / max(z, 0.25);
    let inband = clamp((0.5 - abs(p.y)) / g + 0.5, 0.0, 1.0) * min(b.band.w, 1.0);
    let buv = (b.band.xy + vec2f(fract(turn) * 124.0 + 1.0, 14.0 - clamp(p.y, -0.48, 0.48) * 26.0)) * 4.0 * texel;
    let bw = textureSampleGrad(sheets, smp, buv, i32(b.band.z), vec2f(g * 80.0 * texel, 0.0), vec2f(0.0, g * 104.0 * texel));
    c = mix(c, select(bw.rgb, b.tint.rgb, b.band.w > 1.5), inband);
    let away = length(p.xy) / 0.475;
    let side = sign(p.z);
    let duv = (b.disc.xy + vec2f(p.x * side, -p.y) / 0.475 * 12.5) * 4.0 * texel;
    let dc = textureSampleGrad(sheets, smp, duv, i32(b.disc.z), vec2f(g * 105.0 * texel, 0.0), vec2f(0.0, g * 105.0 * texel));
    let ind = clamp((1.0 - away) * 0.475 / g + 0.5, 0.0, 1.0);
    // Mode 1 is a printed disc, mode 2 a digit in the ink colour.
    if (b.disc.w == 1.0) { c = mix(c, dc.rgb, ind * dc.a); }
    if (b.disc.w == 2.0) { c = mix(c, b.tint.rgb, ind * dc.r); }
    // One lamp above the middle of the table, a dim room, and a polished clear coat.
    let l = normalize(vec3f(b.light.x, -b.light.y, 1.6));
    let diff = max(dot(n, l), 0.0);
    let rim = pow(1.0 - z, 3.0);
    c = c * (0.16 + 0.95 * diff) * (1.0 - 0.45 * rim) * b.light.w;
    let r = reflect(vec3f(0.0, 0.0, -1.0), n);
    let spec = pow(max(dot(r, l), 0.0), 90.0);
    c += vec3f(1.0, 0.97, 0.9) * spec * 0.75;
    if (b.light.z > 0.5) {
        // The long table lamp and the ceiling, mirrored in the lacquer.
        let h = r.xy / max(r.z + 0.35, 0.08) - l.xy * 0.9;
        let lamp = smoothstep(0.55, 0.42, abs(h.x)) * smoothstep(0.20, 0.12, abs(h.y)) * step(0.0, r.z + 0.3);
        c += vec3f(1.0, 0.95, 0.85) * lamp * 0.13;
        c += vec3f(0.45, 0.5, 0.6) * rim * 0.22 * b.light.w;
    }
    let a = cover * b.color.a;
    return vec4f(clamp(c, vec3f(0.0), vec3f(1.0)) * a, a);
}
