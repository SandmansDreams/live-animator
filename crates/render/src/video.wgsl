// Turns a decoded picture into ordinary color, shrinking it on the way if it's shown small.

struct How {
    // Rows of the matrix from Y'CbCr to RGB, each with what to add at the end.
    red: vec4f,
    green: vec4f,
    blue: vec4f,
    // Rows of the matrix from the picture's own primary colors to sRGB's.
    to_red: vec4f,
    to_green: vec4f,
    to_blue: vec4f,
    // 0: ordinary, 1: HLG, 2: PQ, 3: linear.
    curve: u32,
    // Whether the color needs converting in linear light at all.
    linear: u32,
    // Two bytes for each sample.
    wide: u32,
    // How many places to average each way.
    taps: u32,
    // The largest value a sample can have, over 255.
    peak: f32,
    is_rgb: u32,
    has_alpha: u32,
}

@group(0) @binding(0) var first: texture_2d<f32>;
@group(0) @binding(1) var second: texture_2d<f32>;
@group(0) @binding(2) var third: texture_2d<f32>;
@group(0) @binding(3) var see_through: texture_2d<f32>;
@group(0) @binding(4) var smoothly: sampler;
@group(0) @binding(5) var<uniform> how: How;

struct Corner {
    @builtin(position) at: vec4f,
    @location(0) place: vec2f,
}

@vertex fn corners(@builtin(vertex_index) n: u32) -> Corner {
    let p = vec2f(f32((n << 1u) & 2u), f32(n & 2u));
    return Corner(vec4f(p * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0), p);
}

fn sample(v: vec4f) -> f32 {
    if how.wide == 1u {
        return (v.r + v.g * 256.0) / how.peak;
    }
    return v.r;
}

fn hlg(v: vec3f) -> vec3f {
    let low = v * v / 3.0;
    let high = (exp((v - 0.55991073) / 0.17883277) + 0.28466892) / 12.0;
    let scene = select(high, low, v <= vec3f(0.5));
    let light = dot(scene, vec3f(0.2627, 0.678, 0.0593));
    // 203 nits, the usual brightness of white, becomes 1. The brightest it goes is 1000.
    return scene * pow(max(light, 1e-6), 0.2) * (1000.0 / 203.0);
}

fn pq(v: vec3f) -> vec3f {
    let p = pow(max(v, vec3f(0.0)), vec3f(1.0 / 78.84375));
    let nits = 10000.0 * pow(max(p - 0.8359375, vec3f(0.0)) / (18.8515625 - 18.6875 * p), vec3f(1.0 / 0.1593017578125));
    return nits / 203.0;
}

fn decode(v: vec3f) -> vec3f {
    if how.curve == 1u { return hlg(v); }
    if how.curve == 2u { return pq(v); }
    if how.curve == 3u { return v; }
    return select(pow((v + 0.055) / 1.055, vec3f(2.4)), v / 12.92, v <= vec3f(0.04045));
}

fn encode(v: vec3f) -> vec3f {
    return select(1.055 * pow(max(v, vec3f(0.0)), vec3f(1.0 / 2.4)) - 0.055, v * 12.92, v <= vec3f(0.0031308));
}

// Highlights brighter than an ordinary screen can show ease off instead of being cut off.
fn ease(v: vec3f) -> vec3f {
    let top = max(v.r, max(v.g, v.b));
    let start = 0.75;
    if top <= start { return v; }
    let eased = start + (1.0 - start) * (1.0 - exp(-(top - start) / (1.0 - start)));
    return v * (eased / top);
}

fn color_at(p: vec2f) -> vec4f {
    let a = textureSampleLevel(first, smoothly, p, 0.0);
    var c = a;
    if how.is_rgb == 0u {
        let v = vec4f(sample(a), sample(textureSampleLevel(second, smoothly, p, 0.0)), sample(textureSampleLevel(third, smoothly, p, 0.0)), 1.0);
        c = vec4f(clamp(vec3f(dot(how.red, v), dot(how.green, v), dot(how.blue, v)), vec3f(0.0), vec3f(1.0)), 1.0);
        if how.has_alpha == 1u {
            c.a = sample(textureSampleLevel(see_through, smoothly, p, 0.0));
        }
    }
    if how.linear == 1u {
        let v = decode(c.rgb);
        var turned = max(vec3f(dot(how.to_red.rgb, v), dot(how.to_green.rgb, v), dot(how.to_blue.rgb, v)), vec3f(0.0));
        if how.curve == 1u || how.curve == 2u {
            turned = ease(turned);
        }
        c = vec4f(clamp(encode(turned), vec3f(0.0), vec3f(1.0)), c.a);
    }
    return c;
}

@fragment fn convert(in: Corner) -> @location(0) vec4f {
    let step = vec2f(dpdx(in.place.x), dpdy(in.place.y)) / f32(how.taps);
    let start = in.place - step * (f32(how.taps) - 1.0) / 2.0;
    var total = vec4f(0.0);
    for (var y = 0u; y < how.taps; y++) {
        for (var x = 0u; x < how.taps; x++) {
            let c = color_at(start + step * vec2f(f32(x), f32(y)));
            total += vec4f(c.rgb * c.a, c.a);
        }
    }
    if total.a <= 0.0 { return vec4f(0.0); }
    return vec4f(total.rgb / total.a, total.a / f32(how.taps * how.taps));
}
