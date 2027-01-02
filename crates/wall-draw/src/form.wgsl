// One shape over all of a picture: what it is filled with, and its outline along the inner side of its edge.

struct Shape {
    // Both with how much they cover: nothing when there is none.
    fill: vec4f,
    line: vec4f,
    // All of these are in points of the picture.
    half: vec2f,
    round: f32,
    width: f32,
    rough: f32,
    stroke: f32,
    form: u32,
    chance: u32,
}

@group(0) @binding(0) var<uniform> shape: Shape;

// One triangle that is larger than the picture.
@vertex
fn corner(@builtin(vertex_index) at: u32) -> @builtin(position) vec4f {
    return vec4f(f32(at & 1u) * 4.0 - 1.0, f32(at >> 1u) * 4.0 - 1.0, 0.0, 1.0);
}

// How far a point is from the nearest edge: more than nothing in the shape, less beside it.
fn depth(from_middle: vec2f) -> f32 {
    let half = shape.half;
    let at = abs(from_middle);
    switch shape.form {
        case 0u: {
            let beyond = at - half + shape.round;
            return shape.round - length(max(beyond, vec2f())) - min(max(beyond.x, beyond.y), 0.0);
        }
        case 1u: {
            // In a circle this is to the point, in an ellipse near its edge.
            let part = length(at / half);
            let steep = length(at / (half * half));
            return select(part * (1.0 - part) / steep, min(half.x, half.y), steep == 0.0);
        }
        default: {
            let side = vec2f(half.y, half.x / 2.0);
            return min(half.y - at.y, (half.x * half.y - dot(at, side)) / length(side));
        }
    }
}

// From 0 to 1, another number for each: PCG (RXS M XS, 32 bit).
fn chance(number: u32) -> f32 {
    let state = number * 747796405u + 2891336453u;
    let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return f32((word >> 22u) ^ word) / 4294967295.0;
}

fn covered(depth: f32) -> f32 {
    return clamp(depth + 0.5, 0.0, 1.0);
}

@fragment
fn colour(@builtin(position) at: vec4f) -> @location(0) vec4f {
    var depth = depth(at.xy - shape.half);
    if shape.rough > 0.0 {
        // Strokes that go up to the right: each of them begins elsewhere.
        let stroke = u32((at.x + at.y) / shape.stroke);
        depth -= shape.rough * chance(stroke + shape.chance * 65536u);
    }
    let all = covered(depth);
    let line = shape.line.a * min(all, covered(shape.width - depth));
    let fill = shape.fill.a * (all - line);
    return vec4f(shape.line.rgb * line + shape.fill.rgb * fill, line + fill);
}
