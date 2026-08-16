---
name: stealth
description: How to add or change browser fingerprint spoofing in rustenium-identity — the native-shape rules for JS patches, where injection must happen (CDP target attachment, not JS), the invariants canvas/audio noise must preserve, and the layering rule that keeps stealth out of rustenium. Use whenever touching js/*.js, src/script/, src/cdp.rs, or rustenium's target/session code.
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

Current approach, and why:

- **Canvas:** only pixels that differ from their left neighbour *and* are fully
  opaque. Opaque-only because the premultiply round-trip is lossy below alpha 255.
  Low bit **forced** to a function of position, not `±1` — forcing is idempotent, so
  double-application through different read paths agrees.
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
- The scratchpad harnesses (copy into the repo if you want them kept): a port of the
  24-trap prototype audit with **real V8 natives as control** (a control is essential —
  it proves the port, not the patch), the canvas/audio invariant probes, and a CDP
  driver.

Always run a **`NOINJECT` baseline** and diff. Residual signals often belong to
headless Chrome, not to your changes — knowing which is the difference between fixing
a bug and chasing a ghost.

Two ways to read red in a detector's UI: a *lie* flag (you were caught modifying),
versus *low-entropy* styling (your value fell off a known-good table, so the signal is
discarded). They mean different things and have different fixes.
