// The effects, one pass each. Colors are premultiplied by their alpha in between passes.

struct How {
    // Rows of the matrix from pixels to places on the stage.
    across: vec4f,
    down: vec4f,
    // Its size, in its own pixels.
    stage: vec4f,
    // What each means depends on the pass.
    a: vec4f,
    b: vec4f,
    c: vec4f,
    d: vec4f,
}

@group(0) @binding(0) var first: texture_2d<f32>;
@group(0) @binding(1) var second: texture_2d<f32>;
@group(0) @binding(2) var smoothly: sampler;
@group(0) @binding(3) var<uniform> how: How;

struct Corner {
    @builtin(position) at: vec4f,
    @location(0) place: vec2f,
}

@vertex fn corners(@builtin(vertex_index) n: u32) -> Corner {
    let p = vec2f(f32((n << 1u) & 2u), f32(n & 2u));
    return Corner(vec4f(p * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0), p);
}

fn here(in: Corner) -> vec4f {
    return textureLoad(first, vec2i(in.at.xy), 0);
}
fn stage_at(in: Corner) -> vec2f {
    let p = vec3f(in.at.xy, 1.0);
    return vec2f(dot(how.across.xyz, p), dot(how.down.xyz, p));
}
fn light(c: vec3f) -> f32 {
    return dot(c, vec3f(0.2126, 0.7152, 0.0722));
}
fn plain(c: vec4f) -> vec3f {
    return c.rgb / max(c.a, 1e-5);
}

// A number from 0 to 1 that looks random, but is the same for the same place.
fn chance(p: vec2i, seed: u32) -> f32 {
    var h = u32(p.x) * 0x9E3779B1u ^ u32(p.y) * 0x85EBCA77u ^ seed * 0xC2B2AE3Du;
    h = (h ^ (h >> 15u)) * 0x2C1B3C6Du;
    h = (h ^ (h >> 12u)) * 0x297A2D39u;
    h = h ^ (h >> 15u);
    return f32(h >> 8u) / 16777215.0;
}

@fragment fn load(in: Corner) -> @location(0) vec4f {
    let c = here(in);
    return vec4f(c.rgb * c.a, c.a);
}

// Carries the edges of the stage on past it, so that only the stage itself gets blurred into it.
// `a` and `b` are the rows of the matrix from places on the stage to pixels.
@fragment fn extend(in: Corner) -> @location(0) vec4f {
    let pixel = length(vec2f(how.across.x, how.down.x));
    let p = vec3f(clamp(stage_at(in), vec2f(pixel), max(how.stage.xy - pixel, vec2f(pixel))), 1.0);
    let most = vec2i(textureDimensions(first)) - 1;
    return textureLoad(first, clamp(vec2i(vec2f(dot(how.a.xyz, p), dot(how.b.xyz, p))), vec2i(0), most), 0);
}

// Back to 8 bits. The leftover is scattered, so soft shadows don't get stripes.
@fragment fn finish(in: Corner) -> @location(0) vec4f {
    let c = here(in);
    if c.a <= 0.001 { return vec4f(0.0); }
    let bit = (chance(vec2i(in.at.xy), 7u) - 0.5) * 0.98 / 255.0;
    return vec4f(clamp(plain(c), vec3f(0.0), vec3f(1.0)) + bit, clamp(c.a, 0.0, 1.0));
}

// Half the size, in the directions where `a` is 2.
@fragment fn shrink(in: Corner) -> @location(0) vec4f {
    let size = vec2f(textureDimensions(first));
    return textureSampleLevel(first, smoothly, (floor(in.at.xy) + 0.5) * how.a.xy / size, 0.0);
}

// Along `a.xy`, spread out by `a.z` pixels.
@fragment fn spread(in: Corner) -> @location(0) vec4f {
    let most = vec2i(textureDimensions(first)) - 1;
    let reach = i32(ceil(how.a.z * 3.0));
    let along = vec2i(how.a.xy);
    let at = vec2i(in.at.xy);
    var total = vec4f(0.0);
    var weight = 0.0;
    for (var n = -reach; n <= reach; n++) {
        let w = exp(-0.5 * f32(n * n) / (how.a.z * how.a.z));
        total += textureLoad(first, clamp(at + along * n, vec2i(0), most), 0) * w;
        weight += w;
    }
    return total / weight;
}

// The blurred version, at the full size again. `a.xy` is the part of it that's used.
fn blurred(in: Corner) -> vec4f {
    return textureSampleLevel(second, smoothly, in.at.xy * how.a.xy, 0.0);
}

@fragment fn soften(in: Corner) -> @location(0) vec4f {
    let soft = blurred(in);
    if how.b.x < 0.5 { return soft; }
    // Its edges stay where they were, and nothing from outside them gets in.
    let a = here(in).a;
    return vec4f(plain(soft) * a, a);
}

