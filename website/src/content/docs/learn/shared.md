---
title: Shared data
description: shared, shared mut and weak handles - the only reference-counted data in Uni.
sidebar:
  order: 17
---

Most values have one owner (see [Ownership](/learn/ownership/)). When several parts of a
program really need the same object, mark it `shared`. A shared value is reference counted:
it is freed when its last handle goes away. It is always spelled out, so you can see where
counting happens.

```uni
struct Texture {
    name: String
    width: i64
}

struct Sprite {
    texture: shared Texture
    x: f64
}

fn main() {
    const grass = shared Texture { name: "grass", width: 16 }
    var sprites = List<Sprite>.new()
    for i in 0..3 {
        sprites.push(Sprite { texture: grass, x: i as f64 * 16.0 })    // copies the handle
    }
    print(ref_count(grass))
    print(same(sprites[0].texture, sprites[2].texture))
    sprites.pop()
    print(ref_count(grass))
}
```

`ref_count` tells how many handles exist and `same` whether two handles point at one object.

## Changing shared data

A `shared` value cannot change. `shared mut` can, through any of its handles.

```uni
struct Counter {
    hits: i64
}

fn main() {
    const counter = shared mut Counter { hits: 0 }
    const alias = counter
    counter.hits += 1
    alias.hits += 10
    print(counter.hits)
}
```

## Weak handles

A `weak` handle does not keep its object alive, which breaks cycles such as a child pointing
back at its parent. `.get()` gives the object if it is still alive.

```uni
struct Texture {
    name: String
}

fn main() {
    var texture = shared Texture { name: "stone" }
    const watcher = weak texture
    if const alive = watcher.get() {
        print("alive: {alive.name}")
    }
    texture = shared Texture { name: "sand" }       // the stone texture is freed here
    match watcher.get() {
        Some(found) => print("still alive: {found.name}")
        None => print("stone was freed")
    }
}
```

To share data between threads, use `Mutex` and `Channel`; see [Async and threads](/learn/async/).

**Try it:** in the first example, print `ref_count(grass)` inside the loop.
