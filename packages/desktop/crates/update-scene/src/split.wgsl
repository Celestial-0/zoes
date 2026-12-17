struct Sprite {
    center: vec2f,
    size: f32,
    angle: f32,
    squash: f32,
    tile: u32,
    clip: f32,
    padding: f32,
}

const sprite_count = 73u;

struct Frame {
    size: vec2f,
    sweep: f32,
    padding: f32,
    sprites: array<Sprite, sprite_count>,
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;

struct Vertex {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    @location(1) @interpolate(flat) id: u32,
    @location(2) @interpolate(flat) tint: vec4f,
    @location(3) @interpolate(flat) flare: f32,
    @location(4) @interpolate(flat) cells: f32,
    @location(5) clip_distance: f32,
    @location(6) point: vec2f,
}

fn hash(input: u32) -> f32 {
    var n = input;
    n = (n ^ (n >> 16u)) * 0x7feb352du;
    n = (n ^ (n >> 15u)) * 0x846ca68bu;
    return f32(n ^ (n >> 16u)) / 4294967296.;
}

fn bayer(cell: vec2f) -> f32 {
    let matrix = array(0., 8., 2., 10., 12., 4., 14., 6., 3., 11., 1., 9., 15., 7., 13., 5.);
    let index = vec2u(abs(cell)) % vec2u(4);
    return matrix[index.y * 4u + index.x];
}

@vertex
fn vertex(@builtin(vertex_index) corner: u32, @builtin(instance_index) id: u32) -> Vertex {
    let uv = vec2f(f32(corner & 1u), f32(corner >> 1u));
    var out: Vertex;
    out.id = id;
    out.uv = uv;
    var pos = uv * frame.size;
    if id > 0u && id <= sprite_count {
        let sprite = frame.sprites[id - 1u];
        let local = (uv - vec2f(.5, .54)) * sprite.size * vec2f(1. + sprite.squash, 1. - sprite.squash);
        let c = cos(sprite.angle);
        let s = sin(sprite.angle);
        pos = sprite.center + mat2x2f(c, s, -s, c) * local;
        let tile = vec2f(f32(sprite.tile % 6u), f32(sprite.tile / 6u));
        out.uv = (tile + clamp(uv, vec2f(0.003125), vec2f(0.996875))) / 6.;
        out.clip_distance = pos.y - sprite.clip;
    } else if id > sprite_count {
        let i = (id - sprite_count - 1u) * 7u;
        let t = frame.sweep;
        let angle = hash(i) * 3.141593;
        let power = hash(i + 2u);
        let hue = hash(i + 3u);
        let origin = frame.size * vec2f(.5, 1.);
        let travel = t * (1.02 + .65 * hash(i + 1u));
        let r = travel * (.21 + .76 * sqrt(hash(i + 4u))) + t * t * .46;
        out.flare = pow(power, 70.);
        let cells = 1. + 2. * floor(power * power * 2. + 12. * out.flare);
        pos = origin + vec2f(cos(angle), -sin(angle)) * r * length(origin) + (uv - .5) * cells * 2.;
        out.point = pos;
        out.uv = uv * cells;
        out.cells = cells;
        var color = mix(vec3f(.35, .64, 1.), vec3f(1., .96, .92), smoothstep(.04, .5, hue));
        color = mix(color, vec3f(1., .42, .18), smoothstep(.6, 1., hue));
        let light = (.21 + power * .78) * (.76 + .24 * sin(hash(i + 5u) * 80. + t * 18.));
        out.tint = vec4f(color, light * smoothstep(.025, .30, t) * (1. - smoothstep(.57, 1., t)));
    }
    out.position = vec4f(pos / frame.size * vec2f(2., -2.) + vec2f(-1., 1.), 0., 1.);
    return out;
}

fn cover_alpha(point: vec2f) -> f32 {
    let center = frame.size * vec2f(.5, 1.);
    let radius = length(center) * 1.4 * pow(frame.sweep, 1.55);
    return saturate((distance(point, center) - radius + 80.) / 130.);
}

fn background(uv: vec2f) -> vec4f {
    let d = length((uv - vec2f(.5, 1.05)) / vec2f(.5, 1.05)) * .707107;
    var color = mix(vec3f(82., 64., 116.), vec3f(33., 28., 50.), saturate(d / .55));
    color = mix(color, vec3f(17., 16., 27.), saturate((d - .55) / .45));
    let cell = floor(uv * frame.size * .5);
    let p = cell * 2. / frame.size;
    let crest = .47 + .15 * sin(7. * p.x - 1.) + .09 * sin(12. * p.x + .9);
    let density = (.21 + .5 * abs(p.x - .5)) * exp(-abs(p.y - crest) * 8.);
    color = mix(color, vec3f(172., 148., 255.), saturate(density * 16. - bayer(cell)) * .408);
    return vec4f(color / 255., 1.) * select(1., cover_alpha(uv * frame.size), frame.sweep > 0.);
}

@fragment
fn fragment(v: Vertex) -> @location(0) vec4f {
    if v.id == 0u { return background(v.uv); }
    if v.id <= sprite_count {
        if v.clip_distance > 0. { discard; }
        let color = textureSampleLevel(atlas, atlas_sampler, v.uv, 0.);
        return vec4f(color.rgb * color.a, color.a);
    }
    let cells = v.cells;
    let cell = floor(v.uv) - floor(cells * .5);
    let threshold = (bayer(cell) + .5) / 16.;
    let p = abs(cell) * 2. / cells;
    let r = length(p);
    let halo = exp(-r * 4.6);
    let rays = (1. - smoothstep(.54, 1., r)) * exp(-min(p.x, p.y) * (5. + 25. * r));
    let coverage = max(halo, rays * (.25 + v.flare));
    let alpha = smoothstep(threshold - .08, threshold + .08, coverage) * v.tint.a;
    // Add light over the opaque cover, but keep the stars visible in the transparent opening.
    return vec4f(mix(v.tint.rgb, vec3f(1.), .82 * v.flare * halo), 1. - cover_alpha(v.point)) * alpha;
}
