// A skin's scene (`skin::scene`): one painting under the whole window, alive by its depth, with
// the window's panes as frosted glass over it. The panes come from the shell; everything else is
// numbers the skin names. Colours are encoded numbers in the window's colour space, mixed as they
// are, as the window mixes them.
//
// Two passes: `frost` draws the scene blurred into a small picture, and `shade` draws the window,
// taking the glass from it. What a pane hides wholly is never drawn sharp.

struct Pane {
    // Left, top, width and height in pixels.
    rect: vec4f,
    // Corner radius in pixels, how much an agent is at work in it (0 to 1), how much of the glass shows (0 to 1), and
    // how far the pane is turned about its middle, in radians clockwise.
    look: vec4f,
}

struct Scene {
    size: vec2f,
    art: vec2f,
    pointer: vec2f,
    time: f32,
    // Pixels a point.
    scale: f32,
    // Amount, slant, speed, and the nearest depth it falls in front of (1 is the glass).
    rain: vec4f,
    // Amount, how high it lies (0 to 1 up the picture), speed, and nothing.
    mist: vec4f,
    // And how warm a low sun makes the picture, 0 to 1.
    mist_colour: vec4f,
    // Amount, kind (1 snow, 2 embers, 3 petals, 4 dust), size, speed.
    drift: vec4f,
    drift_colour: vec4f,
    // Leaves and cloth: how far they sway, from this depth on; how far the pointer moves it; and
    // how much of the night there is over the day, 0 to 1.
    motion: vec4f,
    // The glass's tint, with how much of its colour lies over the open picture, and its bright edge.
    tint: vec4f,
    edge: vec4f,
    // Place in the picture, radius, strength; then colour and how much it flickers.
    lights: array<vec4f, 4>,
    light_colours: array<vec4f, 4>,
    // How many panes and lights there are, how opaque the glass's tint is, and how much of the
    // rain and flakes falls in a pane at work.
    counts: vec4f,
    panes: array<Pane, 16>,
    // The least and the most light the picture behind the glass keeps, which the text on it was
    // checked against (none held while the most is 0); the light of the glass itself there, under
    // its tint; and nothing.
    holds: vec4f,
    // How the glass is: how blurred the picture is behind it, as a smaller copy of the picture (0
    // is sharp); how many times smaller than the window the copy is that `frost` draws; how much
    // of a shadow a pane throws, 0 to 1; and nothing.
    glass: vec4f,
}

@group(0) @binding(0) var<uniform> scene: Scene;
@group(0) @binding(1) var art: texture_2d<f32>;
@group(0) @binding(2) var depth: texture_2d<f32>;
@group(0) @binding(3) var smooth_sampler: sampler;
@group(0) @binding(4) var frosted: texture_2d<f32>;
@group(0) @binding(5) var night: texture_2d<f32>;

@vertex
fn cover(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4f(corner * 2.0 - 1.0, 0.0, 1.0);
}

// How much colour the frosted picture gains where it is nearly grey, and less the more it has: the
// tint over it takes most of that away again, and grey glass reads as fog. Measured beside Apple's
// glass over the same paintings, under a tint as opaque as `VIVID_UNDER`; a thinner one takes less
// away, so less is given.
const VIVID: f32 = 1.35;
const VIVID_UNDER: f32 = 0.64;
// Below this blur what falls in the picture is seen through the glass, the more the clearer it is.
const FALLS_THROUGH: f32 = 2.0;
// Beyond this share of the light it may have, the frosted picture nears the most of it slowly, so
// a lamp still has a middle.
const KNEE: f32 = 0.6;
// How much more the glass takes of a lamp's weaker colours than of its strongest.
const DENSE: f32 = 0.9;
// How strongly rain and flakes show in a pane at work.
const AT_WORK: f32 = 0.6;

// What a low sun does to the picture at its warmest (`skin::picture::WARM`).
const WARM: vec3f = vec3f(1.08, 0.96, 0.82);

// The painting: the day's, the night's, or one through the other as the sun goes.
fn painted(uv: vec2f, level: f32) -> vec3f {
    var colour = textureSampleLevel(art, smooth_sampler, uv, level).rgb;
    if scene.motion.w > 0.0 {
        colour = mix(colour, textureSampleLevel(night, smooth_sampler, uv, level).rgb, scene.motion.w);
    }
    return colour * mix(vec3f(1.0), WARM, scene.mist_colour.a);
}

