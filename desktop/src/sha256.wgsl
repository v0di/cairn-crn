// FIPS 180-4 SHA-256. The Cairn block domain and the part of the
// canonical header before the nonce occupy exactly two SHA-256 blocks.
struct Work {
    prefix: array<u32, 32>,
    threshold: array<u32, 8>,
    nonce_hi: u32,
    nonce_lo: u32,
    count: u32,
}

@group(0) @binding(0) var<storage, read> job: Work;
@group(0) @binding(1) var<storage, read_write> first_match: atomic<u32>;
var<workgroup> midstate: array<u32, 8>;

const INITIAL = array<u32, 8>(
    0x6a09e667u, 0xbb67ae85u, 0x3c6ef372u, 0xa54ff53au,
    0x510e527fu, 0x9b05688cu, 0x1f83d9abu, 0x5be0cd19u,
);
const ROUND = array<u32, 64>(
    0x428a2f98u, 0x71374491u, 0xb5c0fbcfu, 0xe9b5dba5u,
    0x3956c25bu, 0x59f111f1u, 0x923f82a4u, 0xab1c5ed5u,
    0xd807aa98u, 0x12835b01u, 0x243185beu, 0x550c7dc3u,
    0x72be5d74u, 0x80deb1feu, 0x9bdc06a7u, 0xc19bf174u,
    0xe49b69c1u, 0xefbe4786u, 0x0fc19dc6u, 0x240ca1ccu,
    0x2de92c6fu, 0x4a7484aau, 0x5cb0a9dcu, 0x76f988dau,
    0x983e5152u, 0xa831c66du, 0xb00327c8u, 0xbf597fc7u,
    0xc6e00bf3u, 0xd5a79147u, 0x06ca6351u, 0x14292967u,
    0x27b70a85u, 0x2e1b2138u, 0x4d2c6dfcu, 0x53380d13u,
    0x650a7354u, 0x766a0abbu, 0x81c2c92eu, 0x92722c85u,
    0xa2bfe8a1u, 0xa81a664bu, 0xc24b8b70u, 0xc76c51a3u,
    0xd192e819u, 0xd6990624u, 0xf40e3585u, 0x106aa070u,
    0x19a4c116u, 0x1e376c08u, 0x2748774cu, 0x34b0bcb5u,
    0x391c0cb3u, 0x4ed8aa4au, 0x5b9cca4fu, 0x682e6ff3u,
    0x748f82eeu, 0x78a5636fu, 0x84c87814u, 0x8cc70208u,
    0x90befffau, 0xa4506cebu, 0xbef9a3f7u, 0xc67178f2u,
);

fn ror(word: u32, count: u32) -> u32 {
    return (word >> count) | (word << (32u - count));
}

fn compress(state: array<u32, 8>, block: array<u32, 16>) -> array<u32, 8> {
    var words = block;
    var a = state[0];
    var b = state[1];
    var c = state[2];
    var d = state[3];
    var e = state[4];
    var f = state[5];
    var g = state[6];
    var h = state[7];
    for (var round = 0u; round < 64u; round += 1u) {
        let slot = round & 15u;
        if (round >= 16u) {
            let x = words[(slot + 1u) & 15u];
            let y = words[(slot + 14u) & 15u];
            let s0 = ror(x, 7u) ^ ror(x, 18u) ^ (x >> 3u);
            let s1 = ror(y, 17u) ^ ror(y, 19u) ^ (y >> 10u);
            words[slot] += s0 + words[(slot + 9u) & 15u] + s1;
        }
        let s1 = ror(e, 6u) ^ ror(e, 11u) ^ ror(e, 25u);
        let choose = (e & f) ^ ((~e) & g);
        let t1 = h + s1 + choose + ROUND[round] + words[slot];
        let s0 = ror(a, 2u) ^ ror(a, 13u) ^ ror(a, 22u);
        let majority = (a & b) ^ (a & c) ^ (b & c);
        h = g;
        g = f;
        f = e;
        e = d + t1;
        d = c;
        c = b;
        b = a;
        a = t1 + s0 + majority;
    }
    return array<u32, 8>(
        state[0]+a, state[1]+b, state[2]+c, state[3]+d,
        state[4]+e, state[5]+f, state[6]+g, state[7]+h,
    );
}

fn is_solution(words: array<u32, 8>) -> bool {
    for (var i = 0u; i < 8u; i += 1u) {
        if (words[i] != job.threshold[i]) {
            return words[i] < job.threshold[i];
        }
    }
    return true;
}

@compute @workgroup_size(64)
fn mine(@builtin(global_invocation_id) global: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    if (lane == 0u) {
        var first: array<u32, 16>;
        var second: array<u32, 16>;
        for (var i = 0u; i < 16u; i += 1u) {
            first[i] = job.prefix[i];
            second[i] = job.prefix[i + 16u];
        }
        midstate = compress(compress(INITIAL, first), second);
    }
    workgroupBarrier();
    let offset = global.x;
    if (offset >= job.count) {
        return;
    }

    let low = job.nonce_lo + offset;
    var tail: array<u32, 16>;
    tail[0] = job.nonce_hi + select(0u, 1u, low < job.nonce_lo);
    tail[1] = low;
    tail[2] = 0x80000000u;
    tail[15] = 1088u; // (14-byte domain + 122-byte header) * 8
    if (is_solution(compress(midstate, tail))) {
        atomicMin(&first_match, offset);
    }
}
