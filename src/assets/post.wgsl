// The finished picture on its way to the window: scaling, glow, filters.
struct P {
    size: vec2f, src: vec2f, area: vec4f,
    glow: f32, vignette: f32, grain: f32, sharpen: f32,
    retro: f32, time: f32, pad: vec2f,
    r: vec4f, g: vec4f, b: vec4f,
}
@group(0) @binding(0) var<uniform> u: P;
@group(0) @binding(1) var smp: sampler;
@group(0) @binding(2) var pic: texture_2d<f32>;
@group(0) @binding(3) var halo: texture_2d<f32>;

struct V { @builtin(position) at: vec4f, @location(0) uv: vec2f }
@vertex fn vs(@builtin(vertex_index) n: u32) -> V {
    let q = vec2f(f32(n & 1u) * 2.0, f32(n >> 1u) * 2.0);
    return V(vec4f(q.x * 2.0 - 1.0, 1.0 - q.y * 2.0, 0.0, 1.0), q);
}
fn hash(p: vec2f) -> f32 { return fract(sin(dot(p, vec2f(12.9898, 78.233))) * 43758.5453); }

// Only what is really bright glows.
@fragment fn bright(v: V) -> @location(0) vec4f {
    var c = vec3f(0.0);
    for (var y = -1; y <= 1; y += 2) { for (var x = -1; x <= 1; x += 2) {
        c += textureSampleLevel(pic, smp, v.uv + vec2f(f32(x), f32(y)) * u.src, 0.0).rgb * 0.25;
    } }
    let l = max(c.r, max(c.g, c.b));
    return vec4f(c * smoothstep(0.55, 1.0, l), 1.0);
}
fn blur(uv: vec2f, d: vec2f) -> vec4f {
    var c = textureSampleLevel(pic, smp, uv, 0.0).rgb * 0.16;
    for (var i = 1; i <= 6; i++) {
        let w = 0.14 * exp(-f32(i * i) / 14.0);
        let o = d * (f32(i) * 1.5);
        c += (textureSampleLevel(pic, smp, uv + o, 0.0).rgb + textureSampleLevel(pic, smp, uv - o, 0.0).rgb) * w;
    }
    return vec4f(c, 1.0);
}
@fragment fn blur_x(v: V) -> @location(0) vec4f { return blur(v.uv, vec2f(1.0 / f32(textureDimensions(pic).x), 0.0)); }
@fragment fn blur_y(v: V) -> @location(0) vec4f { return blur(v.uv, vec2f(0.0, 1.0 / f32(textureDimensions(pic).y))); }

@fragment fn show(v: V) -> @location(0) vec4f {
    let px = v.uv * u.size;
    // 0..1 inside the picture itself, without the bars beside it.
    let q = (px - u.area.xy) / u.area.zw;
    let inside = all(q >= vec2f(0.0)) && all(q <= vec2f(1.0));
    var uv = v.uv;
    if u.retro == 2.0 {
        let cell = u.area.w / 480.0;
        uv = (u.area.xy + (floor((px - u.area.xy) / cell) + 0.5) * cell) / u.size;
    }
    var c = textureSampleLevel(pic, smp, uv, 0.0).rgb;
    if u.sharpen > 0.0 {
        let d = 1.0 / u.size;
        let around = textureSampleLevel(pic, smp, uv + vec2f(d.x, 0.0), 0.0).rgb + textureSampleLevel(pic, smp, uv - vec2f(d.x, 0.0), 0.0).rgb
            + textureSampleLevel(pic, smp, uv + vec2f(0.0, d.y), 0.0).rgb + textureSampleLevel(pic, smp, uv - vec2f(0.0, d.y), 0.0).rgb;
        c = clamp(c + (c - around * 0.25) * u.sharpen, vec3f(0.0), vec3f(1.0));
    }
    if u.glow > 0.0 {
        let h = textureSampleLevel(halo, smp, uv, 0.0).rgb * u.glow;
        c = 1.0 - (1.0 - c) * (1.0 - clamp(h, vec3f(0.0), vec3f(1.0)));
    }
    let o = vec4f(c, 1.0);
    c = vec3f(dot(o, u.r), dot(o, u.g), dot(o, u.b));
    if u.vignette > 0.0 {
        let e = (q - 0.5) * vec2f(1.0, 0.9);
        c *= 1.0 - u.vignette * smoothstep(0.12, 0.55, dot(e, e) * 1.25);
    }
    if u.retro == 1.0 {
        let line = 0.5 + 0.5 * cos((px.y - u.area.y) / u.area.w * 360.0 * 6.2831853);
        let slot = u32(px.x) % 3u;
        let mask = vec3f(select(0.88, 1.06, slot == 0u), select(0.88, 1.06, slot == 1u), select(0.88, 1.06, slot == 2u));
        c *= mix(0.72, 1.12, line) * mask;
    }
    if u.grain > 0.0 { c += (hash(floor(px / 1.5) + u.time) - 0.5) * u.grain; }
    return vec4f(select(vec3f(0.0), c, inside), 1.0);
}