fn hash(p: vec2f) -> f32 {
    var q = fract(vec3f(p.xyx) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn noise(p: vec2f) -> f32 {
    let cell = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hash(cell), hash(cell + vec2f(1.0, 0.0)), u.x),
        mix(hash(cell + vec2f(0.0, 1.0)), hash(cell + vec2f(1.0, 1.0)), u.x),
        u.y,
    );
}

fn clouds(p: vec2f) -> f32 {
    return noise(p) * 0.55 + noise(p * 2.1 + 7.3) * 0.3 + noise(p * 4.3 + 3.1) * 0.15;
}

// Near is 1, far is 0. What moves goes by the eased depth, whose edges lie a little outside those
// of what is near and slope gently, so an outline is never torn as it moves (`eased`); what falls
// behind goes by the sharp one.
fn nearness(uv: vec2f) -> f32 {
    return textureSampleLevel(depth, smooth_sampler, uv, 0.0).r;
}

fn sharp_nearness(uv: vec2f) -> f32 {
    return textureSampleLevel(depth, smooth_sampler, uv, 0.0).g;
}

// Where in the picture a pixel looks: covering the window, a little inside its edges so that
// parallax never runs off it.
fn covering(pixel: vec2f) -> vec2f {
    let fit = max(scene.size.x / scene.art.x, scene.size.y / scene.art.y);
    let shown = scene.size / (scene.art * fit);
    // The subject stands right of centre: keep that side when the window is narrow.
    let start = vec2f((1.0 - shown.x) * 0.72, (1.0 - shown.y) * 0.5);
    let uv = start + pixel / scene.size * shown;
    return 0.5 + (uv - 0.5) * 0.972;
}

// Follows the pointer by depth, and lets what is near sway.
fn moved(uv: vec2f) -> vec2f {
    let breath = vec2f(sin(scene.time * 0.11), cos(scene.time * 0.083)) * 0.25;
    let look = (scene.pointer + breath) * scene.motion.z;
    var at = uv;
    for (var pass_ = 0; pass_ < 3; pass_++) {
        at = uv + look * (nearness(at) - 0.45);
    }
    let near = smoothstep(scene.motion.y, 1.0, nearness(at));
    let gust = 0.6 + 0.4 * sin(scene.time * 0.31 + uv.x * 3.0);
    let sway = vec2f(
        sin(scene.time * 1.1 + uv.y * 9.0 + uv.x * 5.0),
        cos(scene.time * 0.83 + uv.x * 11.0) * 0.5,
    );
    return at + sway * near * scene.motion.x * gust;
}

// Lights breathe over what they fall on.
fn lit(colour: vec3f, uv: vec2f) -> vec3f {
    var out = colour;
    let ratio = vec2f(scene.art.x / scene.art.y, 1.0);
    for (var i = 0u; i < u32(scene.counts.y); i++) {
        let light = scene.lights[i];
        let tone = scene.light_colours[i];
        let waver = noise(vec2f(scene.time * 3.1, f32(i) * 17.0)) - 0.5
            + (noise(vec2f(scene.time * 11.0, f32(i) * 5.0)) - 0.5) * 0.35;
        let away = length((uv - light.xy) * ratio) / light.z;
        let glow = exp(-away * away * 2.6);
        out += tone.rgb * glow * light.w * (0.55 + tone.a * waver) * (0.35 + colour);
    }
    return out;
}

fn misted(colour: vec3f, uv: vec2f, near: f32) -> vec3f {
    if scene.mist.x <= 0.0 {
        return colour;
    }
    let t = scene.time * scene.mist.z;
    let wisp = clouds(vec2f(uv.x * 3.4 - t * 0.05, uv.y * 6.0 + t * 0.012) + clouds(uv * 5.0 + t * 0.03) * 0.8);
    let low = smoothstep(1.0 - scene.mist.y, 1.0, uv.y + 0.12);
    let behind = 1.0 - smoothstep(0.45, 0.85, near);
    let amount = scene.mist.x * smoothstep(0.38, 0.85, wisp) * (0.25 + 0.75 * low) * behind;
    return mix(colour, scene.mist_colour.rgb, clamp(amount, 0.0, 0.8));
}

