// What the first run adds to a scene (`scene::title`, ADR-0034): a theme's name standing in its
// painting, the day coming up over it, the picture going out of focus behind a question, and one
// theme's place arriving over another's. It stands after `scene.wgsl` in a module of its own, so
// the everyday scene costs what it did.

struct Film {
    // How much of this picture has arrived over the one before, how far out of focus it is in
    // halvings, how dimmed, and how far the camera has gone in.
    picture: vec4f,
    // How much of the name shows, the depth it stands at, how far it still has to rise in points,
    // and how soft its cut is.
    name: vec4f,
    tone: vec4f,
    // Daylight, lamplight, how much of the window's panes and veil is in place, and nothing.
    light: vec4f,
}

@group(1) @binding(0) var<uniform> film: Film;
@group(1) @binding(1) var letters: texture_2d<f32>;
@group(1) @binding(2) var was: texture_2d<f32>;

// The blur at a question (`title::BLUR`): there the picture is as good as flat.
const SOFTEST: f32 = 4.3;
// The camera goes in on this spot, right of the middle where the subject stands.
const TOWARD: vec2f = vec2f(0.62, 0.52);

fn breath() -> vec2f {
    return vec2f(sin(scene.time * 0.11), cos(scene.time * 0.083)) * 0.25;
}

// `moved`, with the camera gone in: what is near grows more.
fn neared(uv: vec2f) -> vec2f {
    let look = (scene.pointer + breath()) * scene.motion.z;
    let flat_ = min(film.picture.y / SOFTEST, 1.0);
    var at = uv;
    for (var pass_ = 0; pass_ < 3; pass_++) {
        let near = mix(nearness(at), 0.45, flat_);
        at = uv + look * (near - 0.45) - (uv - TOWARD) * film.picture.w * near;
    }
    let near = smoothstep(scene.motion.y, 1.0, nearness(at));
    let gust = 0.6 + 0.4 * sin(scene.time * 0.31 + uv.x * 3.0);
    let sway = vec2f(
        sin(scene.time * 1.1 + uv.y * 9.0 + uv.x * 5.0),
        cos(scene.time * 0.83 + uv.x * 11.0) * 0.5,
    );
    return at + sway * near * scene.motion.x * gust;
}

// The painting out of focus: a ring of eight round the middle hides the small copies' squares.
fn softened(uv: vec2f) -> vec3f {
    let level = film.picture.y;
    var colour = painted(uv, level);
    if level > 0.0 {
        let spread = exp2(level) / scene.art * 1.1;
        for (var i = 0; i < 8; i++) {
            let turn = f32(i) * 0.7853982 + 0.39;
            colour += painted(uv + vec2f(cos(turn), sin(turn)) * spread, level);
        }
        colour /= 9.0;
    }
    return colour;
}

// How much of a depth is in front of the name.
fn before(near: f32) -> f32 {
    return smoothstep(film.name.y - film.name.w, film.name.y + film.name.w, near);
}

// The name stands in the world: what is nearer covers it and throws a soft shadow on it.
fn named(colour: vec3f, pixel: vec2f, uv: vec2f, near: f32) -> vec3f {
    if film.name.x <= 0.0 {
        return colour;
    }
    let start = covering(pixel);
    let fit = max(scene.size.x / scene.art.x, scene.size.y / scene.art.y);
    let z = film.name.y;
    let shift = (scene.pointer + breath()) * scene.motion.z * (z - 0.45)
        - (start - TOWARD) * film.picture.w * z;
    let seat = (pixel + shift * scene.art * fit - vec2f(0.0, film.name.z * scene.scale)) / scene.size;
    let ink = textureSampleLevel(letters, smooth_sampler, seat, 0.0).r * film.name.x;
    if ink <= 0.002 {
        return colour;
    }
    var shadow = 0.0;
    for (var i = 0; i < 12; i++) {
        let turn = f32(i) * 2.399963;
        let far = sqrt((f32(i) + 0.5) / 12.0) * 0.013;
        shadow += before(sharp_nearness(uv + vec2f(cos(turn), sin(turn) * 1.7) * far + vec2f(0.004, -0.004)));
    }
    let tone = film.tone.rgb * (1.0 - 0.42 * shadow / 12.0);
    return mix(colour, tone, ink * (1.0 - before(near)));
}

// As the app opens the lamps come on first, then the day reaches in from far to near.
fn woken(colour: vec3f, uv: vec2f, near: f32) -> vec3f {
    if film.light.x >= 1.0 {
        return colour;
    }
    let ratio = vec2f(scene.art.x / scene.art.y, 1.0);
    var seen_ = 0.0;
    for (var i = 0u; i < u32(scene.counts.y); i++) {
        let light = scene.lights[i];
        let away = length((uv - light.xy) * ratio) / (light.z * 1.5);
        seen_ = max(seen_, exp(-away * away * 1.7) * film.light.y);
    }
    let day = smoothstep(near * 0.55, near * 0.55 + 0.45, film.light.x);
    return colour * mix(seen_, 1.0, day);
}

@fragment
fn titled(@builtin(position) place: vec4f) -> @location(0) vec4f {
    let pixel = place.xy;
    let uv = neared(covering(pixel));
    let near = mix(sharp_nearness(uv), 0.4, min(film.picture.y / SOFTEST, 1.0));
    var colour = named(softened(uv), pixel, uv, near);
    colour = mix(colour, lit(colour, uv), film.light.y);
    colour = misted(colour, uv, near);
    colour = rained(colour, pixel, near);
    colour = drifted(colour, pixel, near);
    colour = woken(colour, uv, near) * (1.0 - film.picture.z);
    colour = mix(colour, scene.tint.rgb, scene.tint.a * film.light.z);
    if film.light.z > 0.0 {
        colour = glazed(colour, pixel, film.light.z);
    }
    let drawn = grained(colour, pixel);
    if film.picture.x >= 1.0 {
        return drawn;
    }
    // A new place arrives from its far end to its near one.
    let late = near * 0.78 + clouds(uv * 5.0) * 0.22;
    let here = smoothstep(late, late + 0.25, film.picture.x * 1.25);
    let last = textureSampleLevel(was, smooth_sampler, pixel / scene.size, 0.0);
    return mix(last, drawn, here);
}
