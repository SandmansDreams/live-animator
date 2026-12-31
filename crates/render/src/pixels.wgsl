// Shrinks a painted drawing, so that it's still smooth when it's shown small.

// One piece of it at a time. Each is where it would be if pieces were laid out over the whole drawing.
@group(0) @binding(0) var piece: texture_2d<f32>;
// How many pixels each way become one.
override by: u32 = 2u;

@vertex fn corners(@builtin(vertex_index) n: u32) -> @builtin(position) vec4f {
    let p = vec2f(f32((n << 1u) & 2u), f32(n & 2u));
    return vec4f(p * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0);
}

@fragment fn shrink(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let first = (vec2u(at.xy) * by) % textureDimensions(piece);
    var total = vec4f(0.0);
    for (var y = 0u; y < by; y++) {
        for (var x = 0u; x < by; x++) {
            let c = textureLoad(piece, first + vec2u(x, y), 0);
            total += vec4f(c.rgb * c.a, c.a);
        }
    }
    if total.a <= 0.0 { return vec4f(0.0); }
    return vec4f(total.rgb / total.a, total.a / f32(by * by));
}
