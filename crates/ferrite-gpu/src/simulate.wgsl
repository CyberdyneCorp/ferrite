// Simulates a graph level by level, and adds up the signature of each place. The results must equal
// those of ferrite-sim bit by bit, which a test checks.

// Equal to BATCH_WORDS, so that one workgroup computes one place.
const WORDS: u32 = 64u;
// The most workgroups in one direction of a dispatch.
const ROW: u32 = 65535u;

struct Level {
    first: u32,
    count: u32,
}

struct Batch {
    first_word: u32,
}

@group(0) @binding(0) var<storage, read> fanins: array<vec2<u32>>;
@group(0) @binding(1) var<storage, read_write> values: array<u32>;
// The sum in x and y, and in z a mask that is all ones if the first pattern gives 1.
@group(0) @binding(2) var<storage, read_write> sums: array<vec4<u32>>;
@group(0) @binding(3) var<uniform> level: Level;
@group(0) @binding(4) var<uniform> batch: Batch;

fn mix_bits(number: u32) -> u32 {
    var x = number;
    x = (x ^ (x >> 16u)) * 0x045d9f3bu;
    x = (x ^ (x >> 16u)) * 0x045d9f3bu;
    return x ^ (x >> 16u);
}

fn flip(edge: u32) -> u32 {
    return 0u - (edge & 1u);
}

@compute @workgroup_size(64)
fn make_patterns(
    @builtin(workgroup_id) group: vec3<u32>,
    @builtin(local_invocation_index) word: u32,
) {
    let at = group.y + group.z * ROW;
    if at >= level.count {
        return;
    }
    let seed = mix_bits(at + 0x9e3779b9u);
    values[(level.first + at) * WORDS + word] = mix_bits(seed + batch.first_word + word);
}

@compute @workgroup_size(64)
fn compute_gates(
    @builtin(workgroup_id) group: vec3<u32>,
    @builtin(local_invocation_index) word: u32,
) {
    let at = group.y + group.z * ROW;
    if at >= level.count {
        return;
    }
    let place = level.first + at;
    let gate = fanins[place];
    let a = values[(gate.x >> 1u) * WORDS + word] ^ flip(gate.x);
    let b = values[(gate.y >> 1u) * WORDS + word] ^ flip(gate.y);
    values[place * WORDS + word] = a & b;
}

@compute @workgroup_size(64)
fn add_sums(
    @builtin(workgroup_id) group: vec3<u32>,
    @builtin(local_invocation_index) index: u32,
) {
    let place = (group.x + group.y * ROW) * 64u + index;
    if place >= level.count {
        return;
    }
    var total = sums[place];
    if batch.first_word == 0u {
        total = vec4<u32>(0u, 0u, flip(values[place * WORDS]), 0u);
    }
    for (var word = 0u; word < WORDS; word++) {
        let value = values[place * WORDS + word] ^ total.z;
        let number = batch.first_word + word;
        total.x += value * (mix_bits(number + 1u) | 1u);
        total.y += value * (mix_bits(number + 0x5bd1e995u) | 1u);
    }
    sums[place] = total;
}
