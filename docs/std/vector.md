# `vector`

> **Experimental.** This module is not covered by the stability guarantee yet and may change in
> a minor release. Importing it warns (W0003) unless the import is written
> `@experimental import vector` or the package sets `experimental = true` under `[features]`
> ([docs/stability.md](../stability.md)).

Vector graphics in Uni ([`compiler/std/vector.uni`](../../compiler/std/vector.uni)): paths of
lines, Bézier curves and arcs; 2D affine transforms; SVG path data; and the tessellation of a
path's fill or stroke into antialiased triangles, which a simple GPU pipeline draws, with a CPU
rasteriser that draws the same triangles into an [`image.Image`](image.md) for tests. It is how
the `ui` module draws icons ([`ui.md`](ui.md#icons)), and the scene's `Path` command carries
its triangles ([the proposal](../proposals/ui.md), section 3.2).

```uni
@experimental import image
@experimental import vector
import fs

fn main(): Result<void> {
    var heart = vector.parse_svg_path("M12 21 C5 15 2 11 2 8 a5 5 0 0 1 10 -2 a5 5 0 0 1 10 2 c0 3 -3 7 -10 13 Z")?
    var img = image.new(48, 48, image.Color { r: 255, g: 255, b: 255 })
    const big = heart.transform(vector.scale(2, 2))
    vector.draw(mut img, vector.fill(big), image.Color { r: 220, g: 38, b: 38 })
    vector.draw(mut img, vector.stroke(big, style: vector.Stroke { width: 2, join: Round }), image.Color { r: 29, g: 29, b: 31 })
    fs.write_bytes("heart.png", image.encode_png(img))?
}
```

## Paths

A `Path` is a list of `Verb`s (`MoveTo`, `LineTo`, `QuadTo`, `CubicTo`, `Close`), built with
its methods. `vector.Path {}` is an empty one. Drawing without a `move_to` first starts a
subpath where the pen is: at 0, 0, or at the start of the subpath `close_path` just ended, as SVG
does.

| Method | |
|---|---|
| `p.move_to(x, y)` | Starts a subpath |
| `p.line_to(x, y)` | A straight line from the pen |
| `p.quad_to(cx, cy, x, y)` | A quadratic Bézier curve |
| `p.cubic_to(c1x, c1y, c2x, c2y, x, y)` | A cubic Bézier curve |
| `p.arc_to(rx, ry, rotation, large_arc, sweep, x, y)` | An elliptical arc, as SVG's `A`: the ellipse turned by `rotation` degrees, `large_arc` for the arc of more than 180 degrees, `sweep` for the one drawn clockwise; radii too small are scaled up, a radius of 0 is a line. Kept as cubic curves, one per quarter turn |
| `p.close_path()` | Joins the subpath to its start (SVG's `Z`) |
| `p.rect(x, y, width, height)` | A closed rectangle, clockwise from its top left |
| `p.rounded_rect(x, y, width, height, radius)` | Corners rounded to at most half the shorter side |
| `p.circle(cx, cy, r)`, `p.ellipse(cx, cy, rx, ry)` | Four cubic curves, clockwise from the rightmost point |
| `p.extend(other)` | Adds another path's subpaths |
| `p.transform(t): Path` | The path moved by a transform |
| `p.bounds(tolerance:): Rect` | The rectangle that holds it, curves flattened |
| `p.is_empty(): bool` | Whether it has no lines or curves |

"Clockwise" is as seen on a screen, where y goes down.

**Transforms.** A `Transform` is SVG's `matrix(a b c d e f)`: a point goes to
`a * x + c * y + e`, `b * x + d * y + f`. `Transform {}` is the identity.

| | |
|---|---|
| `vector.translate(x, y)`, `vector.scale(x, y)`, `vector.rotate(degrees)` | The usual ones; `rotate` is clockwise on screen, as SVG's |
| `t.then(next): Transform` | `t` and then `next` |
| `t.apply(p: Point): Point` | Where it moves a point |
| `t.invert(): Transform?` | The transform that undoes it; `None` when it flattens the plane |
| `t.scale_factor(): f64` | The square root of how much it scales areas |

## SVG path data

`vector.parse_svg_path(d): Result<Path>` reads the `d` attribute of an SVG `path`: every
command, `M L H V C S Q T A Z`, absolute in capitals and relative in small letters, numbers
after a command repeating it (pairs after `M` being lines), the smooth curves `S` and `T`
reflecting the last control point, and numbers written as SVG allows: `-1-2`, `.5.5`, `1e-3`,
`+3`, arc flags without spaces (`a1 1 0 00 1 1`). It fails at the first thing that is not path
data, with the byte where it is:

```
invalid SVG path at byte 0: path data must start with a move, M or m
invalid SVG path at byte 8: expected a number, found 'x'
invalid SVG path at byte 12: an arc's flag must be 0 or 1
invalid SVG path at byte 1: the number 1e999 is too large
```

## Fills and strokes

| Function | |
|---|---|
| `vector.fill(path, rule:, scale:, tolerance:): Mesh` | The inside of the path, by `NonZero` (the default) or `EvenOdd` |
| `vector.stroke(path, style:, scale:, tolerance:): Mesh` | The path drawn as a line, as `Stroke { width, join, cap, miter_limit }` says |
| `vector.flatten(path, tolerance:): List<Polyline>` | Each subpath as straight lines (`points`, `closed`) within `tolerance` of the curves |

`Stroke` has SVG's defaults: `width: 1`, `join: Miter` (or `Round`, `Bevel`), `cap: Butt` (or
`Round`, `Square`), `miter_limit: 4`, past which a miter join is cut to a bevel. Subpaths of a
fill are closed, and a subpath that is only a move draws nothing; a stroke's subpath of one
point (`M5 5 Z`, or a line of no length) is a dot with round caps, a square with square caps,
and nothing with butt caps, as in SVG.

`scale` is how many device pixels one unit of the path covers (the window's scale factor, for
a path in logical pixels): the antialiasing fringe is one device pixel wide, and curves are
flattened to within `tolerance` device pixels (a quarter of one, by default). A mesh is made for
one scale; at another it is made again.

### Meshes

A `Mesh` is `vertices: List<f32>` and `bounds: Rect`, which holds every vertex. `vertices` is
the layout of the `ui` scene's `Path` command and of `ui.gpu`'s `frame.path`
([ui.md](ui.md#paths)): **three numbers a vertex, x, y and coverage**, and three vertices a
triangle, nine numbers, so the list goes to the renderer and into a vertex buffer as it is.

- **Coverage.** The coverage at a vertex is from 0 to 1, interpolated linearly across the
  triangle. Inside a shape it is 1; along its edges a fringe one device pixel wide fades it to
  0, which antialiases the edges without multisampling.
- **Overlap.** Triangles of one mesh may overlap, and the coverage at a point is the **largest**
  of the triangles over it: that is what `vector.draw` and `mesh.coverage` compute. `ui.gpu`'s
  `path` pipeline blends each triangle over what is there, which is the same wherever one of
  the overlapping triangles has full coverage (inside a shape, inside a stroke's turns) and a
  shade darker where two fringes overlap, at a stroke's joins; a translucent colour would show
  the overlaps, so `ui.draw` draws a translucent path at full opacity in a layer of its
  opacity. A renderer can get the largest coverage exactly by drawing into a one-channel
  coverage target with MAX blending (Vulkan's `VK_BLEND_OP_MAX`) and the colour through it.
- **Pixel centres.** The fringe is placed for coverage sampled at pixel centres, as both a GPU
  and `vector.draw` sample it.

`mesh.triangle_count()` (`vertices.len / 9`), `mesh.translate(dx, dy): Mesh` (a copy moved), `mesh.extend(other)`,
and `mesh.coverage(rect, samples:)`, the share of a rectangle the mesh covers, sampled on a grid,
which tests measure ink with.

### How they are made

- **Convex fills.** A fill of one convex subpath (a rectangle, circle, ellipse, rounded
  rectangle) is the polygon moved in by half a pixel, at coverage 1, and a fringe from there to
  half a pixel outside: a pixel's coverage follows how much of it is inside, and the ink is the
  shape's area.
- **Other fills.** The outline is cut into horizontal bands at every vertex and every crossing
  of two edges; in each band the edges are in order, the winding number says which spans are
  inside, and each span is a trapezoid (trapezoids that go on between the same two edges are
  joined, so a rectangle is one). The trapezoids are drawn at coverage 1 and the outline gets a
  fringe from coverage one half on it to 0 half a pixel outside, with a small triangle past each
  end of each piece so that corners have no gaps. The inside is not moved in, so such a fill
  comes out an eighth of a pixel bolder along its edges than its true area: 3 % on a 30-pixel L.
- **Strokes.** Each subpath is flattened and drawn as a strip of cross-sections, each four
  points across the line: coverage 0 half a pixel outside each side, full coverage half a pixel
  inside it. A line thinner than a pixel is drawn a pixel wide and fainter, keeping its ink
  (a 0.5-wide line has full coverage 0.67 across a pixel and a half). Where a corner is gentle,
  as everywhere along a flattened curve, the two segments share a cross-section along the miter;
  elsewhere each segment ends square and the join fills the outside of the turn: a miter point
  (within the limit), a bevel, or the profile swept round the corner. Caps are a fringe across
  the end (butt, or square half a width out) or the profile swept half a turn (round).

The tests measure each one's ink beside the area it should cover: a rectangle and a 2-wide
diagonal stroke within 0.01 %, a circle 1.1 % under (its polygon is inside the curve), a
square outline with each join within 0.3 %, round caps within 0.6 %.

## Drawing into an image

`vector.draw(mut img, mesh, color, scale:)` draws a mesh in an `image.Color`, the image's pixels
`scale` units of the mesh apart: each pixel's coverage is the largest of the triangles over its
centre, and the colour is blended over the pixel with it (source over). It is what a GPU draws,
for tests and goldens without one: it gives the same pixels on every system (up to a last bit of
the C library's `sin` and `cos`, which a tolerance of 1 absorbs).

## Tests

- [`std_vector_mesh.uni`](../../compiler/tests/programs/std_vector_mesh.uni): transforms, shapes,
  flattening within the tolerance, SVG path data with every command and its errors, the
  triangle counts and the ink of fills (each rule, holes, overlaps, a bow tie, a pentagram) and
  strokes (each join and cap, hairlines, dots), and hostile input (NaN, infinities, 1e300) that
  gives meshes, not crashes.
- [`std_vector_raster.uni`](../../compiler/tests/programs/std_vector_raster.uni): golden PNGs in
  [`compiler/tests/vector`](../../compiler/tests/vector) of fills, strokes with every join and
  cap, and every `ui` icon at 16 pixels, at 16 pixels at scale 2, and at 24. `UNI_UPDATE_GOLDEN=1`
  writes them again.
- **Fuzzing.** `vector` is a target of `uni-fuzz parsers`
  ([`compiler/fuzz/targets/vector.uni`](../../compiler/fuzz/targets/vector.uni)): any text as path
  data, and what parses filled and stroked and drawn, checking that coverage stays from 0 to 1
  and vertices inside the bounds.

## Performance

[`bench/vector/vector.uni`](../../bench/vector/vector.uni), on one core of a shared 2.1 GHz Xeon,
release build, the spread of three runs:

| | |
|---|---|
| The 49 icons of `ui` stroked at 16 pixels (7,566 triangles) | 325 to 500 µs |
| A circle of radius 200 filled (202 triangles) | 10 µs |
| A star of 200 edges that cross 19,700 times, non-zero | 40 to 44 ms |
| The same, even-odd (221,436 triangles: every little region gets a fringe) | 325 to 326 ms |
| The circle drawn into a 400 by 400 image by the CPU | 6 to 8 ms |

Paths that cross themselves a great deal cost in proportion to their crossings; the shapes of
an interface (icons, charts, rounded shapes) are tessellated in microseconds, and `ui` keeps each
icon's mesh for its size. A fill does work for each band in proportion to the edges that pass
through it, so a shape with thousands of edges that all span much of its height, as a comb or
an area chart of thousands of noisy samples, takes time that grows with the square of its
edges: about a second for a comb of 1,200 teeth or a chart of 4,000 samples in a debug build.

## Not yet

Dashes; gradients (the scene's `Path` has one colour); inner and outer stroke alignment; a
`Canvas` element to draw paths in `ui`; parsing whole SVG files (`ui` keeps icons as path data).
