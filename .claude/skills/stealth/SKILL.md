---
name: stealth
description: How to add or change browser fingerprint spoofing in rustenium-identity — the native-shape rules for JS patches, where injection must happen (CDP target attachment, not JS), the invariants canvas/WebGL/audio noise must preserve, why the persona's browser version must match the installed binary, and the layering rule that keeps stealth out of rustenium. Use whenever touching js/*.js, src/script/, src/cdp.rs, src/preset.rs, or rustenium's target/session code.
---

# Stealth work in rustenium-identity

Everything here was established by measuring against real detectors in real Chrome,
not by reasoning. Where a claim is load-bearing, the check that proves it is named.
**Re-measure before trusting any of it** — detectors change.

## The one rule that governs everything

> A spoof is detected by its **shape and its side effects**, almost never by its value.

Detectors do not ask "is 16 cores plausible". They ask "is the function backing
`navigator.hardwareConcurrency` still shaped like a native one", and "does a solid
`fillRect` still read back uniform". Get the shape right and implausible values pass;
get it wrong and perfect values fail.

## Layering — do not violate this

```
rustenium            general automation. MUST NOT contain stealth-explicit code,
                     naming, or comments. Support it generically.
rustenium-identity   all stealth policy lives here.
```

rustenium may grow capability that stealth depends on (per-target injection, override
replication) — but justified as framework correctness ("the browser should not disagree
with itself"), never as evasion. **Do not name detectors, "stealth", "spoof", or
"fingerprint" in rustenium.** This was corrected once; do not reintroduce it.

Related: `rustenium-core` and the generated definition crates are the user's domain.
Definition changes go through **`rustenium-generator`**, never the emitted output —
hand-edits are wiped on regeneration. (`base.rs` is the one hand-written exception.)

## Writing a JS patch

Only three function forms have native shape — own keys exactly `['length','name']`,
non-constructible, not extendable:

| form | own keys | native-shaped |
|---|---|---|
| `function () {}` (sloppy) | `arguments,caller,length,name,prototype` | no |
| `function () {}` (strict) | `length,name,prototype` | no |
| **arrow**, **object-literal getter**, **method shorthand** | `length,name` | **yes** |

Use `PropertyModifier` (`js/property_modifier.js`) — it builds all three correctly.
Never hand-roll a patch with `function`.

Also required:

- **Brand checks delegate to the real getter.** `origGet.call(this)` before returning
  the fake value, so `Navigator.prototype.platform` throws the genuine
  `Illegal invocation` TypeError.
- **Patch the prototype, not the instance.** An own descriptor on `navigator` rather
  than `Navigator.prototype` is checked for directly.
- **Never `Proxy` `Function.prototype.toString`.** V8 renames the stack frame
  `at Function.toString` → `at Object.toString`, which is a one-line detection. Use
  method shorthand. Verified with a pristine control.
- **Prefer real `delete`** over faking absence. WebIDL members are configurable, so
  deleting works and removes nothing to hide. Faking it means patching
  `getOwnPropertyDescriptor`/`hasOwn`/`hasOwnProperty` — five more functions to fake.
- **Cross-realm:** child realms delegate `toString` to the parent. Registries are
  per-realm; audits run from a nested `about:blank` iframe.
- **Originals are per-prototype.** `getImageData` brand-checks its receiver, so the
  `CanvasRenderingContext2D` one throws `Illegal invocation` on an
  `OffscreenCanvasRenderingContext2D`. Capture both and dispatch on receiver type.
  This bug hid inside a `try/catch` that fell back to *unnoised* output, so
  `convertToBlob` and `toDataURL` silently disagreed — which is precisely what gets
  compared. Be suspicious of any `catch` whose fallback is "return the real value".
- **Terminate every fragment.** The bootstrap is concatenated from templates, and ASI
  never inserts a semicolon before `(`. A fragment ending `})()` followed by the next
  block's `(function () { ... })()` parses as a single call of the first one's
  `undefined` result and throws `TypeError: (intermediate value)(...) is not a
  function`, killing every patch after it. Join fragments with a bare `;`.

## Noise must preserve invariants

Unconditional noise is worse than no noise. These hold on real hardware and are
one-line probes:

- A solid `fillRect` reads back **perfectly uniform**.
- An untouched canvas reads back **all zero**; after `clearRect`, `Math.max(...data)`
  must be `0`.
- A **silent** audio buffer stays silent, a buffer the **page wrote** reads back
  byte-exact (a standard trap writes a known constant and requires every sample to
  match), and `getChannelData` agrees with `copyFromChannel`. These are why audio
  noise, if ever reintroduced, must be multiplicative and confined to buffers from
  `startRendering()`.
- A PNG round-trip is lossless, so encode→decode→read must equal a direct read.
- A WebGL render of a flat colour keeps its **channel relationships** — for
  `gl_FragColor = vec4(1,0,0,1)`, `red === alpha` in every pixel, coverage included.

Current approach, and why:

- **Canvas:** only pixels that differ from their left neighbour *and* are fully
  opaque. Opaque-only because the premultiply round-trip is lossy below alpha 255.
  Low bit **forced** to a function of position, not `±1`.
- **Idempotence needs both halves.** Forcing rather than adding makes the *write* a
  no-op the second time — necessary, but not sufficient. The *eligibility test* must
  also be blind to what the write changes, so compare neighbours with bit 0 masked:
  `(r & 0xFE) !== (pr & 0xFE)`. With a raw compare, forcing a pixel makes its
  right-hand neighbour — until then equal, so skipped — suddenly differ, so that
  neighbour becomes eligible on the **second** pass only. A canvas is read back both
  directly and through encode→decode→draw→read, and the second path applies the
  transform twice. Measured before the mask: 109 of 57,600 bytes disagreed, deltas
  `±1`. Generalise: any rule whose own input the transform can modify has this bug.
- **Skip canvases under 16×16.** Detectors use a tiny fixed render (2×2 with an
  antialiased arc) *because it is low entropy* — identical on every machine of an
  engine, which is what makes a known-good lookup table possible. Noising it cannot
  help unlinkability and can only move you off the table.
- **Audio: do not noise it at all.** Detectors hold a table of known-good channel
  sums per compressor gain, and ordinary hardware already lands in it (measured:
  `124.04347527516074`, one of 14 for its gain). Any perturbation falls between known
  values and is then rendered as a character-level diff against the nearest one. The
  table is small *because* audio carries little entropy, so noising buys almost no
  unlinkability while making the value visibly non-standard. Snapping to a *different*
  known sum from the same group would in principle give both — differing from this
  machine while still reporting a value real hardware reports. **Attempted and
  measured: not achievable.** `includes()` compares floats exactly, and samples are
  `Float32Array` while the sum accumulates in float64. The smallest sample in the
  summed range is ~`7.86e-5`, whose float32 ulp moves the total by ~`9.4e-12`; the
  float64 ulp at a sum of ~124 is ~`1.4e-14`. The finest available nudge is ~660x
  too coarse, and a best effort landed ~`9e-9` away.

  A search over sample perturbations was then built and measured, because the
  sequential accumulation looked like it might scramble the low bits: 300,000
  perturbations produced only **1,159 distinct sums** across a range spanning
  **8.8 million float64 grid steps** — 0.0% density, and not one pair of reachable
  values adjacent on the grid. The reachable set is a sparse lattice ~7,700x coarser
  than the grid, because perturbing a sample moves the total by its float32 ulp
  (~3e-8), which dwarfs the float64 ulp (~1.4e-14), so the result is determined
  rather than randomised. A given target is reachable with probability ~1.3e-4.

  **This is not a search problem — the value is not in the image of the function.
  Do not retry it.**
- **DOMRect: do not noise it at all.** `right - left == width` is asserted under
  exact equality, and float subtraction is not associative, so it cannot be
  satisfied. Rect entropy belongs at the browser layer (DPR/zoom/fonts).
- **WebGL `readPixels`: do not noise it at all.** A shader writes whole colours, so a
  rendered pixel's channels are locked to one another and antialiasing scales them
  together. The standard probe renders `vec4(1,0,0,1)` into 41×41 and asserts
  `red === alpha` everywhere. Per-channel noise cannot survive it: moving red breaks
  the equality, and moving alpha to match makes an opaque pixel read back 254, which
  is its own tell. Measured 25 mismatches, on exactly the eligible pixels — those just
  inboard of an antialiased edge, fully opaque but differing from their left
  neighbour. Little is lost: the render is flat-shaded, so it carries almost no
  hardware entropy (same argument as the low-entropy canvas skip), and against a
  detector holding GPU ground truth the pixels are already wrong. Noising makes them
  match *neither* card, which is worse than matching the real one — unique rather than
  merely inconsistent. The renderer/vendor **strings** are still spoofed.

## Injection reaches targets, not pages

Workers and cross-origin iframes are **separate targets with separate realms**.
`Page.addScriptToEvaluateOnNewDocument` covers a document and its same-origin frames
only — it does not exist for workers at all.

```
same-origin iframe   not a target; covered by the parent's registration
cross-origin iframe  own target (type `iframe`); needs its own registration
worker               own target; Runtime.evaluate while frozen
service worker       own target, BROWSER-scoped — belongs to no tab
```

So: connect at the **browser** endpoint (`/json/version`), `Target.setAutoAttach
{autoAttach, waitForDebuggerOnStart, flatten}`, and inject while the target is frozen.
That pause is the only window where what you install is invisible to the target's own
code.

Two orderings are load-bearing:

1. **Re-arm auto-attach on the child before releasing it.** The rule is scoped to the
   session it was sent on and is not inherited; otherwise a worker spawned in the
   first tick escapes.
2. **Release unconditionally**, including on failure. A target left waiting for the
   debugger never runs — the symptom is a page that never finishes loading.

**Never hold the session mutex across a round trip in the attach path.** Doing so
serialises every attaching target behind every other one (including extensions and
browser UI), the frozen worker blows the page's timeout, and the page reports it as
*blocked* — which looks like a spoofing failure but is a latency failure.

**`uaFullVersion` needs the deprecated `fullVersion` field.** Nothing else feeds it —
not `fullVersionList` — and unset, the browser answers `getHighEntropyValues` with its
*own* real version next to the persona's everywhere else. The generator drops
deprecated properties, so use `send_command_extended` to merge
`{"userAgentMetadata": {"fullVersion": "..."}}` into the params. Send it on
**both** `Emulation.setUserAgentOverride` and `Network.setUserAgentOverride`: the
second carries its own copy of the metadata and lands last, so without the extension
it resets what the first set.

Overrides (`Emulation.setUserAgentOverride`, `setTimezoneOverride`,
`setLocaleOverride`, `setHardwareConcurrencyOverride`, `Network.setUserAgentOverride`)
configure a *session*. rustenium replicates them to every target automatically via
`REPLICATED_OVERRIDES`. Add to that list only **overrides**, never operations —
replicating `navigate` would send every worker to a URL.

## Match the persona's browser version to the real binary

**Spoof the same major version the installed Chrome actually is.** The UA string is the
only part of a version claim you control; the engine leaks the rest. Detectors
feature-detect the build — which CSS properties parse, which `window` members exist,
which JS builtins and syntax are present — and each maps to a release range that no
amount of UA rewriting moves.

Measured on browserscan.net with a persona claiming Chrome 124 running on a Chrome 146
binary, the server answered:

```json
{"cssVersion":"146","windowVersion":"146","jsVersion":"146",
 "liedCSS":true,"liedJS":true,"liedWindow":true,
 "distanceCSS":22,"distanceJS":22,"distanceWindow":22}
```

Three independent detections agreeing on the real version, and an exact 22-release
distance from the claim. There is no JS-side fix: you cannot remove a CSS property the
engine parses or add a `window` member a later build introduced, and trying to would
create far louder tells than the version gap.

So derive the major version from the running binary rather than pinning it in the
preset, and vary only what the binary cannot contradict — OS, GPU strings, locale,
screen, timezone. A hardcoded version also *ages into* this failure the moment Chrome
updates, so a preset that measured clean last month will not stay clean. The patch
components are still free to differ; only the major is checked this way. See also
`uaFullVersion` above, which needs the deprecated `fullVersion` field.

Related: values that are impossible in principle are worse than a version gap.
`navigator.deviceMemory` is clamped by the spec to a power of two in `[0.25, 8]`, so
`16`, `36` and `6` are all values real Chrome cannot report (measured: a 31.7 GB machine
reports `8`). Low-entropy fields like this should be *clamped to the legal set*, not
sampled freely — the same trade the low-entropy canvas skip already makes.

## What NOT to do

- **Do not fake `navigator.plugins`.** Chrome's real set is identical on every install
  (zero entropy); `Plugin`/`MimeType` are not constructible so a fake cannot pass the
  audit; and an empty list is itself a headless signal.
- **Do not delete `navigator.webdriver`.** Its *absence* on a build new enough to have
  it is the tell. Spoof to `false` only if the launch flag left it `true`.
- **Do not correct values at a message boundary.** Rewriting `MessageEvent.data` to
  fix what a service worker reported enumerates keys and can never be complete — it
  leaked `userAgentData` within a day. Inject into the target instead.
- **Do not noise something to make it different.** Noise makes you *unique*, and
  uniqueness is itself a fingerprint. Blending in and being unlinkable are different
  goals; know which you are buying.
- **Do not trust a single metric.** "0% stealth" was true while canvas was trivially
  detectable — that block simply does not probe canvas. Always run the independent
  probes too.
- **Do not assume it works because it compiles.** Every real bug this session was
  found by measuring in Chrome.

## Accept that some things are unwinnable from JS

- A detector holding **ground truth** for what a given GPU renders beats any canvas
  strategy — you are not running that GPU. The honest options are matching identities
  to real hardware, or accepting the flag.
- WebGL numeric capabilities (`MAX_TEXTURE_SIZE` etc.) come from the **real** GPU. The
  renderer *string* is spoofable; the capability profile is not, and known
  (brand → capabilities) pairings are checked. Fixing this means shipping a full
  per-GPU capability profile, not two strings.
- Engine identity is not derived from the UA (e.g. the `(-1).toFixed(-1)` error
  message length), so a Safari persona on Chromium cannot be made airtight.

## Verifying

Do not eyeball it. Reusable:

- `cargo run --example verify -- <preset>` — launches, navigates, polls, prints
  stealth/headless/hashes/flagged.
- `cargo run --example noise_probe` — the canvas/WebGL invariant checks locally,
  de-obfuscated from a real detector, with `NOINJECT=1` for the baseline and
  `CHECK_BUNDLE=1` to evaluate the generated bootstrap and surface a throw.
- `cargo run --example browserscan` — drives browserscan.net/canvas for real and taps
  `fetch`/XHR, so the server's verdict and its inputs are visible rather than inferred.
- The scratchpad harnesses (copy into the repo if you want them kept): a port of the
  24-trap prototype audit with **real V8 natives as control** (a control is essential —
  it proves the port, not the patch), the canvas/audio invariant probes, and a CDP
  driver.

Always run a **`NOINJECT` baseline** and diff. Residual signals often belong to
headless Chrome, not to your changes — knowing which is the difference between fixing
a bug and chasing a ghost.

**Prove the patch is live before believing a green result.** A run where the injection
silently did nothing produces the *same all-green output* as a correct one. Carry a
control that must change — a canvas hash that differs from the `NOINJECT` baseline, or
a known-eligible pixel read back with its forced bit. An identical hash across baseline
and injected means the patch is not running, not that it is perfect. A whole session was
spent reasoning about noise bugs that could not have been firing, because the bundle was
dead and every check came back clean.

**An exception inside a CDP init script never reaches `window.onerror`.** A bootstrap
that dies halfway looks exactly like one that works: no page errors, and every patch
*before* the throw still functions — so partial success reads as full success. To find
it, evaluate the generated bundle inside a `try/catch` in a page that has **not** had it
applied, and print the stack.

Two ways to read red in a detector's UI: a *lie* flag (you were caught modifying),
versus *low-entropy* styling (your value fell off a known-good table, so the signal is
discarded). They mean different things and have different fixes.

### browserscan.net/canvas, mapped

Three rows, and the last one is a **server** verdict — the page posts its findings and
reads a grade back, so the cause is not visible in the DOM:

| row | check |
|---|---|
| Canvas native | `toDataURL.toString()` matches `/native/i` |
| Stability | two `toDataURL()` reads of one canvas must be equal |
| **Anthropogenic Noise** | grade from `/api/…`; red when the 5th array element is `"2"` or `"3"` |

Five local checks feed that grade: two canvases rendered the same way must encode
identically (one paints text then covers it with an opaque rect — the noise must key off
final pixels, not draw calls); a PNG round-trip must equal a direct read; OffscreenCanvas
`convertToBlob` must equal `toDataURL`; a 21×120 `#66666666` field with an `"H"` must read
back all-`102` except a hardcoded glyph pixel set (alpha is 102/163 there, never 255, so
an opaque-only rule skips it); and the WebGL `red === alpha` probe.

The noise probes only run if the **identity-coherence gate above them already failed** —
pass that and the verdict short-circuits to clean regardless of canvas. Class names are
hashed (`_1om0kba`), so scrape by the `use[href*="status"]` icons, and note the panel
renders lazily: no icon exists at all while its loading ref is set.