fn streaks(pixel: vec2f, cell: vec2f, speed: f32, seed: f32) -> f32 {
    let points = pixel / scene.scale;
    let slanted = vec2f(points.x + points.y * scene.rain.y, points.y);
    let column = floor(slanted.x / cell.x);
    let lane = hash(vec2f(column, seed));
    let fall = slanted.y / cell.y - scene.time * speed * (0.8 + 0.4 * lane) + lane * 31.0;
    let drop = hash(vec2f(column, floor(fall) + seed));
    let along = fract(fall);
    let across = abs(fract(slanted.x / cell.x) - 0.2 - drop * 0.6) * cell.x;
    let thin = smoothstep(0.85, 0.15, across);
    let tail = smoothstep(0.0, 0.75, along) * smoothstep(1.0, 0.94, along);
    return thin * tail * step(0.45, drop) * drop;
}

fn rained(colour: vec3f, pixel: vec2f, near: f32) -> vec3f {
    if scene.rain.x <= 0.0 {
        return colour;
    }
    let open = 1.0 - smoothstep(scene.rain.w - 0.08, scene.rain.w + 0.02, near);
    let far = streaks(pixel, vec2f(7.0, 74.0), 5.6 * scene.rain.z, 3.0) * 0.20 * (1.0 - smoothstep(0.1, 0.5, near));
    let middle = streaks(pixel, vec2f(17.0, 130.0), 5.0 * scene.rain.z, 11.0) * 0.26 * (1.0 - smoothstep(0.45, 0.8, near));
    let close = streaks(pixel, vec2f(53.0, 260.0), 4.2 * scene.rain.z, 29.0) * 0.20;
    let light = 0.35 + 0.65 * dot(colour, vec3f(0.3, 0.6, 0.1));
    return colour + vec3f(0.78, 0.88, 1.0) * (far + middle + close) * scene.rain.x * open * light * 1.6;
}

fn flakes(pixel: vec2f, cell: f32, speed: f32, seed: f32) -> vec2f {
    let kind = scene.drift.y;
    var at = pixel / scene.scale;
    let t = scene.time * scene.drift.w * speed;
    let rises = select(1.0, -1.0, kind == 2.0);
    let wind = select(0.25, 0.7, kind == 3.0);
    at -= vec2f(t * wind * 14.0, t * 14.0 * rises * select(1.0, 0.22, kind == 4.0));
    let home = floor(at / cell);
    let luck = vec2f(hash(home + seed), hash(home + seed + 9.7));
    if luck.x > 0.42 {
        return vec2f(0.0);
    }
    let round = scene.time * (0.4 + luck.y) + luck.y * 40.0;
    // It stays at least 0.16 of its cell from the cell's edge and is no wider than that, so the
    // edge never cuts it.
    let spot = (0.5 + (luck - vec2f(0.21, 0.5)) * 0.42 + vec2f(sin(round), cos(round * 0.7)) * 0.13) * cell;
    var away = at - home * cell - spot;
    var width = min(scene.drift.z * (0.6 + luck.y * 0.8), 0.16 * cell);
    if kind == 3.0 {
        // A petal turns as it falls.
        let turn = vec2f(cos(round), sin(round));
        away = vec2f(dot(away, turn), dot(away, vec2f(-turn.y, turn.x)) * (1.5 + 1.2 * abs(sin(round * 1.3))));
    }
    let shape = smoothstep(width, width * select(0.1, 0.72, kind == 3.0), length(away));
    let blink = select(1.0, 0.45 + 0.55 * sin(round * 3.0), kind == 2.0 || kind == 4.0);
    return vec2f(shape * max(blink, 0.0), luck.y);
}

fn drifted(colour: vec3f, pixel: vec2f, near: f32) -> vec3f {
    if scene.drift.x <= 0.0 {
        return colour;
    }
    let far = flakes(pixel, 46.0, 0.6, 2.0) * vec2f(0.5 * (1.0 - smoothstep(0.35, 0.7, near)), 1.0);
    let middle = flakes(pixel * 0.72, 74.0, 1.0, 13.0) * vec2f(0.8, 1.0);
    let close = flakes(pixel * 0.42, 118.0, 1.3, 31.0) * vec2f(0.55, 1.0);
    let amount = clamp(max(max(far.x, middle.x), close.x) * scene.drift.x, 0.0, 1.0);
    let tone = scene.drift_colour.rgb * (0.8 + 0.35 * middle.y);
    if scene.drift.y == 2.0 || scene.drift.y == 4.0 {
        return colour + tone * amount;
    }
    return mix(colour, tone, amount * scene.drift_colour.a);
}

