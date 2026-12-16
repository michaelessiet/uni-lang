---
title: Modules and projects
description: Splitting a program into files with import and pub, the project root and uni.toml, and the standard library.
sidebar:
  order: 20
---

## The standard library

`import name` brings in a standard library module. Its items are then reached as
`name.item`.

```uni
import math
import time

fn main() {
    print(math.sqrt(2.0))
    print(math.max(3.0, 9.5))
    print(time.now_ms() > 0)
}
```

The [standard library section](/std/) lists every module and what it has.

## Your own files

One file is one module. `import a.b` loads `a/b.uni` from the **project root**: the nearest
folder above the main file that holds a `uni.toml`, or else the main file's own folder.
Items are private to their file unless marked `pub` (`export` means the same).

A project with three files:

```text
shop/
├── uni.toml
├── main.uni
├── store/
│   └── item.uni
└── util/
    └── money.uni
```

```uni norun
// util/money.uni
pub fn dollars(cents: i64): String {
    const rest = cents % 100
    const pad = if rest < 10 { "0" } else { "" }
    return "${cents / 100}.{pad}{rest}"
}
```

```uni norun
// store/item.uni
pub enum Category {
    Home
    Kitchen
}

pub struct Item {
    pub name: String            // `pub` fields can be used from other files
    pub price_cents: i64
    pub category: Category
}
```

```uni norun
// main.uni
import store.item.{Item, Category}      // bring names in directly
import util.money as fmt                // or rename the module

fn main() {
    const lamp = Item { name: "lamp", price_cents: 2499, category: Category.Home }
    print("{lamp.name}: {fmt.dollars(lamp.price_cents)}")
}
```

```sh
cd shop
uni run main.uni
```

```
lamp: $24.99
```

The import forms are:

| Form | Use |
|---|---|
| `import util.money` | `money.dollars(...)` |
| `import util.money as fmt` | `fmt.dollars(...)` |
| `import util.money.{dollars}` | `dollars(...)` |

The example runs on your computer rather than here, since the playground holds one file.
`uni new NAME` starts a project with a `uni.toml` and a `main.uni` for you.

The full rules are in the [reference](/reference/language/12-modules/).
