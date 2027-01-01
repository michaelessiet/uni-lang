# `layout`

> **Experimental.** This module is not covered by the stability guarantee yet and may change in
> a minor release. Importing it warns (W0003) unless the import is written
> `@experimental import layout` or the package sets `experimental = true` under `[features]`
> ([docs/stability.md](../stability.md)).

Flexbox layout: a tree of boxes with styles in, a frame for each box out, as CSS Flexible Box
Layout and [Yoga](https://github.com/facebook/yoga) lay them out. It is the layout engine of the
`ui` module ([the proposal](../proposals/ui.md), section 3.4), and usable on its own. Written in
Uni ([`compiler/std/layout.uni`](../../compiler/std/layout.uni)), and checked against Yoga.

```uni
@experimental import layout

fn main() {
    var tree = layout.Tree {}
    const root = tree.add(layout.Style { direction: Row, padding: All(Points(10)), column_gap: Points(10) })
    const side = tree.add_child(root, layout.Style { width: Points(120) })
    const main = tree.add_child(root, layout.Style { grow: 1 })
    const badge = tree.add_child(main, layout.Style { position: Absolute, top: Points(4), right: Points(4), width: Points(16), height: Points(16) })
    tree.compute(root, width: 640, height: 400)
    print(tree.frame(side))     // Frame { x: 10.0, y: 10.0, width: 120.0, height: 380.0 }
    print(tree.frame(main))     // Frame { x: 140.0, y: 10.0, width: 490.0, height: 380.0 }
    print(tree.frame(badge))    // Frame { x: 470.0, y: 4.0, width: 16.0, height: 16.0 }
}
```

## The tree

A `Tree` holds its nodes in flat lists, numbered from 0, and is meant to be kept from one layout
to the next: a node whose style, children and space did not change keeps its sizes, so laying
out a tree where little changed costs little.

| Method | Does |
|---|---|
| `tree.add(style)` | A new node with no parent; its number |
| `tree.add_child(parent, style)` | A new node, the last child of `parent` |
| `tree.append(parent, child)`, `tree.insert(parent, index, child)` | Adds a node that has no parent as a child |
| `tree.detach(child)` | Takes a node out of its parent, with its own children |
| `tree.set_children(parent, children)` | Makes `children` the children of `parent`, in order; nothing changes when they are the same |
| `tree.remove(node)` | Removes a node and everything under it; their numbers are used again |
| `tree.clear()`, `tree.len()` | Removes every node; how many there are |
| `tree.parent(node)`, `tree.children(node)`, `tree.style(node)` | What the tree holds |
| `tree.set_style(node, style)` | A new style; the node and its ancestors are laid out again only if it differs |
| `tree.set_content(node, size)` | A leaf's own size, as an image has, without padding and border (`None` to take it away) |
| `tree.set_measured(node, true)` | A leaf measured by the `Measure` given to `compute_with`, as text is |
| `tree.set_baseline(node, distance)` | A leaf's baseline, that far below the top of its content, as text has its first line's (`None` for its bottom) |
| `tree.mark_dirty(node)` | Lays out a node and its ancestors again: for a measured leaf whose content changed |
| `tree.is_dirty(node)` | Whether it changed since its last layout |
| `tree.compute(root, width:, height:)` | Lays out the tree under `root` in the space given; `None` (the default) for no limit |
| `tree.compute_with(root, mut measure, width:, height:)` | The same, measuring leaves marked `measured` with `measure` |
| `tree.frame(node)` | A `Frame { x, y, width, height }`, relative to the parent, rounded to the pixel grid |
| `tree.absolute_frame(node)` | The frame relative to the root of its tree |
| `tree.overflowed(node)` | Whether its children did not fit along its main axis |
| `tree.scale` | Physical pixels per logical pixel, 1 by default; frames are rounded to that grid, and 0 leaves them unrounded |
| `tree.stats` | What the last layout did: nodes laid out and measured, answers from caches, calls of `Measure` |

A node that has children is not measured, and a measured node has no children. Lengths are
logical pixels as `f64`; integer literals stand for them (`Points(12)`).

## Styles

A `Style` is a plain struct whose fields all have defaults, so a style names only what differs.
The defaults are Yoga's, which differ from CSS's in two places: the direction is a column, and
items do not shrink unless `shrink` says so.

| Field | Default | Meaning |
|---|---|---|
| `direction` | `Column` | The main axis: `Column`, `Row`, `ColumnReverse`, `RowReverse` |
| `justify` | `Start` | Along the main axis: `Start`, `Center`, `End`, `SpaceBetween`, `SpaceAround`, `SpaceEvenly` |
| `align_items` | `Stretch` | Across it: `Start`, `Center`, `End`, `Stretch`, `Baseline` |
| `align_self` | `Auto` | The same for one child; `Auto` takes the parent's `align_items` |
| `align_content` | `Start` | The lines of a wrapping box: also `SpaceBetween`, `SpaceAround`, `SpaceEvenly`, `Stretch` |
| `wrap` | `NoWrap` | `Wrap` starts new lines when children do not fit; `WrapReverse` stacks them the other way |
| `position` | `Relative` | `Absolute` takes the node out of the flow and places it by its insets in its parent |
| `display` | `Flex` | `Hidden` takes the node and everything under it out of the layout, with empty frames |
| `overflow` | `Visible` | `Scroll` lets children be as long as they like along the main axis; `Hidden` lays out as `Visible` |
| `grow`, `shrink` | 0, 0 | How much of the space left over a node takes, and gives up when its siblings do not fit |
| `basis` | `Auto` | The size along the parent's main axis before growing and shrinking |
| `width`, `height` | `Auto` | `Points(n)`, `Percent(n)` of the parent's inner size, or `Auto` for the content's |
| `min_width`, `min_height`, `max_width`, `max_height` | `Auto` | Limits; `Auto` for none |
| `aspect_ratio` | `None` | Width over height, kept when one of them is known |
| `margin`, `padding`, `border` | 0 on each side | `Edges { left, top, right, bottom }`, or `All(length)`, `Symmetric(horizontal, vertical)`; a margin may be `Auto` |
| `left`, `top`, `right`, `bottom` | `Auto` | Insets: how far a relative node moves, or where an absolute one goes |
| `column_gap`, `row_gap` | 0 | The space between columns (children of a row) and between rows (children of a column), and between the lines of a wrapping box |

Sizes include padding and border (`box-sizing: border-box`), percentages of padding and margin
are of the parent's width, and layout is left to right.

## Measuring

A leaf whose size comes from its content has one of two kinds of size:

- **Its own size**, `tree.set_content(node, Size { width, height })`: the content's size, whatever
  the space, as an image or a placeholder box has.
- **Measured**, `tree.set_measured(node, true)`: `compute_with` asks the `Measure` it was given.

```uni
pub interface Measure {
    fn measure(mut self, node: i64, width: f64, width_mode: MeasureMode, height: f64, height_mode: MeasureMode): Size
}
```

It is given the node's number, and for each axis the space inside the node's padding and border
and what that space means: `Exactly` that size, `AtMost` that size, or `Undefined` (no limit,
and the number means nothing). It returns the content's size, without padding and border. The
`Measure` is generic, so the call is direct, and `mut`, so a text system can keep its caches in
it. Its results are cached with the node's other sizes, so it is called again only when the
space changes in a way that could change the answer, or after `mark_dirty`.

A measured leaf's frame is rounded so that it is never smaller than what was measured, as Yoga
rounds text, which would otherwise be cut.

## Caching

`compute` lays out only what changed since the last time:

- `set_style` marks a node and its ancestors dirty, unless the style is the same; so do changes
  to children, `set_content`, `set_measured` and `mark_dirty`.
- A node that is not dirty and is given the same space as before answers from its cache: one
  entry for its last layout and eight for earlier measurements, as Yoga keeps them.
- Frames are worked out again only for nodes laid out or moved.

So a program can build a whole new set of styles each frame, `set_style` every node, and pay only
for what differs. On the benchmark below, laying out a 10,101-node tree again after one text
changed takes a fiftieth of the time of the first layout, and an unchanged tree costs nothing.

## Compared with Yoga

The algorithm is Yoga's (version 3.2), translated to Uni and checked against it, so its results
are Yoga's, edge cases included: its two passes for sharing out space with minimums and
maximums, its flex basis for a parent of unknown size, its baselines, its rounding. Left out:

- right-to-left layout and the `start` and `end` edges;
- `position: static`, `display: contents`, `box-sizing: content-box`, the `flex` shorthand,
  `order`, and the intrinsic size keywords (`fit-content`, `max-content`, `stretch`);
- baseline functions that depend on the node's size: a node's baseline is its first child's,
  the one given with `set_baseline`, or its bottom.

A leaf given a baseline with `set_baseline` is aligned by it in a row with
`align_items: Baseline`, as a Yoga node with a baseline function is; the distance is from the
top of its content, inside its padding and border.

Where it differs from Yoga, on purpose:

- **Percentages and the cache.** Yoga caches a size by the space a node was given, not by the
  size of its parent, which its percentages are of. `layout` lays out again a node with
  percentages whose parent's size changed, where Yoga would give the size worked out for the
  parent's earlier size (`stats.owner_changes`).
- **A flex basis for each layout.** A flex basis is worked out once in each `compute`, as Yoga's
  `WebFlexBasis` option does, so a percentage basis follows its parent from one layout to the
  next.
- **Sums of flex factors.** When every item of a line that grows or shrinks hits its maximum or
  minimum in the first pass, the factors left add up to nothing. `layout` works in `f64` and
  takes such a sum as zero; Yoga works in `f32`, where the sum is often a rounding error instead,
  whose sign decides whether items keep their minimum or become billions of pixels wide
  (`stats.saturated_lines`).
- **Items that shrink beside one at its minimum.** Yoga takes an item that reaches its minimum out
  of the factors at once, so the items after it are asked for more than their share and may be
  held at their minimum too, with room to spare. It then shrinks none of them, and the line runs
  past its end. `layout` shares the lack out by the factors of all of them, as a web browser does
  (also counted in `stats.saturated_lines`).

## Testing

[`compiler/tests/layout.rs`](../../compiler/tests/layout.rs) checks the module three ways:

- **Yoga's conformance tests.** Yoga's 548 generated tests, converted by
  `compiler/tests/layout/convert_yoga_tests.py`: the 436 that use only what `layout` has, with
  their expected frames, and 15 hand-written cases for measured text, fractional pixel grids,
  aspect ratios and layouts redone after a change. All pass; they need no Yoga.
- **Random trees against Yoga.** 3,000 random trees of up to 34 nodes, with every style field,
  text and content leaves, unlimited space and pixel grids of 0, 1, 1.5, 2 and 3, laid out by
  `layout` and by Yoga 3.2.1 built from source, frame by frame within a hundredth of a pixel.
  2,897 agree exactly; the other 103 differ where the driver notes one of the three differences
  above (68 sums of flex factors, 34 percentages and the cache, 1 flex basis kept within a
  layout). Over 20,000 trees, 19,282 agree, 717 differ where noted, and one differs because
  Yoga's `f32` rounding breaks a line a hair early. The test fetches nothing: it runs where
  `compiler/tests/layout/fetch_yoga.sh` has fetched Yoga's sources, as CI does, and otherwise
  says so and passes.
- **Layouts redone.** 600 random trees laid out, changed and laid out again must give the frames
  of the changed tree laid out once, to a pixel of the grid (a measurement whose space rounds to
  the same pixels is reused, as in Yoga). 588 do; the other 12 are where Yoga's algorithm reuses
  a flex basis or a size within one layout, so that a layout's frames depend on the order its
  caches were filled in. Yoga itself differs from its own fresh layout in about a quarter of
  these trees.

## Performance

[`bench/layout/layout.uni`](../../bench/layout/layout.uni) lays out a tree like a busy window:
100 wrapping rows of 10 cards, each with a header (an icon, a title and a badge), a body of
text, a divider and a footer: 10,101 nodes, 2,000 of them measured text.
[`bench/layout/yoga.cpp`](../../bench/layout/yoga.cpp) lays out the same tree with Yoga. On one
core of a 2.3 GHz Xeon, release builds:

| | `layout` | Yoga 3.2.1 |
|---|---|---|
| Build the tree | 1.2 ms | 1.6 ms |
| First layout | 6.2 ms | 15.8 ms |
| Again, unchanged | under 1 µs | under 1 µs |
| Again, after one text changed | 0.11 ms | 1.27 ms |
| Again, at another window width | 1.6 ms | 3.2 ms |

## For the `ui` module

The `ui` core keeps one `Tree` for each window, and a node for each element, found by the
element's identity (its position and `key`). Each frame, for each element in the new view, it
calls `set_style` with the element's box arguments and `set_children` with its children's
nodes, `remove`s the nodes of elements that left, marks text elements `measured` and
`mark_dirty`s those whose content changed, giving each the baseline of its first line; then
`compute_with` the window's size and its text system (the [`text`](text.md) module's
typesetter) as the `Measure`, and reads `frame`s for painting and hit-testing. What did not
change costs nothing.