// How much light a colour gives, 0 to 1, as contrast is measured (`theme::contrast_ratio`).
const WEIGHTS: vec3f = vec3f(0.2126, 0.7152, 0.0722);
fn light_of(colour: vec3f) -> f32 {
    let low = colour / 12.92;
    let high = pow((max(colour, vec3f(0.0)) + 0.055) / 1.055, vec3f(2.4));
    return dot(select(high, low, colour <= vec3f(0.04045)), WEIGHTS);
}

// A share of the most there may be: as it is up to the knee, and never past 1.
fn eased_in(share: f32) -> f32 {
    let over = max(share - KNEE, 0.0);
    return min(share, KNEE) + (1.0 - KNEE) * over / (over + 1.0 - KNEE);
}

// `colour` as far toward black or white as gives it the light `wanted` under `tint`, which halving
// finds.
fn lit_to(colour: vec3f, wanted: f32, toward: vec3f, tint: vec4f) -> vec3f {
    var share = vec2f(0.0, 1.0);
    for (var i = 0; i < 8; i++) {
        let middle = (share.x + share.y) * 0.5;
        let beyond = light_of(mix(mix(colour, toward, middle), tint.rgb, tint.a)) > wanted;
        if beyond == (toward.x > 0.5) {
            share.y = middle;
        } else {
            share.x = middle;
        }
    }
    return mix(colour, toward, share.y);
}

// The frosted picture in fuller colour, and no lighter or darker than the text on it was checked
// against: a lamp's glow and the mist are not in the painting that was measured. `scene::as_glass`
// is the same for what draws glass without this shader.
fn as_glass(colour: vec3f) -> vec3f {
    let least = scene.holds.x;
    let most = scene.holds.y;
    let strongest = max(max(colour.r, colour.g), max(colour.b, 0.001));
    let grey = vec3f(dot(colour, WEIGHTS));
    let full = 1.0 - min(min(colour.r, colour.g), colour.b) / strongest;
    // How far past it a lamp's middle is.
    let glare = smoothstep(1.0, 4.0, light_of(colour) / max(most, 0.001)) * step(0.0001, most);
    let vividness = VIVID * min(scene.counts.z / VIVID_UNDER, 1.0);
    let gain = 1.0 + vividness * (1.0 - full) * (1.0 - glare);
    // Past 1 until it is darkened below: cut there, a flame's orange turns yellow. Dark glass takes
    // most of what a light has least of, so a flame darkens to amber; only made less, to olive.
    let full_colour = max(mix(grey, colour, gain), vec3f(0.0));
    let brightest = max(max(full_colour.r, full_colour.g), max(full_colour.b, 0.001));
    let vivid = brightest * pow(full_colour / brightest, vec3f(1.0 + DENSE * glare));
    let light = light_of(vivid);
    if most <= 0.0 {
        return vivid;
    }
    var wanted = light;
    var toward = vec3f(0.0);
    if light > most * KNEE {
        wanted = most * eased_in(light / most);
    }
    if light * KNEE < least {
        wanted = least / eased_in(least / max(light, 0.0001));
        toward = vec3f(1.0);
    }
    var held = vivid;
    if wanted != light {
        held = lit_to(vivid, wanted, toward, vec4f(0.0));
    }
    // Two colours as light as each other are not so under a tint, and that is what text stands on.
    let tint = vec4f(scene.tint.rgb, scene.counts.z);
    let ground = light_of(mix(held, tint.rgb, tint.a));
    if least > 0.0 && ground < scene.holds.z {
        held = lit_to(held, scene.holds.z, vec3f(1.0), tint);
    }
    if least <= 0.0 && ground > scene.holds.z {
        held = lit_to(held, scene.holds.z, vec3f(0.0), tint);
    }
    return held;
}

// The scene behind the glass: a ring of eight round the middle hides the small copy's squares.
// Clear glass shows it as `seen` does.
@fragment
fn frost(@builtin(position) place: vec4f) -> @location(0) vec4f {
    let level = scene.glass.x;
    let pixel = place.xy * scene.glass.y;
    let uv = moved(covering(pixel));
    var colour = painted(uv, level);
    if level > 0.0 {
        let spread = exp2(level) / scene.art * 1.1;
        for (var i = 0; i < 8; i++) {
            let turn = f32(i) * 0.7853982 + 0.39;
            let at = uv + vec2f(cos(turn), sin(turn)) * spread;
            colour += painted(at, level);
        }
        colour /= 9.0;
    }
    let clear = clamp(1.0 - level / FALLS_THROUGH, 0.0, 1.0);
    let near = mix(0.2, sharp_nearness(uv), clear);
    colour = misted(lit(colour, uv), uv, near);
    if clear > 0.0 {
        colour = mix(colour, drifted(rained(colour, pixel, near), pixel, near), clear);
    }
    return vec4f(as_glass(colour), 1.0);
}