@fragment fn bright(in: Corner) -> @location(0) vec4f {
    let c = here(in);
    let least = how.b.x;
    return c * smoothstep(least - 0.1, least + 0.1, light(plain(c))) * step(0.0001, c.a);
}

@fragment fn shine(in: Corner) -> @location(0) vec4f {
    let c = here(in);
    let glow = blurred(in) * how.b.y;
    let a = min(c.a + glow.a * (1.0 - c.a), 1.0);
    return vec4f(min(c.rgb + glow.rgb, vec3f(a)), a);
}

// How much there is of the blurred version, `by` pixels further.
fn soft_at(in: Corner, by: vec2f) -> f32 {
    return textureSampleLevel(second, smoothly, (in.at.xy + by) * how.a.xy, 0.0).a;
}

// Puts something inside the edges of the artwork and something outside them, both premultiplied.
fn with_artwork(c: vec4f, inside: vec4f, outside: vec4f) -> vec4f {
    let on = inside * c.a;
    let under = outside * (1.0 - c.a);
    if how.b.z > 0.5 { return on + under; }
    return on + c * (1.0 - inside.a) + under;
}

// `a.zw` is how far it's moved. `b` is the strength, whether it's inside, and what becomes of the
// artwork. `c` is the color.
@fragment fn shadow(in: Corner) -> @location(0) vec4f {
    let c = here(in);
    let soft = soft_at(in, -how.a.zw);
    let inside = how.b.y > 0.5;
    let shade = how.c * clamp(select(soft, 1.0 - soft, inside) * how.b.x, 0.0, 1.0);
    if how.b.z > 1.5 { return shade * select(1.0, c.a, inside); }
    if inside { return with_artwork(c, shade, vec4f(0.0)); }
    return with_artwork(c, vec4f(0.0), shade);
}

// The same, with whether it's outside too in `b.w`, the light in `c` and the shade in `d`.
@fragment fn bevel(in: Corner) -> @location(0) vec4f {
    let c = here(in);
    // Above 0 on the edges that face the light.
    let facing = clamp((soft_at(in, how.a.zw) - soft_at(in, -how.a.zw)) * how.b.x, -1.0, 1.0);
    let edge = select(how.d * -facing, how.c * facing, facing > 0.0);
    return with_artwork(c, edge * how.b.y, edge * how.b.w);
}

// `a` is brightness, contrast, saturation and warmth, and `b.x` the hue.
@fragment fn recolor(in: Corner) -> @location(0) vec4f {
    let c = here(in);
    var v = plain(c);
    if how.b.x != 0.0 {
        let gray = vec3f(0.57735);
        v = v * cos(how.b.x) + cross(gray, v) * sin(how.b.x) + gray * dot(gray, v) * (1.0 - cos(how.b.x));
    }
    v = mix(vec3f(light(v)), v, 1.0 + how.a.z);
    v += vec3f(0.15, 0.02, -0.15) * how.a.w + how.a.x * 0.5;
    let much = select(1.0 + how.a.y, 1.0 + how.a.y * 2.0, how.a.y > 0.0);
    v = (v - 0.5) * much + 0.5;
    return vec4f(clamp(v, vec3f(0.0), vec3f(1.0)) * c.a, c.a);
}

// `a` is what the color is multiplied by, and `b` what's added to it.
@fragment fn tone(in: Corner) -> @location(0) vec4f {
    let c = here(in);
    return vec4f(clamp(plain(c) * how.a.xyz + how.b.xyz, vec3f(0.0), vec3f(1.0)) * c.a, c.a);
}

fn speck(p: vec2i) -> f32 {
    let seed = u32(how.b.x);
    return (chance(p, seed) + chance(p, seed + 0x5555u) + chance(p, seed + 0xAAAAu)) / 3.0;
}

// `a` is the strength and the size of the specks.
@fragment fn grain(in: Corner) -> @location(0) vec4f {
    let c = here(in);
    let p = stage_at(in) / max(how.a.y, 0.1);
    let cell = vec2i(floor(p));
    let f = smoothstep(vec2f(0.0), vec2f(1.0), fract(p));
    let n = mix(mix(speck(cell), speck(cell + vec2i(1, 0)), f.x), mix(speck(cell + vec2i(0, 1)), speck(cell + vec2i(1, 1)), f.x), f.y);
    return vec4f(clamp(plain(c) + (n - 0.5) * how.a.x, vec3f(0.0), vec3f(1.0)) * c.a, c.a);
}

// `a` is the strength, the size of the clear middle and the softness.
@fragment fn vignette(in: Corner) -> @location(0) vec4f {
    let c = here(in);
    let middle = how.stage.xy / 2.0;
    let out = length((stage_at(in) - middle) / middle) / 1.41421;
    let dark = how.a.x * smoothstep(how.a.y, how.a.y + max(how.a.z, 0.01), out);
    return vec4f(c.rgb * (1.0 - dark), c.a);
}
