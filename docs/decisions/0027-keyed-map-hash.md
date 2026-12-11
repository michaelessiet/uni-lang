# 0027: Map and Set keys are hashed with a fast keyed hash, not SipHash

- Status: accepted
- Date: 2026-12-11
- Changes: `compiler/src/runtime_map.h` (`uni_hash_bytes`, `uni_hash_int`), `uni_hash_key` in
  `compiler/src/runtime.h`, SPEC.md §13/keys; the pull request that adds this record

## Context

`Map` and `Set` hashed keys with a fixed function anyone could run. Keys that all land in one
slot can then be worked out offline, and an input made of them (a JSON object, a form, a list
of names) makes each insert walk all the keys before it. In the audit, 60,000 such strings took
5.3 seconds to insert, against 0.01 seconds for ordinary ones. Every program that puts text from
outside into a map was exposed.

The cure is a hash under a key chosen at random when the program starts, so that nobody
outside the process can tell which keys collide. The first version used SipHash-1-3, as Rust's
`HashMap` does. It was 41% slower than the old hash on a word count measured with cachegrind:
1,069 million instructions against 756 million for 2 million lookups of short strings.

## Decision

- **A random key per process.** At start-up the runtime fills four 64-bit words. They come from
  `getrandom` on Linux and `arc4random_buf` on Apple systems, Android and the BSDs. Without
  either, it mixes the clock, the process id and addresses.
- **Numbers** are hashed with two folded multiplies, as aHash hashes one word: a word of the key
  is xored in before each multiply.
- **Text and bytes** are hashed with the design used by Go's runtime hash, aHash's fallback and
  foldhash:
  - Up to 16 bytes are read as two words by loads of a fixed size. The reads overlap rather
    than pad.
  - Longer input folds each 16-byte chunk into a running state. The state is
    `fold(x ^ k2, y ^ state)`, where `fold` is the 64×64→128-bit product with its halves
    xored together.
  - The length is mixed into the final multiply.

  On the word count the new hash takes 732 million instructions against main's 756 million.
- **Not a cryptographic function of the key.** Like Go's and foldhash, the hash does not
  promise what a PRF does. A program that shows an attacker enough of its hashes, or the order
  they come out in, may let the key be learnt. What it does resist is collisions that hold
  under every key:
  - **Differential attacks.** The known attacks on MurmurHash and CityHash use input
    differences that pass through steps the seed does not enter, such as multiplies by
    constants, shifts and xors. Here every multiply has input xored with a secret word in one
    operand and with a secret or key-dependent state in the other. So how a difference carries
    through a step depends on the key.
  - **Blinding.** A folded multiply has one weakness of its own: an operand of zero makes the
    product zero whatever the other operand is. Reaching that needs an input word equal to a
    word of the key.
  - **Padding.** Every byte is read, and the length is mixed in. So inputs that differ only in
    padding or length, such as runs of zero bytes, give different hashes.
- **No promised order.** Iteration order stays insertion order, as before. The hash only
  decides where an entry is found.

## Alternatives

- **SipHash-1-3**, Rust's choice. It is a keyed PRF, so its hashes do not give the key away.
  But its rounds cost about 40% of a map-heavy program, and Uni's maps are on the hot path of
  the benchmarks.
- **An unkeyed hash with a fallback**, such as switching a map to a tree or to SipHash once a
  probe sequence grows long. This is cheaper while no one is attacking, but it is more code in
  every map, and the switch is a second path that is hard to test.
- **A per-map key** instead of a per-process key. It would stop an attacker from learning the
  key through one map and using it on another. But it costs a load per hash and 16 bytes per
  map, and Go and foldhash do not do it either.

## Consequences

- The hash of a key differs between runs. Nothing depended on it, since iteration follows
  insertion order.
- Inserting adversarial keys is as fast as inserting ordinary ones:
  - `compiler/tests/programs/map_hash_flooding` covers 40,000 integer keys.
  - The audit's 60,000 colliding strings take 0.02 seconds.
- A program that leaks many hashes, or timing that depends on them, to an attacker who can
  measure finely could let the key be recovered. A service that worries about that wants a
  PRF-keyed map, which can be added as a type of its own.