// How far a pixel is from a pane's edge: below nothing inside.
fn outside(pixel: vec2f, pane: Pane) -> f32 {
    let reach = pane.rect.zw * 0.5;
    let across = pixel - pane.rect.xy - reach;
    let turn = vec2f(cos(pane.look.w), sin(pane.look.w));
    let straight = vec2f(across.x * turn.x + across.y * turn.y, across.y * turn.x - across.x * turn.y);
    let corner = abs(straight) - reach + pane.look.x;
    return length(max(corner, vec2f(0.0))) + min(max(corner.x, corner.y), 0.0) - pane.look.x;
}

// The sharp scene at a pixel.
fn seen(pixel: vec2f) -> vec3f {
    let uv = moved(covering(pixel));
    let near = sharp_nearness(uv);
    var colour = lit(painted(uv, 0.0), uv);
    colour = misted(colour, uv, near);
    colour = rained(colour, pixel, near);
    return drifted(colour, pixel, near);
}

// The window's panes over what is behind them, `colour`; `shown` of each as it says, 0 to 1.
fn glazed(behind: vec3f, pixel: vec2f, shown: f32) -> vec3f {
    var colour = behind;
    for (var i = 0u; i < u32(scene.counts.x); i++) {
        let pane = scene.panes[i];
        let shows = pane.look.z * shown;
        let away = outside(pixel, pane) / scene.scale;
        if away > 26.0 {
            continue;
        }
        let inside = clamp(0.5 - away * scene.scale, 0.0, 1.0);
        // A soft shadow lifts the glass off the picture.
        let shadow = 0.30 * scene.glass.z * exp(-max(away, 0.0) * 0.16);
        colour *= 1.0 - shadow * shows * (1.0 - inside);
        if inside <= 0.0 {
            continue;
        }
        // The rim bends what is behind it.
        let middle = pane.rect.xy + pane.rect.zw * 0.5;
        let bend = exp(min(away, 0.0) * 0.22) * 9.0 * scene.scale;
        let through = pixel + normalize(pixel - middle + 0.001) * -bend;
        var glass = textureSampleLevel(frosted, smooth_sampler, through / scene.size, 0.0).rgb;
        glass = mix(glass, scene.tint.rgb, scene.counts.z);
        let works = pane.look.y * scene.counts.w;
        if works > 0.0 {
            // What falls in the picture falls in the glass too, faint enough to type over.
            let fallen = drifted(rained(glass, pixel, 0.0), pixel, 0.0);
            glass = mix(glass, fallen, works * AT_WORK);
        }
        // Light catches the top edge and fades down the sides, a hair wide.
        let down = clamp((pixel.y - pane.rect.y) / pane.rect.w, 0.0, 1.0);
        let rim = smoothstep(0.9, 0.1, abs(away + 0.5));
        glass += scene.edge.rgb * scene.edge.a * rim * mix(1.0, 0.28, down);
        colour = mix(colour, glass, inside * shows);
    }
    return colour;
}

// A grain finer than one step of 8 bits, so dark gradients never band.
fn grained(colour: vec3f, pixel: vec2f) -> vec4f {
    let grain = (hash(pixel + fract(scene.time) * 61.0) - 0.5) / 255.0;
    return vec4f(clamp(colour + grain, vec3f(0.0), vec3f(1.0)), 1.0);
}

@fragment
fn shade(@builtin(position) place: vec4f) -> @location(0) vec4f {
    let pixel = place.xy;
    var hidden = false;
    for (var i = 0u; i < u32(scene.counts.x); i++) {
        let pane = scene.panes[i];
        hidden = hidden || (pane.look.z >= 1.0 && outside(pixel, pane) < -1.0);
    }
    var colour = vec3f(0.0);
    if !hidden {
        colour = mix(seen(pixel), scene.tint.rgb, scene.tint.a);
    }
    return grained(glazed(colour, pixel, 1.0), pixel);
}
