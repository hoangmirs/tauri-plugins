# tauri-plugins

MIT-licensed Tauri v2 plugins, built so an app needs only a line or two to
get each one. No product names, no secrets: everything product-specific is
passed in by the app that uses them.

## `tauri-plugin-update-gate`

Reads one JSON document over HTTP and tells an app whether the installed
copy is too old to run. The plugin renders nothing — the update screen, in
the app's own language and brand, is the app's job.

### The gate fails open

If the document can't be fetched, the response is over 64 KiB or isn't
valid JSON, or a version field doesn't parse as semver, the gate answers
`ok` rather than raising an error. **A gate that cannot be read must never lock anyone out.**
Correspondingly: never raise `minVersion` to a version the app stores
haven't actually released yet — the moment you do, every install still on
an older build is locked out with no way to update.

### The JSON document

```json
{
  "minVersion": "1.2.0",
  "latestVersion": "1.4.0",
  "message": { "en": "A new version is available.", "vi": "Đã có bản cập nhật." },
  "url": { "ios": null, "android": null, "macos": "https://example.com/download" },
  "platforms": { "ios": { "minVersion": "1.1.0" } }
}
```

- `minVersion` / `latestVersion` — semver strings (pre-releases like
  `1.2.0-alpha.1` compare as older than their release). Either may be
  omitted. Leave build metadata (`+…`) out of them: semver compares it.
- `message` — a map of language code to the text shown to the player. The
  command picks the entry for the resolved language, falling back to `en`.
  Keys are two-letter language codes only (`en`, `vi`, `pt`): the resolved
  language is the part before the first `-`, `_` or `.`, and must be two
  letters, so `pt-BR` and `zh-Hant` look up `pt` and `zh`, and a
  three-letter code such as `fil` is never used.
- `url` — a map of platform (`ios`, `android`, `macos`, `windows`, `linux`)
  to a download link, or `null` when there isn't one for that platform.
- `platforms` — optional. A platform's own `minVersion` and/or
  `latestVersion`, for when the stores release on different days: raise the
  top level once Android has 1.3.0, and hold iOS back until its review
  passes. A field a platform leaves out comes from the top level, and
  `latestVersion` in the answer is that platform's own. In the example
  above, iOS forces below 1.1.0 while everything else forces below 1.2.0.
- Any other field in the document is ignored, so an app can keep its own
  keys in the same file without the plugin tripping over them.

### Setup (Rust)

```rust
use tauri_plugin_update_gate::Config;

tauri::Builder::default()
    .plugin(tauri_plugin_update_gate::init(
        Config::url("https://example.com/app-config.json"),
    ))
```

`Config::url` also takes `.ttl(Duration)` (default 6 hours — how long a
fetched document is trusted before it's fetched again) and
`.timeout(Duration)` (default 5 seconds — how long the fetch waits for a
response). TLS is verified against the Mozilla root bundle compiled into
the plugin, not the OS store, so serve the document from a host with a
publicly trusted certificate. The running version always comes from
Tauri's own
`PackageInfo`; no app passes its version in, so none can pass the wrong
one.

The app must also enable the plugin's default permission in its capability
file:

```json
{ "permissions": ["update-gate:default"] }
```

### Use (TypeScript)

```ts
import { checkUpdate } from "tauri-plugin-update-gate-api";

const gate = await checkUpdate(myAppsChosenLanguage);
// gate.state: "ok" | "optional" | "forced"
```

`checkUpdate(lang?: string, options?: { timeoutMs?: number })` calls the
`check` command and resolves to:

```ts
type Gate = {
  state: "ok" | "optional" | "forced";
  latestVersion: string | null;
  message: string | null; // picked for `lang`, already localized
  url: string | null;     // picked for this platform
};
```

- `forced` — the running version is below `minVersion`.
- `optional` — it's below `latestVersion` but not below `minVersion`.
- `ok` — otherwise, and on every failure (see "The gate fails open" above).

**Pass `lang` explicitly.** If you don't, the package sends
`navigator.language`, which every Tauri webview defines — so the message
comes back in the OS's UI language, not the one the app is showing. Pass
the language the app itself is showing, from its own Settings, so the
message matches it. (Only when there is no `navigator.language` at all does
the Rust side fall back to the OS locale environment — `LC_ALL`, then
`LC_MESSAGES`, then `LANG` — and then `"en"`.)

`checkUpdate` never rejects. If the command doesn't answer within
`timeoutMs` (default 10 000), it resolves to the open gate. Keep
`timeoutMs` above the Rust `.timeout(...)` (default 5 seconds), so a slow
network is answered by the plugin, and this only fires when the command
itself never answers. A `timeoutMs` that isn't a positive, finite number of
milliseconds a timer can hold (0, a negative, `NaN`, above 2³¹−1) means the
default, since a timer that fires at once would switch the gate off.

**Confirm the gate is live.** A missing `update-gate:default` capability,
or a plugin that was never registered, makes `checkUpdate()` quietly
resolve to the open gate, exactly as an unreachable document does. Once, in
a dev build, point the app at a document whose `minVersion` is above the
running version and check that it answers `forced`.

On the plain web (no Tauri runtime) `checkUpdate` resolves to the open gate
without making a request, since a browser always loads the newest code.

The command signature is `Result<Gate, String>` because Tauri requires
`Result` of an async command that borrows managed state — it never
actually returns `Err`; every failure is folded into the open gate before
`check` returns.

A panic in the network stack is caught and answered as the open gate too —
but only when the app is built with `panic = "unwind"`, Rust's default. An
app built with `panic = "abort"` crashes on such a panic instead of failing
open.

## `tauri-plugin-posthog-anon`

Queues anonymous usage events on disk (or, on the plain web, in
`localStorage`) and sends them to PostHog in batches. No product names, no
secrets: the project key is public by design (PostHog's ingestion keys are
meant to ship in client code) and is passed in by the app, same as every
other plugin here.

Not to be confused with
[`tauri-plugin-posthog`](https://crates.io/crates/tauri-plugin-posthog), a
separate plugin that sends each event as it happens and supports `identify`.
This one keeps events on disk until they can be sent, refuses identity, has
an opt-out, and runs on the plain web too.

### Anonymous only

Every event carries `"$process_person_profile": false`, which a caller's
own properties can never override — PostHog never creates a person profile
for it, and bills it at its cheaper anonymous-event rate. There is no
`identify` call, no way to pass a `distinct_id`, and no person properties:
PostHog's identity events (`$identify`, `$create_alias`,
`$merge_dangerously`, `$groupidentify`) are refused as event names, and
`$set`, `$set_once`, `$unset`, `$groups` and `$anon_distinct_id` are
stripped from any event's properties. `distinct_id` is a random v4 UUID
made once per install (once per browser on the web) and kept on disk — an
app data file, or `localStorage` on the web — so the same install is
recognizable across launches without being identifiable. Under Tauri it is
only made when the first event is queued, so an install that opted out
before sending anything never gets one.

An event's `properties` are the caller's own, merged onto what the plugin
adds — `distinct_id`, `$process_person_profile: false`, `$lib`
(`tauri-plugin-posthog-anon`, or `tauri-plugin-posthog-anon-web` on the plain web),
`$lib_version`, `$app_version` (under Tauri, the `PackageInfo` version of
the app that captured the event, even if a later version sends it; on the
web, whatever `appVersion` was passed to `init`, and left out entirely when
none was), `$os` (`iOS`,
`Android`, `macOS`, `Windows`, `Linux`, or `Web`), and `platform` (the same,
lowercased, `windows`/`linux`/`web`/…). The JS side also adds `$locale`
from `navigator.language`, when there is one, since only it can see the
browser's locale. A caller's property of the same name overrides the
plugin's own — except `distinct_id` and `$process_person_profile`, which
are re-applied last and can never be shadowed. Each event also carries its
own `uuid` (v4) and its capture-time UTC `timestamp`, both assigned once
and kept unchanged through however many retries it takes to send — so a
resend lands as the same event, and PostHog drops the duplicate by `uuid`.

### Setup (Rust)

```rust
use tauri_plugin_posthog_anon::Config;

tauri::Builder::default()
    .plugin(tauri_plugin_posthog_anon::init(Config::new("phc_your_project_key").eu()))
```

`Config::new(key)` defaults to PostHog's US cloud; `.eu()` switches to the
EU cloud, `.us()` back to US, and `.host(url)` points at a self-hosted
instance or a reverse proxy. `.flush_every(duration)` sets how often the
queue is sent, 30 seconds by default and never under 1 second. A longer
wait puts more events in each request, for an app whose events come one
at a time. TLS is verified against the Mozilla root
bundle compiled into the plugin, not the OS store — same as update-gate,
and for the same reason: the platform verifier needs JNI set up on
Android, which a plugin with no native code cannot do, and panics without
it.

The app must also enable the plugin's default permission in its capability
file:

```json
{ "permissions": ["posthog-anon:default"] }
```

### Use (TypeScript)

```ts
import { init, track, flush, setOptOut, isOptedOut } from "tauri-plugin-posthog-anon-api";

init({ apiKey: "phc_your_project_key", host: "https://eu.i.posthog.com", appVersion: "1.2.3" });
await track("game_finished", { moves: 12 });
await flush();
await setOptOut(true);
await isOptedOut(); // false once opted back in
```

- `init({ apiKey, host?, appVersion?, flushEveryMs? })` — **web only.** Under Tauri it's a
  no-op, since Rust already holds its own config from `Config` at plugin
  `init`; `host` defaults to PostHog's US cloud, and `appVersion` (the
  app's own version, not the package's) feeds `$app_version` on events sent
  from the web — without it, web events carry no `$app_version` at all.
  `flushEveryMs` is the web's `flush_every`: 30 000 by default, never under
  1 000.
  If an earlier page left events queued, `init` starts sending them.
- `track(event, properties?)` — queues an event, the same shape whichever
  side sends it, so PostHog can't tell.
- `flush()` — asks for a flush now. Under Tauri it returns as soon as the
  worker has been asked, without waiting for the network; on the web it
  awaits the request itself. On a hidden page it sends like the `pagehide`
  flush, with `keepalive`, so an app can call it as it goes to the
  background.
- `setOptOut(out)` — opts the install out or back in.
- `isOptedOut()` — the install's current opt-out state.

None of the five ever rejects: a dead command, a throwing `localStorage`, a
network failure — every failure is swallowed and logged (Rust side, at
`warn`), never surfaced to the caller. Analytics must never be the reason
an app crashes or shows an error.

### Queue, flushing, and retries

Events wait in a queue — a JSON-lines file in the app's data directory
under Tauri, a JSON array in `localStorage` on the web — until they're
sent. Past **1,000 events or 1 MB**, whichever comes first, the oldest
events are dropped to make room; a single event whose own serialized size
is already over the 1 MB limit is refused outright, since eviction can
only make room by dropping *other* events.

A flush is triggered when **20 events** are waiting, every **30 seconds**
(or the app's `flush_every` / `flushEveryMs`),
once on launch (on the web, at `init`), best-effort on app exit (waited
for at most **2 seconds**; whatever hasn't sent by then stays queued for
next launch), and — web only — on `pagehide`. Each request carries at most
**100 events**; a larger queue is sent in several requests, one after the
other, until it is empty or one fails. The `pagehide` flush is the
exception: it sends one request with `keepalive`, cut to at most **60 KiB**
because browsers refuse a larger keepalive body, and leaves the rest for
the next page. Every request is bounded by a
**10-second** timeout, treated the same as a network failure. A failed
send keeps its events queued and backs off before retrying: **30 seconds**
the first time, doubling on each failure after that, capped at **10
minutes**; any successful send resets the backoff to zero. Because each
event keeps the same `uuid` across retries, a batch that PostHog actually
received but whose response was lost is simply de-duplicated on resend.

Each event keeps the `timestamp` of the moment it was captured, by the
device's clock. Each request also carries `sent_at`: the device's clock as
that request is built, so a retry says when it was retried. PostHog takes
its own time less `sent_at` as the device clock's error and moves every
`timestamp` in the batch by it, so a device set an hour behind does not
file its events an hour early. A proxy in front of PostHog can do the same.

### Opting out

`setOptOut(true)` takes effect before the call returns: capture stops at
once, the choice is saved (and persists across launches), and a flush
already in flight stops after the batch currently on the wire — at most
one batch sent before the opt-out can still land. The queued events
themselves are deleted at once on the web; under Tauri, the worker clears
them right after — once any request already in flight has finished — or,
if the app quits before that, at the next launch. Either way, nothing
still queued at the moment of opting out is ever sent — not even if the
install opts straight back in before the worker gets round to clearing,
and not even an event that was already on its way to the worker when the
opt-out landed. `setOptOut(false)` opts back in; nothing already deleted
is replayed.

On the web, every tab of the same origin shares the one queue and opt-out
in `localStorage`, without coordinating: two tabs writing the queue at
once can lose an event, and an opt-out in one tab reaches another at that
tab's next `track`.

### Event names

An event name is trimmed and must come out non-empty, at most 200
characters, and not one of PostHog's identity events; an invalid name — or
an event too large for the queue — is dropped. Under Tauri the drop is
logged at `warn`, naming the event (cut to 64 characters) but never its
properties, so nothing a caller passed as a property value ends up in a
log line; on the web it is dropped silently.

A panic in the worker or the network stack is caught and answered as a
dropped send, the same as any other failure — but only when the app is
built with `panic = "unwind"`, Rust's default. An app built with
`panic = "abort"` crashes on such a panic instead of failing quietly.

## `tauri-plugin-silent-mode`

Tells an app whether the phone is set to silent or vibrate, and when that
changes, so its sounds can keep to the choice the player made for the whole
phone. The plugin plays and mutes nothing itself: what to do while the phone
is quiet is the app's call.

### Where it reads anything

- **Android** reads the ringer mode (`AudioManager.getRingerMode`) and sends
  `change` whenever it moves. Android's silent and vibrate modes only touch
  the ringer and notifications, so media, a game's sound included, plays on
  through them unless the app asks.
- **iOS** answers `normal`. The silent switch already mutes an app's sound
  when the page or app asks for ambient audio (`navigator.audioSession.type =
  "ambient"` in a webview), and there is no public way to read the switch.
- **Desktop and the plain web** answer `normal`: there is no such mode.

### Setup (Rust)

```rust
tauri::Builder::default().plugin(tauri_plugin_silent_mode::init())
```

The app must also enable the plugin's default permission in its capability
file, which allows `state` and listening for `change`:

```json
{ "permissions": ["silent-mode:default"] }
```

### Use (TypeScript)

```ts
import { isQuiet, onSilentModeChange, silentMode } from "tauri-plugin-silent-mode-api";

let quiet = isQuiet(await silentMode());
const stop = await onSilentModeChange((mode) => (quiet = isQuiet(mode)));
```

`mode` is `"normal"`, `"vibrate"` or `"silent"`. Read it once and keep it:
`change` says when it moves, so nothing needs asking before each sound.
Neither call ever rejects; anything unreadable is `"normal"`, so an app that
cannot tell stays audible.

## `tauri-plugin-store-review`

Asks the phone to show its own rating prompt: the App Store's on iOS 16.4 and
later, Google Play's on Android. On a desktop the command does nothing.

The phone decides whether the prompt shows. iOS shows it 3 times in 365 days
at most. Play has a limit it does not publish. Neither store tells the app
whether the prompt showed or what the player chose, so `request_review`
returns nothing. Ask after a moment the player enjoyed, and not from a
button: when the limit is used, the tap does nothing.

The prompt shows in an iOS development build every time, and sends nothing.
It never shows in TestFlight. On Android it shows only in an app installed
from Google Play, such as a test track.

### Setup (Rust)

```rust
#[cfg(mobile)]
app.handle().plugin(tauri_plugin_store_review::init())?;
```

Add `store-review:default` to a capability for the phones.

### Use (TypeScript)

```ts
import { requestReview } from "tauri-plugin-store-review-api";

await requestReview();
```

## `tauri-plugin-keep-awake`

Keeps a phone's screen on while the app asks it to, and lets it sleep again.
iOS sets `isIdleTimerDisabled`. Android sets `FLAG_KEEP_SCREEN_ON` on the
app's window. On a desktop the command does nothing.

A web view's screen wake lock is not enough here. Android's system web view
has none, and inside an iOS app it is not reliable. The platform's own switch
needs no permission and no prompt.

The switch holds only while the app is on screen. Once the app goes to the
background the phone sleeps as usual, and the switch is back in force when
the app returns. Turn it off when the reason ends, or the screen stays on
for as long as the app is open.

### Setup (Rust)

```rust
#[cfg(mobile)]
app.handle().plugin(tauri_plugin_keep_awake::init())?;
```

Add `keep-awake:default` to a capability for the phones.

### Use (TypeScript)

The package is `tauri-plugin-stay-awake-api`: npm refuses
`tauri-plugin-keep-awake-api` as too close to another package's name.

```ts
import { keepAwake } from "tauri-plugin-stay-awake-api";

await keepAwake(true);
// later
await keepAwake(false);
```

## `tauri-plugin-sensors`

Reads a phone's motion and compass heading, so a game can be played by
tilting, turning or shaking the phone. It also holds the screen's rotation
while a game reads them, so a tilt does not turn the page. The plugin asks
for no permission, and no reading leaves the device: each one goes only to
the app's webview.

### Where it reads anything

- **iOS** reads CoreMotion's device motion, from one `CMMotionManager`.
  `motion` sends its gravity, rotation rate and user acceleration. `heading`
  sends its `heading`, from the north-referenced frame
  (`xMagneticNorthZVertical`). One stream serves both kinds.
- **Android** reads `SensorManager`. `motion` joins the gravity, gyroscope
  and linear acceleration sensors. A phone without the gravity sensor gets
  gravity and acceleration from the accelerometer, through a low-pass filter.
  `heading` reads the rotation vector. The sensors stop while the app is in
  the background, and start again when it comes back.
- **Desktop and the plain web** have no sensors. `available` answers no kinds,
  and the other commands do nothing.

Each reading reaches the webview as the event `reading`:

```ts
{ kind: "motion", g: [x, y, z], r: [x, y, z], a: [x, y, z], at }
{ kind: "heading", deg, at }
```

`g` is gravity and `a` is user acceleration, in g. `r` is the rotation rate,
in rad/s. All three are in the device's natural frame, with CoreMotion's
signs on both systems: a phone lying face up reads `g` of about `[0, 0, -1]`.
`deg` is degrees from magnetic north, 0 to 360. `at` is in milliseconds on a
clock that only counts up. It is not the time of day, and the two systems
start it at different points, so compare it only with other readings.

A sensor runs at 1 to 60 readings a second. The plugin holds a faster or
slower rate to that range.

`lock_rotation` holds the screen at the orientation it has now, and
`unlock_rotation` puts back the orientations the app had before. Android sets
`SCREEN_ORIENTATION_LOCKED`. iOS sets the root view controller's supported
orientations through tao's own setter, so it holds only in a Tauri app.

### Setup (Rust)

```rust
#[cfg(mobile)]
app.handle().plugin(tauri_plugin_sensors::init())?;
```

Add `sensors:default` to a capability for the phones. It allows the five
commands and listening for `reading`.

### Use (TypeScript)

```ts
import { available, lockRotation, onReading, start, stop, unlockRotation } from "tauri-plugin-sensors-api";

if ((await available()).includes("motion")) {
  const stopListening = await onReading((reading) => {
    if (reading.kind === "motion") tilt(reading.g);
  });
  await lockRotation();
  await start("motion", 30);
  // later
  await stop("motion");
  await unlockRotation();
  stopListening();
}
```

No call ever rejects. Outside Tauri and on a desktop, `available()` answers
`[]` and no reading comes.

## `tauri-plugin-share-file`

Opens Android's share sheet for one file, such as a picture the app drew.
Android's system web view has no `navigator.share`, so a page there cannot
hand a file to another app. iOS and desktop web views have
`navigator.share`, and there the command answers `"unsupported"`.

### What the plugin does on Android

1. It writes the file to the app's cache, in a `share-file` folder. The
   folder is cleared before each write, not after a share: the app the
   player picked may still be reading the last file.
2. It opens the system share sheet with `ACTION_SEND`. The file goes out
   through the plugin's own `FileProvider` (`<applicationId>.sharefile`),
   with read access for the app the player picks. It has its own class, so
   it does not clash with a `FileProvider` the app declares already.
3. It answers `"shared"` when the player picks an app, and `"cancelled"`
   when the sheet closes without a pick. `"shared"` means only that the
   player picked an app. The plugin cannot tell whether that app sent
   anything.

The command needs no permission from the player.

### Limits

- `data` is the file as base64, with no `data:` prefix. It is at most
  20 MB once decoded.
- `name` is the file name the other app sees, such as `story.png`. It has
  no `/`, no `\` and no `..`.
- `mime` is the file's type, such as `image/png`.
- A call that breaks a limit is an error on every platform.

### Setup (Rust)

```rust
app.handle().plugin(tauri_plugin_share_file::init())?;
```

Add `share-file:default` to a capability. It allows `share`.

### Use (TypeScript)

```ts
import { invoke } from "@tauri-apps/api/core";

const { outcome } = await invoke<{
  outcome: "shared" | "cancelled" | "unsupported";
}>("plugin:share-file|share", {
  data: base64, // no "data:image/png;base64," prefix
  name: "story.png",
  mime: "image/png",
  title: "Share your story", // optional; some Android versions do not show it
});
if (outcome === "unsupported") await navigator.share({ files: [file] });
```

## `tauri-plugin-home-icon`

Reads and changes the icon a phone shows for the app on its home screen. The
plugin speaks the system's own names: on iOS a name is one of the app's
alternate icons, and `null` is the primary icon. The app maps its own choices
onto those names.

Only iOS changes the icon for now. Everywhere else `supported` answers
`false`, `current` answers `null` and `set` fails. On Android a change needs
one `<activity-alias>` for each icon in the manifest. That manifest reaches
every user in the update, and some launchers then drop or move the
home-screen icon with no tap from the user. Android gets its own release
after checks on real launchers.

UIKit reads and changes the icon only on the main thread, so the Swift side
runs each call there. iOS shows its own alert after a change. The app needs no
words of its own for a success.

The system is the one record of the icon in use. Read `current` each time a
screen shows the choice: a restore to a new phone or a reinstall can change it.

### The icons in the Xcode project

Each alternate icon is an icon file or an app icon set in the app target.
Its name is the one the app passes to `set`, for example `AppIcon-dark`.
Then set these on the target:

```yaml
ASSETCATALOG_COMPILER_APPICON_NAME: AppIcon
ASSETCATALOG_COMPILER_ALTERNATE_APPICON_NAMES: AppIcon-dark AppIcon-paper
ASSETCATALOG_COMPILER_INCLUDE_ALL_APPICON_ASSETS: YES
```

Xcode then writes `CFBundleAlternateIcons` into the app's `Info.plist`. A
name that is not listed there fails `set`.

### Setup (Rust)

```rust
app.handle().plugin(tauri_plugin_home_icon::init())?;
```

Add `home-icon:default` to a capability.

### Use (TypeScript)

```ts
import { invoke } from "@tauri-apps/api/core";

if (await invoke<boolean>("plugin:home-icon|supported")) {
  const name = await invoke<string | null>("plugin:home-icon|current");
  await invoke("plugin:home-icon|set", { name: "AppIcon-dark" });
  await invoke("plugin:home-icon|set", { name: null }); // the primary icon
}
```

## `tauri-plugin-paste-button`

Lays the system paste button over an empty box the page draws, and sends the
page the text it pasted. The button is iOS's `UIPasteControl`. One tap pastes,
with no "Allow Paste?" alert.

A page in an iOS web view has two worse ways to paste.
`navigator.clipboard.readText()` makes the web view show its own "Paste"
bubble, so the player taps twice. A native read of the pasteboard shows the
"Allow Paste?" alert.

Only iOS 16 and later have the button. Everywhere else `supported` answers
`{ supported: false }`, and `place` and `hide` do nothing. Keep the page's own
way to paste for those.

### Commands

- `supported` answers `{ supported: boolean }`.
- `place` shows the button over the box, or moves it when it shows already.
  Send it again each time the box moves or changes size. All numbers are CSS
  pixels of the page:
  - `x`, `y`: the box's place in its scroll box's content.
  - `vx`, `vy`: the box's place on screen now.
  - `w`, `h`: the box's size. The button takes the whole box.
  - `scrollHeight`: the scroll box's content height.
  - `clipTop`, `clipBottom` (optional): the part of the scroll box that no bar
    covers. A bar the page pins inside the box, such as a top bar, lies
    outside it. The plugin cuts the button to it.
  - `tint`: the button's fill, as `#rrggbb` or `#rrggbbaa`.
  - `ink`: the icon and the word, in the same form.
  - `radius`: the corner radius.
  - `label`: `true` for the icon and the system's word, `false` for the icon
    alone. iOS writes the word in the phone's language.
- `hide` takes the button away.
- The `paste` event carries `{ text: string }`. The plugin reads the first
  item as text, or a link as its address. An empty or unreadable item sends
  `{ text: "" }`, so the app can say that there was nothing to paste.

iOS makes the button and decides its look inside the box. It greys the
button out while the clipboard holds no text and no link.

### Taps and scrolling

The button works the way `tauri-plugin-ads` places its native card:

- **Scroll.** The button rides inside the web view's scroll view for the
  page's scroll box, so it scrolls with the page and never lags. A box that
  does not overflow has no scroll view of its own. The button then sits over
  the page, cut to `clipTop` and `clipBottom`.
- **Taps.** The web view's own hit test never returns a view it did not
  make, so a tap would reach the page and never the button. A clear view over
  the web view hands a tap on the button's visible part to the button. It
  takes no other touch. The web view can also send that tap to the page, so
  the box must react to no tap.
- **Hide.** `hide` takes the button out of the scroll view, not only out of
  sight. A hidden view there kept sideways rows on the next screen from
  taking a swipe.
- **One button.** The plugin has one button. Show one box at a time.

### Setup (Rust)

```rust
app.handle().plugin(tauri_plugin_paste_button::init())?;
```

Add `paste-button:default` to a capability. It allows `supported`, `place`,
`hide` and the `paste` event.

### Use (TypeScript)

```ts
import { addPluginListener, invoke } from "@tauri-apps/api/core";

const { supported } = await invoke<{ supported: boolean }>("plugin:paste-button|supported");
if (supported) {
  const listener = await addPluginListener<{ text: string }>("paste-button", "paste", ({ text }) => {
    if (text === "") showNothingToPaste();
    else useCode(text);
  });
  const r = box.getBoundingClientRect();
  const s = scroller.getBoundingClientRect();
  await invoke("plugin:paste-button|place", {
    x: r.left - s.left, y: r.top - s.top + scroller.scrollTop, w: r.width, h: r.height,
    vx: r.left, vy: r.top, scrollHeight: scroller.scrollHeight,
    tint: "#1f6feb", ink: "#ffffff", radius: 16, label: true,
  });
  // when the box leaves the screen
  await invoke("plugin:paste-button|hide");
  await listener.unregister();
}
```

## `tauri-plugin-play-games`

The Play Games sign-in and one saved game on Android, so a game's save
follows the player's Google account to a reinstall and a new phone. Built on
Play Games Services v2 (`play-services-games-v2` 22.1.0). On iOS and a
desktop, `status` and `connect` answer `"none"`, `read` answers nothing and
`write` rejects.

Play Games starts only when the app asks for it. Started, it signs the player
in by itself as the app opens, and on a phone where the player never used
Play Games with this game, that shows Google's "Select a Play Games profile"
sheet and then "Sign-in is now automatic". So the plugin removes the
library's `PlayGamesInitProvider`, which starts it at every launch, and its
own provider starts it only after the app called `start { on: true }` at an
earlier launch. It cannot start later in a launch: a late start answers every
call with DEVELOPER_ERROR (10). After the first sign-in, no screen shows, also
after a reinstall. Saved games ask for no separate Drive consent.

| Command | Answers |
|---|---|
| `start { on }` | Nothing. Play Games starts at the next launch, or stops starting |
| `status` | `{ state }`: `"in"`, `"out"`, `"off"` (not started at this launch) or `"none"` (no Play services) |
| `connect` | Shows the sign-in, then `{ state }` as `status` |
| `read { name }` | `{ text, at, other, tag }`. `text` and `tag` are missing for a save never written. `other` is set when two phones wrote at once |
| `write { name, text, tag }` | `{ at, tag }`, or rejects with a message that starts with `conflict` |

Each save is written only over the copy the app read last, as CloudKit's
change tag does. Pass the `tag` of the last read or write of that name, or
leave it out when `read` found no save. `write` rejects with `conflict`, and
writes nothing, when the save's tag is no longer the one passed, or when no
tag is passed and the save already holds text. Read again, merge, and write
with the new tag.

The tag is the save's progress value, as a string. Each write sets it one
above the copy it replaces, so it changes on every write. The time a save was
written is no tag: two writes in one millisecond share it, and it comes from
the phone's clock. A save written before tags (0.1.0-alpha.2 and earlier) has
the tag `"0"`.

The tag is checked against the copy Play Games opens on this phone. Two phones
that write from the same tag before either syncs both succeed, and Play Games
reports them as a conflict at the next `read`.

A conflict is never settled by the plugin. `read` answers both copies, and
the next `write` of that name settles the conflict with the text the app
merged, whatever `tag` it passes. A `write` that meets a conflict it was not
told about rejects with `conflict`: read again, merge, and write.

### Setup

1. In Play Console, set up Play Games Services for the app, turn on Saved
   games, and add an Android credential for each signing key (Play app
   signing, upload, debug).
2. Put the Play Games project ID in the app's manifest, as a string resource:

```xml
<!-- res/values/strings.xml -->
<string name="game_services_project_id" translatable="false">123456789012</string>
<!-- AndroidManifest.xml, inside <application> -->
<meta-data
    android:name="com.google.android.gms.games.APP_ID"
    android:value="@string/game_services_project_id" />
```

3. Register the plugin and allow its commands:

```rust
#[cfg(target_os = "android")]
app.handle().plugin(tauri_plugin_play_games::init())?;
```

Add `play-games:default` to a capability for Android.

### Use (TypeScript)

```ts
import { invoke } from "@tauri-apps/api/core";

const { state } = await invoke<{ state: string }>("plugin:play-games|status");
const save = await invoke<{ text?: string; at?: number; other?: string; tag?: string }>("plugin:play-games|read", { name: "save" });
const { tag } = await invoke<{ at: number; tag: string }>("plugin:play-games|write", {
  name: "save",
  text: JSON.stringify(data),
  tag: save.tag ?? null,
});
```

## `tauri-plugin-keep`

Keeps a few small text values on an iPhone, an iPad or an Android phone after
the app is deleted,
marks a device so a reinstall reads the same mark, and asks App Attest or Play
Integrity whether the app runs as published on a real device.

The values: a reinstall on the same device reads them back. Each value is a Keychain
item, saved as "after first unlock, this device only" and never
synchronized: it stays on this device, out of iCloud and out of a backup
moved to another phone. Erasing the device removes it.

iOS keeps an app's Keychain items when the app is deleted, and apps have
relied on that for years. Apple does not document it, so read a missing value
as a fresh install, never as an error.

On Android each value is deflated and split over Block Store entries, with a
header that holds the chunk count and a CRC-32. Block Store keeps the values
across a reinstall only when the phone's Google backup is on (Settings >
Google > Backup). It holds 16 entries of at most 1024 bytes each, key
included, so a value that does not fit after compression is refused with an
error that starts with `too large`. A value cut off by a write the app
stopped reads as `null`. A phone without Play services, or with one too old
for Block Store, keeps nothing: `get` answers `null` and `set` and `remove`
do nothing.

Everywhere else, `get` answers `null` and `set` and `remove` do nothing.

A key is 1 to 64 letters, digits, `.`, `-` or `_`. A value is at most 64 KiB
of text. The Keychain is for small items.

### Setup (Rust)

```rust
app.handle().plugin(tauri_plugin_keep::init())?;
```

Add `keep:default` to a capability.

### Use (TypeScript)

```ts
import { invoke } from "@tauri-apps/api/core";

await invoke("plugin:keep|set", { key: "kept", value: JSON.stringify(state) });
const kept = await invoke<string | null>("plugin:keep|get", { key: "kept" });
await invoke("plugin:keep|remove", { key: "kept" });
```

### The device mark

`mark` answers 32 hex characters that stay the same for this app on this
device after an uninstall and a reinstall, or `null` when the device cannot
give one now. It is `sha256(salt + raw)`, cut to 32 characters. The raw value
never leaves the plugin:

| Platform | Raw value |
|---|---|
| iOS, iPadOS | 16 random bytes in a Keychain item of its own, made at the first call |
| macOS | 16 random bytes in the login Keychain, made at the first call |
| Android 8.0 and later | `ANDROID_ID`, which stays the same for one signing key on one device and user |
| Windows | Windows' id of the computer for apps of one publisher (`GetSystemIdForPublisher`) |
| Elsewhere | none: `null` |

`get` cannot read the iOS mark item. Two first calls at the same moment make
one item. Before the first unlock after a restart, the iOS Keychain is locked
and `mark` answers `null`: ask again later. Erasing the device, or a new
signing key on Android, gives a new mark.

### The device check

`device_check { challenge }` asks the platform whether this is the app as
published, on a real device. Both checks sign `sha256(challenge + ":" + mark)`.
The plugin reads the mark itself, the same one `mark` answers, so the page
cannot sign for another device. Pass only the server's challenge. A challenge
with a `:` in it is refused, so a caller that still adds the mark fails at
once. When the device gives no mark now, `device_check` throws.

A server checks the answer against `challenge + ":" + mark`, with the mark the
app sent it. Before 0.1.0-alpha.5 the page built that text, and a changed page
could sign any mark.

| Platform | Answer |
|---|---|
| iOS, iPadOS | `{ kind: "attest", keyId, attestation?, assertion }` from App Attest |
| Android | `{ kind: "integrity", token }` from a Play Integrity standard request |
| No such check | `{ kind: "unavailable" }` |

On iOS the first call makes an App Attest key, attests it and signs with it,
so the answer holds `attestation`. Later calls send only a new `assertion`
from the same key. If iOS drops the key, the next call makes a new one and
sends a new `attestation`. The app needs the
`com.apple.developer.devicecheck.appattest-environment` entitlement.

On Android, a phone without Google Play answers `unavailable`. Name the
Google Cloud project that is linked to the app in Play Console:

```rust
app.handle().plugin(
    tauri_plugin_keep::Builder::new()
        .mark_salt("my-app-mark:")
        .cloud_project_number(123_456_789_012)
        .build(),
)?;
```

`unavailable` means only that the platform has no such check: the Simulator,
a Mac, a phone without Google Play. Any failure that may pass on a later try,
such as no network, throws instead.

`device_check_token` answers a DeviceCheck token, base64, on iOS, for a
server that reads or sets the device's two DeviceCheck bits. `null` elsewhere.

### The install referrer

`install_referrer` answers the `ref` field of the Play install referrer, such
as `AB12CD34` for a Play link that ends in
`&referrer=ref%3DAB12CD34`. It reads Play once after an install. Later calls
answer `null`. A phone without Play answers `null` and reads again on the next
call. Elsewhere it answers `null`.

```ts
const mark = await invoke<string | null>("plugin:keep|mark");
const check = await invoke("plugin:keep|device_check", { challenge: serverChallenge });
const ref = await invoke<string | null>("plugin:keep|install_referrer");
```

### The cloud copy (iOS, macOS and Windows)

`cloud_get` and `cloud_set` keep one text a name in the private `CloudKit`
database of the app's first iCloud container, in an encrypted field. The copy
follows the player's Apple account to each iPhone, iPad and Mac, and never
reaches the app's own servers. The cloud is off until the app turns it on:

```rust
app.handle().plugin(tauri_plugin_keep::Builder::new().cloud(true).build())?;
```

Turn it on only in a build whose entitlements name a container
(`com.apple.developer.icloud-services` with `CloudKit`, and
`com.apple.developer.icloud-container-identifiers`). On an iOS device a cloud
command in a build without one ends the app. In the Simulator and on macOS the
plugin reads its own entitlements first, so an unsigned Simulator build or a
Developer ID copy answers as if the cloud were off.

| Command | Answer |
|---|---|
| `cloud_status` | `{ account }`: `in`, `wait` (signed in, but the store cannot answer now), `out` (no account) or `none` (no cloud) |
| `cloud_get { name }` | `{ value, tag }`. Both are `null` when nothing is kept under `name`. |
| `cloud_set { name, value, tag }` | `{ tag }` |

Each record is saved only over the copy the app read last. Pass the `tag` of
the last read or write, or `null` when the app found no record. When the
server holds a newer copy, `cloud_set` fails with `conflict`: read again,
merge, and write with the new tag.

A cloud command fails with a message that starts with `conflict`,
`too large`, `full` (the account's storage is full), `offline` or `out`, or
with `cloud: ` and Apple's text. A name is 1 to 128 letters, digits, `.`, `-`
or `_`, and does not start with `_`. A value is at most 900 KiB. A name of
`players` is saved as record type `Players`, and every other name as `Kept`.

The event `cloudChange` (`{ reason: "account" }`) comes when the device's
iCloud account changes. Listen with `addPluginListener("keep", "cloudChange", …)`.

On Windows the copy is a file in the app's own folder of the player's OneDrive.
The Windows side type-checks on a Mac and has not run yet. It needs an app
registration with Microsoft Entra that takes personal accounts and names the
redirect address `ms-appx-web://microsoft.aad.brokerplugin/<client id>`:

```rust
tauri_plugin_keep::Builder::new().cloud(true).cloud_client_id("<client id>")
```

The player gives the app its folder once, on the screen that `cloud_connect`
opens. Until then `cloud_status` answers `out`. The commands and errors are the
same as above. The player can open the folder, so the text is scrambled with the
mark's salt, and a file that the app did not write reads as a tag with no value.
That stops a text editor, not a person who takes the app apart. No `cloudChange`
comes on Windows. `cloud_connect` answers as `cloud_status` everywhere else.

Before a release, deploy the schema to production in CloudKit Console. The
field is `text`, an encrypted string, on both record types.

Everywhere else, and wherever the cloud is off, `cloud_status` answers
`none`, `cloud_get` answers two `null`s and `cloud_set` keeps nothing.

## `tauri-plugin-vault`

Keeps a small text value that an edit made outside the app cannot change
without failing a check. A signing key on the device signs each value. The
signing key never leaves the device. A read answers the value and a state that
says whether the signature matches.

The vault stops a person who edits the stored value, for example on a rooted
or jailbroken phone. The edit fails the check.

The vault does not stop these:

- A person who runs code inside the app, for example with a run-time hook.
  That code asks the plugin to write.
- A person with root on Android who deletes the signing key and then edits the
  value. The next `read` answers `restored` and signs the edit.
- A person who deletes the stored value. The next `read` answers `empty`.
- A person who restores an older copy of a value. The copy still verifies,
  because the vault keeps no counter.

### Commands

- `read { key }` answers `{ value, state }`. `value` is a string or `null`.
- `write { key, value }` answers `{ state }`.

`key` is the key name of a value. The vault has one signing key for the whole
app. `state` is one of five words:

- `empty`: nothing is stored under the key name.
- `verified`: the signature matches a signing key that the device made.
- `restored`: a value is stored and its signing key is gone, as after a
  reinstall that restored the file. The plugin makes a new signing key, signs
  the value again and returns it. A rooted person can also force this state.
- `tampered`: a value is stored and the plugin cannot verify it. `value` is the
  stored text, or `null` when the plugin cannot read any text.
- `unsigned`: the device cannot make a signing key. The value is stored with no
  signature.

A value stored as `unsigned` reads as `restored` once the device can make a
signing key. The plugin signs the value then. When a `write` under another key
name made the signing key first, the value reads `tampered`.

A value that the plugin reaches but cannot verify is `tampered`, never an
error. A person with root then cannot break the stored value to make the app
switch to a weaker store.

An error means the plugin could not run the command. A Keychain or Keystore
call failed, a file write failed on Android, or the platform has no vault. A
key name or a value that breaks the limits below is also an error.

### The signing key

The signing key signs with ECDSA on P-256 and SHA-256. The plugin makes it at
the first `write`. After a signing key loss, it makes a new one at the next
`write`, or at a `read` that finds a value whose signing key is gone. It tries
these steps in order:

1. iOS, and a Mac with Apple silicon or a T2 chip: a signing key in the
   Secure Enclave. Android 9 and later: one in StrongBox.
2. Android: a signing key in the trusted execution environment, or the
   software Keystore on a phone without one. The system picks between the two.
3. iOS or a Mac without a Secure Enclave, such as the Simulator or an older
   Intel Mac: a software signing key kept as a Keychain item for this device
   only.
4. No signing key can be made: the value is stored with no signature and the
   state is `unsigned`.

No step stops the app. The worst case is `unsigned`. The signing key needs no
screen unlock, so a change of passcode does not lose it.

A signing key that exists but cannot be used counts as gone. The plugin
deletes it, and the next `read` answers `restored`. A Keychain or Keystore
that cannot open is still an error.

A signing key can also load and then refuse to sign, as a StrongBox key does
on some phones. Every later `write` would fail, and the value signed before
would read `verified` for ever. So a `write` whose signing fails tries the
signing key once more. When it still refuses, the plugin makes a successor
and signs with it: on Android outside StrongBox, on iOS and the Mac
in the Secure Enclave again, or else as a software key. The plugin keeps the
successor only when it signs. The older signing key stays, and still verifies
every value it signed, so no value turns `tampered`. On Android an older key
verifies from a copy of its public half, outside the Keystore. A device keeps
at most four signing keys. After that, or when no new key signs, the `write` is an
error as before. Only a failed signing makes a successor. A stored value that
fails its check never does. Windows makes no successor: it deletes a chip's
key that does not sign at the next start, and the value then reads `restored`.

The signature covers the key name and the value. A signature cannot move from
one key name to another.

### Where a value lives

- **iOS:** one Keychain item for each key name. The item is "after first
  unlock, this device only" and never synchronized. iOS keeps Keychain items
  after the app is deleted. Apple does not document this, so read a missing
  value as a fresh install.
- **macOS:** the same Keychain items as on iOS, in the data protection
  keychain, the iPhone's kind. Only this app reaches them. Keychain Access
  shows password items there, so a person can see or change a value. A
  changed value then reads `tampered`. Keychain Access never shows the
  signing key.
- **Android:** one file for each key name, `vault/<key name>.json` in the app's
  private files folder. Auto Backup includes the file, unless the app's backup
  rules exclude it. Auto Backup never includes a Keystore signing key. A
  restored file therefore arrives without its signing key. The first read
  after a restore answers `restored` and signs the value again.
- **Windows:** one file for each key name, `vault-<key name>.sav`, in the app's
  folder in the person's Saved Games. The Store removes a packaged app's own
  data with the app, and leaves this folder. A person can open it, and a changed
  file reads `tampered`. Name the folder with `Builder::folder`. A change of the
  name after a release leaves every value behind. The signing key lives in the
  computer's security chip, or in Windows' own key store without one. A person
  who deletes the signing key and edits the file gets `restored`.

### Limits

- One signing key serves the whole app, and every key name shares it. After a
  signing key loss, the first key name read answers `restored` and signs only
  that value. Every other key name reads `tampered`. Keep one key name for each
  app, or expect `tampered` for the other key names.
- A read that finds a value whose signing key is gone makes a new signing key.
  When no signing key of the device signs, or the save that follows fails,
  that read is an error. The next read answers `tampered`.
- A `write` that fails after it makes the first signing key is also an error.
  The signing key stays.
- A value is at most 64 KiB of UTF-8 text.
- A key name is 1 to 64 ASCII letters, digits, `.`, `-` or `_`.
- The plugin works on iOS 14 or later, on Android 8 (API 26) or later, and
  on macOS 10.15 or later. The Windows side type-checks on a Mac and has not
  run yet. On Linux both commands answer an error.
- On the Mac the app needs an App ID entitlement
  (`com.apple.application-identifier`), as a Mac App Store build has. Without
  it, as in a dev build or a Developer ID download, a `read` finds nothing and
  a `write` fails with -34018. A Mac build compiles the Swift code, so it needs
  Xcode or its command line tools.

### Setup (Rust)

```toml
tauri-plugin-vault = "=0.1.0-alpha.5"
```

```rust
app.handle().plugin(tauri_plugin_vault::init())?;
```

Add `vault:default` to a capability. It allows `read` and `write`.

### Use (TypeScript)

```ts
import { invoke } from "@tauri-apps/api/core";

type State = "empty" | "verified" | "restored" | "tampered" | "unsigned";

const { state } = await invoke<{ state: State }>("plugin:vault|write", {
  key: "record",
  value: JSON.stringify(record),
});
const { value, state: checked } = await invoke<{
  value: string | null;
  state: State;
}>("plugin:vault|read", { key: "record" });
```

## `tauri-plugin-purchase`

Buys and restores one-time purchases, and sells consumables, through the device's own store:
StoreKit 2 on iOS 15 and later and on macOS 12 and later, the Play Billing
Library 9 on Android, and the Microsoft Store on Windows. On Linux every
command answers an error, and the TypeScript side reads that as a store it cannot ask.

iOS and macOS run the same StoreKit code (`ios/Sources/Store.swift`). On the
Mac, `build.rs` compiles it with `swiftc` for each architecture, so a
universal app links both halves. A Mac build needs Xcode or its command line
tools.

The plugin never decides that a player owns something. It hands the app a
**proof**, and a server checks that proof with the store:

| Store | Proof | The server asks |
|---|---|---|
| App Store, Mac App Store | The transaction Apple signed (its JWS) | App Store Server API, Get Transaction Info, for the transaction id in the JWS |
| Google Play | The purchase token | Play Developer API, `purchases.products.get`, for the token |

A proof can be copied, so a server that only reads it proves nothing. Ask the
store each time.

### Windows

The Windows side type-checks on a Mac and has not run against the Store yet.

The Microsoft Store answers only an app that was installed from it. It tells
the app less than the other stores do, so call the plugin by name there:

- A non-consumable's `proof` is the Store's product id. It proves nothing to a
  server. The Store keeps the licence on the computer, and `owned` reads it with
  no network.
- `buy` of a consumable answers `{ state: "bought" }`, with no `tx`.
  `unfinished` answers an error, and nothing arrives as `arrived`.
- `keys { tickets: { collections, purchase } }` answers
  `{ collections, purchase }`: the player's Store ID keys. The app's server gets
  the two tickets from Microsoft Entra, and asks the Store with the keys which
  orders are open or refunded.
- `finish { id, tx }` needs the product's id too. `tx` is the order's id from
  the server. A second call for one order takes nothing more.

Give each consumable the type "developer-managed" in Partner Center, and each
product the id that the other stores use.

### What the plugin does on its own

- **iOS and macOS** finish each verified non-consumable transaction. It also listens
  for transactions that complete outside the purchase sheet, such as one a
  parent approves later, and finishes those.
- **Android** acknowledges each non-consumable purchase it sees, from the
  purchase sheet, from `owned` and from `restore`. Play refunds a purchase
  with no acknowledgement after three days.
- A **consumable** is never finished by the plugin. It stays open until the
  app calls `finish`, so the app can claim it first (see below).
- Neither side treats a refunded or revoked purchase as owned.
- Neither side answers an error as "owns nothing". `owned` and `restore`
  answer null when the store cannot be asked.

Register the plugin at launch, so both happen even when the app never opens
its store screen.

### Setup (Rust)

```rust
#[cfg(any(mobile, target_os = "macos"))]
app.handle().plugin(tauri_plugin_purchase::init())?;
```

Add `purchase:default` to a capability for the phones and the Mac.

On the Mac:

- Set `bundle.macOS.minimumSystemVersion` to `"12.0"` or later. StoreKit 2
  starts at macOS 12. Below that, the app links a Swift runtime it does not
  ship, and does not start.
- Only a copy from the Mac App Store, or from TestFlight, can buy. A copy
  signed with Developer ID and handed out as a download has no App Store
  account behind it. Do not offer purchases in that copy.
- A Mac app with the iOS app's bundle id shares its products in App Store
  Connect (universal purchase), so `owned` and `restore` see what the player
  bought on an iPhone. Make each product a
non-consumable or consumable (App Store) or a one-time product (Google Play)
with the same id in both stores.

### Use (TypeScript)

```ts
import { buy, owned, products, restore } from "tauri-plugin-purchase-api";

const [pro] = await products(["app.pro"]);  // { id, price: "49.000 ₫" }
const out = await buy("app.pro");           // { state: "bought", proof } | { state: "cancelled" | "pending" | "failed" }
const held = await owned(["app.pro"]);      // [{ id, proof }], or null when the store cannot be asked
const back = await restore(["app.pro"]);    // the same, after the store syncs
```

None of these ever rejects. When `owned` or `restore` answers null, keep
the last answer: reading null as "owns nothing" locks what a player paid for
each time the store has a bad moment. Call `restore` only from a button: on
iOS it can ask the player to sign in.

### The receipt of the app download

```ts
import { appReceipt } from "tauri-plugin-purchase-api";

const jws = await appReceipt(); // the signed receipt, or null
```

`appReceipt` answers the signed receipt that the App Store made when the
player got the app (StoreKit 2's `AppTransaction`), as a JWS string. An app
sends it to its own server, which tells a copy from the App Store from any
other.

- It works on iOS 16 and later and on macOS 13 and later. On Android,
  Windows, Linux, outside Tauri and on older systems it answers null.
- It answers null after any error, and in a build that Apple did not sign,
  such as one from `tauri dev`. It never rejects.
- It never asks the player to sign in. It reads the receipt that the device
  already holds and does not ask the App Store for a new one.
- The plugin does not check the signature. The server must check it against
  Apple's certificate chain, and check the bundle id inside. A server that
  only reads the JWS proves nothing.

### Consumables

A consumable, such as a pack of stars, can be bought again and again. The
plugin leaves it open until the app has put it in its wallet:

```ts
import { buy, finish, onArrived, unfinished } from "tauri-plugin-purchase-api";

const out = await buy("app.stars300", { consumable: true });
// { state: "bought", proof, tx } | { state: "cancelled" | "pending" | "failed" }
// tx: the transaction id on iOS, the purchase token on Android
if (out.state === "bought") {
  await claim(out.proof);   // the app's own step: a server checks the proof and credits the wallet
  await finish(out.tx);     // true when the store took it
}

const open = await unfinished(["app.stars300"]); // [{ id, tx }], or null when the store cannot be asked
const stop = await onArrived(({ id, tx }) => { /* claim, then finish */ });
```

- `finish` is `transaction.finish()` on iOS and macOS and `consumeAsync` on
  Android.
  Finishing a purchase that is already finished answers true.
- Call `unfinished` at launch, and claim and finish each item. A purchase
  that was bought and never finished, because the app closed or the claim
  failed, shows up there until `finish` takes it. Claim by `tx`, so a second
  claim of the same item adds nothing.
- `onArrived` fires for a consumable that completes later than its `buy`: a
  pending Android payment that went through, or an Apple purchase the app
  closed on. A pending Android purchase is never reported as bought or open.
- Add `purchase:default` for the events too: it includes the listener
  permissions.

Ask `owned` again each time the app comes back to the screen. A payment a
parent approves and a refund both land while the app is away.

### Testing

- **iOS:** a StoreKit configuration file in Xcode runs purchases in the
  Simulator with no App Store Connect product. To test a consumable, add one
  to the file, buy it, kill the app before `finish`, relaunch and see it in
  `unfinished`, then `finish` it and see it gone. TestFlight builds buy in the
  sandbox, so the server must ask the sandbox when production answers 404.
- **macOS:** buy in a Mac App Store build on TestFlight, with a sandbox
  account. A build from `tauri dev` is not signed for the App Store and may
  find no products.
- **Android:** purchases work only in an app installed from Google Play, for
  example from an internal test track, with a license tester account.

## `tauri-plugin-revenuecat-native`

Runs the RevenueCat SDK: subscriptions, one-time purchases, restore, customer accounts, offers, virtual currencies, hosted paywalls, Customer Center and attribution. It uses the shared layer under RevenueCat's own hybrid SDKs (`purchases-hybrid-common` 22.3.0). The method names, arguments and results are the same as in RevenueCat's Capacitor SDK, so RevenueCat's documentation applies. RevenueCat does not make or support this plugin.

| | iOS 15 | Android 7 | macOS 12 | Web |
|---|---|---|---|---|
| Offerings, package purchases, customer, log in and out | yes | yes | yes | yes |
| Restore, products by id, attribution ids | yes | yes | yes | no |
| Virtual currencies | yes | yes | yes | read only |
| Hosted paywalls | yes | yes | no | yes |
| Customer Center, checkpoints | yes | yes | no | no |
| Promotional and win-back offers | yes | no | yes | no |
| Refund requests, offer code sheet | yes | no | no | no |
| Google Play base plans and offers | no | yes | no | no |

A method that the platform does not have rejects with the code `UNSUPPORTED_PLATFORM`. On the Mac, draw a paywall from `getOfferings`. Tauri on Windows and Linux uses the web side.

### Setup (Rust)

```toml
[target.'cfg(any(target_os = "ios", target_os = "android", target_os = "macos"))'.dependencies]
tauri-plugin-revenuecat-native = "0.1.0-alpha.1"
```

```rust
#[cfg(any(mobile, target_os = "macos"))]
app.handle().plugin(tauri_plugin_revenuecat_native::init())?;
```

Add `revenuecat-native:default` to a capability for the phones and the Mac.

- **iOS:** set `bundle.iOS.minimumSystemVersion` to `"15.0"` or later. With Xcode 27, use a Tauri version that supports scenes (tested with 2.13.1), or iOS 27 stops the app at launch. Turn on the In-App Purchase capability in Xcode. The build script copies RevenueCat's two resource bundles into the app. A paywall answers `MISSING_RESOURCES` when they are not there.
- **Android:** set `minSdk` to 24 or later. Set the main activity's `launchMode` to `singleTop` or `standard` in `AndroidManifest.xml`. Tauri's template sets `singleTask`, and RevenueCat warns that `singleTask` can cancel a purchase when the customer leaves the app to approve it.
- **macOS:** set `bundle.macOS.minimumSystemVersion` to `"12.0"` or later. Only a copy from the Mac App Store or TestFlight can buy.
- **Web:** use a Web Billing key. The content security policy must allow RevenueCat's hosts and those of its payment provider.

The first iOS or macOS build downloads RevenueCat's Swift packages, so it needs a network. It takes some minutes.

### Use (TypeScript)

```ts
import { platform, Purchases, RevenueCatUI } from "tauri-plugin-revenuecat-native-api";

// Public keys from the RevenueCat dashboard, one for each store.
const KEYS = { ios: "appl_…", macos: "appl_…", android: "goog_…", web: "rcb_…" };
await Purchases.configure({ apiKey: KEYS[platform()], appUserID: userId });

const stop = await Purchases.addCustomerInfoUpdateListener((customer) => {
  setPro("pro" in customer.entitlements.active);
});

const { current } = await Purchases.getOfferings();
try {
  await Purchases.purchasePackage({ aPackage: current!.availablePackages[0]! });
} catch (error) {
  if (!(error as PurchasesError).userCancelled) throw error;
}

await Purchases.restorePurchases(); // only from a button
```

- Call `configure` once, at launch. Any other call before it rejects with `NOT_CONFIGURED`.
- The customer listener hears the last known customer at once, then each change. A listener ends when its page reloads.
- A rejection is an `Error` with RevenueCat's own `code`, `readableErrorCode` and `userCancelled`.
- An app that lets a server decide what a customer owns reads RevenueCat's REST API or webhooks there. An answer in the app is not proof.

### Paywalls and Customer Center

```ts
const { result } = await RevenueCatUI.presentPaywallIfNeeded({
  requiredEntitlementIdentifier: "pro",
  displayCloseButton: true,
  listener: { onPurchaseCompleted: ({ customerInfo }) => save(customerInfo) },
}); // "PURCHASED" | "RESTORED" | "CANCELLED" | "NOT_PRESENTED" | "ERROR"

await RevenueCatUI.presentCustomerCenter();
```

`onPurchaseInitiated` and `purchaseLogic` make the paywall wait for the page. When the page reloads before it answers, the plugin stops that purchase. When no page listens, the plugin lets the purchase go on.

### Differences from the Capacitor SDK

- A listener method answers a function that stops the listener.
- `presentPaywall` takes `fullScreen: true` in place of `presentationConfiguration`.
- `syncPurchases` answers `{ customerInfo }`.
- The plugin adds promoted App Store purchases (`addPromotedPurchaseListener`), identity log-in, ad events and rewards, `spendVirtualCurrencies` and `showManageSubscriptions`.

### Testing

- RevenueCat's Test Store key (`test_…`) buys without a store account on every platform. Do not ship it: the SDK stops a release build that has it.
- **iOS and macOS:** a StoreKit configuration file in Xcode, or a sandbox account on TestFlight.
- **Android:** an app installed from a Google Play test track, with a license tester account.

## `tauri-plugin-sign-in`

Signs a player in with Google or Apple through the phone's own sheet, and
answers the provider's id token. A server checks the token, for example
Better Auth's `POST /api/auth/sign-in/social` with `idToken`. The plugin
checks no signature and keeps no session.

| Platform | Google | Apple |
|---|---|---|
| iOS | `ASWebAuthenticationSession` with PKCE | `ASAuthorizationController` |
| Android | Credential Manager | none |
| Desktop and web | none | none |

### Commands

- `available` answers `{ google, apple }`: which sheets this platform has.
- `google { clientId, iosClientId?, nonce?, silent? }` answers
  `{ idToken, nonce? }`.
- `apple { nonce }` answers `{ idToken, authorizationCode }`. It works on iOS
  only.

`google` and `apple` reject with `{ code, message }`. `code` is one of four
words:

- `cancelled`: the player closed the sheet.
- `unavailable`: the platform has no sheet for this provider, or Credential
  Manager finds no provider on the Android phone.
- `no-account`: a silent sign-in found no account that chose this app before.
  On Android, an interactive sign-in also answers `no-account` when the phone
  has no Google account.
- `failed`: anything else. `message` says what failed.

### Google

`clientId` is the web client id, the one the server knows. The plugin asks
Google for the web client id as the token's `aud` on both platforms. iOS also
needs `iosClientId`, the iOS client id of the same Google Cloud project. No
live Google client tested the iOS `aud` yet, so let the server also accept
the iOS client id.

`nonce` goes into the token as it is. The answer's `nonce` is the nonce the
token carries. Send the server the answer's `nonce`, not your own: a silent
sign-in on iOS refreshes a token, and a refreshed token carries no nonce. A
server that compares nonces, such as Better Auth, refuses that token when the
request still has a nonce. The plugin refuses a token that carries a nonce
other than the one it asked for.

`silent: true` shows no sheet:

- **iOS** trades the refresh token from the last interactive sign-in for a
  new id token. The plugin keeps that refresh token in the Keychain, "after
  first unlock, this device only". With no refresh token, or one Google
  refused, `google` answers `no-account`.
- **Android** asks Credential Manager for accounts that chose this app
  before, with auto-select. One such account signs in with no tap. Two or more
  show a chooser. None answers `no-account`.

**Why iOS does not use the GoogleSignIn SDK.** The SDK runs the same
`ASWebAuthenticationSession` sign-in with PKCE. It also brings AppAuth,
GTMAppAuth, GTMSessionFetcher, AppCheckCore and GoogleUtilities. The Firebase
and ads packages pin their own GoogleUtilities, and two pins can conflict. The
SDK also needs the reversed client id as a URL scheme in `Info.plist`, and its
resource bundle never reaches the app through Tauri's static Swift library.
The plugin sends what the SDK sends: `audience` set to the web client id on
the authorization and token requests, so the token's `aud` is the web client.
The scope is `openid email`.

### Apple

`nonce` is the raw nonce. The plugin sends Apple its SHA-256 as lowercase hex,
so the token carries the hash. Better Auth accepts the raw nonce or its
SHA-256 hex. The plugin asks for the email scope only, never the name.

`authorizationCode` is Apple's one-time code. A server swaps it for the
refresh token it must revoke when the account is deleted.

Apple has no silent sign-in: the sheet always shows. An iPhone with no Apple
Account answers `failed` with Apple's code 1000, the same code as a build
without the capability.

### What the app adds

- **Google Cloud:** a web client, an iOS client with the app's bundle id, and
  an Android client with the app's package name and each signing SHA-1 (debug,
  upload and Play's app signing key). The server accepts the web and iOS
  client ids. Android tokens carry the web client id.
- **Apple:** the Sign in with Apple capability on the App ID, and this key in
  the iOS app's `.entitlements` file:

  ```xml
  <key>com.apple.developer.applesignin</key>
  <array>
    <string>Default</string>
  </array>
  ```

- **`Info.plist`:** nothing. `ASWebAuthenticationSession` catches the reversed
  iOS client id scheme without a `CFBundleURLTypes` entry.
- **`AndroidManifest.xml`:** nothing. The plugin needs no permission.
- **Android build:** `minSdk` 26.

### Setup (Rust)

```toml
tauri-plugin-sign-in = "=0.1.0-alpha.2"
```

```rust
app.handle().plugin(tauri_plugin_sign_in::init())?;
```

Add `sign-in:default` to a capability. It allows `available`, `google` and
`apple`.

### Use (TypeScript)

```ts
import { apple, available, google } from "tauri-plugin-sign-in-api";

const sheets = await available(); // { google: true, apple: true } on iOS
const g = await google({ clientId: WEB_ID, iosClientId: IOS_ID, nonce });
// { idToken, nonce? }: send idToken and g.nonce to the server
const a = await apple({ nonce }); // { idToken, authorizationCode }
```

`available` never rejects. Outside Tauri it answers no sheets, and `google`
and `apple` reject with `unavailable`.

### Testing

Make a Tauri app that registers the plugin, with `sign-in:default` and a page
that calls the three commands. Then:

1. **iOS Simulator:** add the entitlement above and run the app. `available`
   answers both. `google({ silent: true })` answers `no-account`. `google()`
   shows "wants to use accounts.google.com to sign in", then Google's page.
   Cancel answers `cancelled`. `apple()` shows Apple's sheet, or asks for an
   Apple Account when the Simulator has none.
2. **Android emulator:** use a Google APIs image with a Google account signed
   in, and an Android client for the debug key's SHA-1. `available` answers
   Google only. `apple()` answers `unavailable`.

A real token needs the Google Cloud clients and the Apple capability above.
With made-up client ids, Google's page answers `invalid_client`, and an
emulator with no Google account answers `no-account`.

### Limits

- The plugin has no sign-out. On iOS the refresh token stays in the Keychain
  until Google refuses it. On Android, auto-select stays on until the app
  calls Credential Manager's `clearCredentialState`.
- The Android side uses Credential Manager 1.5.0 and googleid 1.1.1. Later
  versions carry Kotlin metadata that Tauri's Kotlin 1.9 template cannot read.
- The plugin works on iOS 15 or later and on Android 8 (API 26) or later.

## `tauri-plugin-ads`

Shows Google Mobile Ads on iOS and Android: a native ad drawn as a card over
an empty box the page draws, and rewarded ads. On a desktop every command
answers its failure value, and nothing shows.

- **Native ad.** The page draws the box, in its own colours, and sends its
  place, size and colours with `show_native`. The plugin draws the ad's
  parts on a clear view over the box. On iOS the card rides inside the page's
  own scroll view, so it scrolls with the page. Google requires a media view
  of at least 120 x 120 points, so give the box at least that height plus
  padding.
  - **Clip.** Send `clipTop` and `clipBottom`: the part of the scroll box
    that no bar covers. A bar the page pins inside the box, such as a top
    bar, lies outside it. Both phones cut the card to it.
  - **Taps.** A tap on the card opens the ad. On iOS WebKit also sends the
    tap to the page under the card, so the box must react to no tap.
  - **New ads.** A failed load tries again after 30 s, 2 min, then every
    10 min, while the app still shows the card. A show after a hide gets a
    new ad when the current one recorded an impression 60 s ago or more, or
    loaded over an hour ago. A new `unitId` loads from the new unit.
  - **One card.** The plugin has one card. Show one slot at a time.
- **Rewarded ad.** `load_rewarded` gets one ad ready. `show_rewarded` answers
  `"earned"`, `"closed"` or `"failed"`. An ad loaded over an hour ago is
  dropped and loaded again.
- **Consent.** `consent` runs Google's User Messaging Platform, which shows
  its form only where the law asks for it. Call it before the first ad. It
  starts the SDK once ads may load. When the request fails, for example
  offline, a consent from an earlier session still counts.
- **Privacy options.** When `privacy_options` answers `"required"`, the app
  must offer a way to `show_privacy_options`, for example a settings row.
- **Revenue.** `onPaid` reports what Google says each ad earned. Counting it
  is part of what the app collects, so say so in the privacy policy.
- **Sound.** `set_muted` mutes every ad, for an app whose own sound is off.
- **Children.** `init` takes child-directed treatment and the highest content
  rating. The Android manifest removes the advertising id permission, as
  Google Play asks of an app for children.
- **No `-ObjC`.** The crate links Google's prebuilt frameworks itself and
  loads their objects through one symbol each, as `tauri-plugin-firebase`
  does. An app must not set `-ObjC`.

No command ever rejects.

### Setup (Rust)

```rust
.plugin(tauri_plugin_ads::init())
```

Add `ads:default` to a capability. The app adds its AdMob app id:
`GADApplicationIdentifier` in its iOS `Info.plist`, and the
`com.google.android.gms.ads.APPLICATION_ID` meta-data in its Android manifest.

### Use (TypeScript)

```ts
import {
  consent, init, loadRewarded, onNative, onPaid, privacyOptions, setMuted, showNative, showRewarded,
} from "tauri-plugin-ads-api";

await init({ childDirected: true, maxRating: "G" });
await consent();
const offerPrivacy = (await privacyOptions()) === "required"; // then a row calls showPrivacyOptions()
await setMuted(!soundOn);
await onPaid((p) => console.log(p)); // { format, micros, currency, precision }
const stop = await onNative((e) => console.log(e)); // native_loaded, native_failed, native_shown, native_tapped
await showNative(slot);
if ((await loadRewarded(unitId)) === "ready") await showRewarded();
```

## `tauri-plugin-firebase`

Reads Firebase Remote Config, logs Firebase Analytics events, sends
Crashlytics crash reports, and gets Firebase Cloud Messaging tokens and silent
pushes, so an app can change values, turn features on and off, run A/B tests
without a release, see why it crashed, and hear from its server.
iOS and Android use Firebase's native SDKs. The web and a Tauri desktop app use
the Firebase web SDK through the TypeScript package.

### Defaults first

The app passes a default for each key. The Rust side keeps them, so a phone
without its Firebase file, a desktop, and a failed fetch all answer with the
defaults. No command returns an error: a failure reads as `"failed"`, `false`
or the defaults.

Firebase gives every value as text. A default `true` reads `"true"`, `15`
reads `"15"`, and an object reads as its JSON text. The app parses each key
by its own type.

### Fetch, then activate

`fetch` gets new values and keeps them aside. The values change only when the
app calls `activate`. The app picks the moment a change shows, for example
never in the middle of a game. A `fetch` inside the minimum interval (15
minutes unless the app sets another) answers from Firebase's cache.

### Custom signals

`setCustomSignals(signals)` sets the values that Remote Config conditions read
as `app.customSignal`. A number sets a signal, and `null` unsets it. A
condition sees the signals at the next fetch, so set them before `fetch`.

```ts
import { fetch, setCustomSignals } from "tauri-plugin-firebase-api";

await setCustomSignals({ split_new_list: 0.274, split_old_test: null });
await fetch();
```

- Firebase keeps up to 100 signals on each install, with names up to 250
  characters. A set that breaks a limit is refused whole.
- The plugin sends numbers only: Firebase compares them with `<`, `<=`, `==`,
  `!=`, `>=` and `>`.
- It never rejects. A desktop app without the web config, and a phone without
  its Firebase file, do nothing.

### Live updates

`listen(on)` hears each publish while the app is open, and calls `on` with
the changed keys. Firebase has already fetched the new values, so they wait
for `activate` like the values of a `fetch`. It resolves to the function that
stops listening.

```ts
import { activate, listen } from "tauri-plugin-firebase-api";

const stop = await listen((keys) => {
  // The values are fetched. Activate them when the screen can change.
  void activate();
});
// later: stop();
```

- iOS and Android use the SDK's config update listener, and the web and the
  Mac use the web SDK's `onConfigUpdate`.
- A phone holds one native listener for every `listen` call. The last stop
  ends it.
- A publish costs one fetch for each listening copy of the app. A copy that
  starts listening before its next scheduled fetch also fetches once, because
  it sees the newer template when it connects. Firebase counts each fetch.
  Holding the connection is free.
- The project needs the Firebase Remote Config Realtime API on, and no API key
  restriction that blocks it. Without it, `on` is never called. `listen` never
  rejects, so check a publish on a real phone.
- An app with no Firebase file hears nothing, and its stop does nothing.

### Analytics starts off

The plugin never turns Analytics on by itself. Turn collection off in each
app's native config, so nothing is sent before the app reads the player's
choice:

- iOS `Info.plist`: `FIREBASE_ANALYTICS_COLLECTION_ENABLED` and
  `GOOGLE_ANALYTICS_DEFAULT_ALLOW_AD_PERSONALIZATION_SIGNALS`, both `false`.
- Android: the library's manifest already sets
  `firebase_analytics_collection_enabled`,
  `google_analytics_adid_collection_enabled` and
  `google_analytics_default_allow_ad_personalization_signals` to `false`. An
  app overrides one with `tools:replace="android:value"`.

Then call `setCollection(true)` when the player allows it. On the web,
Analytics starts with automatic page views off, because a page view carries
the page's address and the full referring address. Turn off enhanced
measurement in the web stream's settings too. Both native SDKs
keep that choice across launches, so call `setCollection` on every launch with
the player's current answer.

### No advertising id

iOS links `FirebaseAnalyticsCore`, which has no advertising id support. The
Android library removes `AD_ID`, `ACCESS_ADSERVICES_ATTRIBUTION` and
`ACCESS_ADSERVICES_AD_ID` from the merged manifest. Google Play forbids the
advertising id in an app whose audience includes children.

### Crash reports

Crashlytics runs on iOS and Android only. On the web, on a desktop, and on a
phone without its Firebase file, each crash call does nothing and returns no
error.

The web view has four commands. Each needs `firebase:default` in the window's
capability.

- `setCrashCollection(enabled)` turns report collection on or off.
- `setCrashKeys(keys)` sets text keys that go with every later report.
- `crashLog(line)` adds a line to the log that goes with the next report.
- `recordError(name, message, stack)` reports an error that did not stop the
  app. The package reads a JavaScript stack of V8 or WebKit style into frames.

Rust code uses `CrashExt`. This is the way to report a Rust panic, because a
panic hook has no web view.

```rust
use tauri_plugin_firebase::{CrashExt, Frame};

let crash = app.handle().crash();
crash.log("panic in the render loop");
crash.record("PanicError", "index out of bounds", &[Frame {
    symbol: "render".into(),
    file: "board.rs".into(),
    line: 42,
}]);
```

Both Rust methods block until the native side answers. Keep these points in
mind:

- Collection is on when the app starts. To keep development builds out of the
  console, call `setCrashCollection(false)` in them.
- Crashlytics writes logs, records and keys a moment later, on its own queue.
  A call made just before the process stops can be lost, on iOS and on
  Android. The crash and its stack still arrive.
- On Android, Tauri runs every native call on the UI thread. A blocking
  `Crash::log` or `Crash::record` called from that thread never returns. Never
  call the Rust API from the Android UI thread. From a panic hook, call it
  from a new thread.

#### What the app adds for readable frames

Without these steps, a crash still arrives but its frames show addresses and
obfuscated names.

- iOS: upload the app's dSYM files with Crashlytics' `upload-symbols` tool
  after each build.
- Android: the library links `firebase-crashlytics-ndk`, so a crash in the
  app's native library reaches Crashlytics. For readable native frames, the
  app applies the Crashlytics Gradle plugin and uploads its native symbols.
  For readable Kotlin frames in a release build, the app also uploads the R8
  mapping file.
- Android: the library ships `crashlytics.xml`, which sets
  `com.google.firebase.crashlytics.RequireBuildId` to `false`. Without it, an
  app that does not apply the Crashlytics Gradle plugin has no build ID, and
  Crashlytics stops the app as it starts. An app that applies the plugin still
  gets its build ID.

### Push messages

iOS and Android get a Firebase Cloud Messaging token and silent pushes. The
web, a desktop and a phone without its Firebase file get none: `pushToken`
answers `null`, `takePushData` answers `[]`, and the listeners hear nothing.
No push function rejects.

- `pushToken()` answers the device's token, or `null`. On iOS it registers
  with Apple's push service on the main thread, waits up to 10 seconds for
  the APNs token, then asks Firebase for the token. It answers `null` when the
  system denies notifications, on Android too, and when no token comes in
  time. It never asks the player for permission: the app asks first, for
  example with Tauri's notification plugin.
- `pushTokenAnswer()` answers `{ token, problem }`: the token, or why there
  is none. `problem` is `unconfigured` (no Firebase file), `denied`
  (notifications blocked), `no-apns-token` (iOS gave no APNs token in 10
  seconds), `apns-refused` (iOS refused to register, often a missing
  `aps-environment`), `fcm-failed` (Firebase gave no token) or `unsupported`
  (the web, a desktop). Log it: without it, every failure looks the same.
- `deletePushToken()` deletes the token.
- `onPushToken(on)` calls `on` with each new token. The token comes from
  `MessagingDelegate` on iOS and from `onNewToken` on Android, as the plugin
  event `pushToken` with `{ token }`. On Android, a token that changes while
  no webview runs reaches the app at its next `pushToken()`.
- `takePushData()` answers the kept silent pushes, oldest first, and empties
  the queue. Call it at each start and each return from the background.
- `onPushData(on)` calls `on` with each silent push while the app runs, as
  the plugin event `pushData`. The same entry also stays in the queue, so the
  app can see one push twice. Make each action safe to repeat.

- `onPushArrived(on)` calls `on` with each push that has a title and comes
  while the app is open, as `{ title, body, link, kind, id, group }`. The
  system shows nothing then, so the app decides what to show. Android only,
  as the plugin event `pushArrived` with `{ title, body, extra }`. On iOS, the
  notification plugin's `notification` event carries the same push in the
  same shape, from `willPresent`.

The plugin's commands are `push_token`, `push_token_answer`,
`delete_push_token` and `take_push_data`, all in `firebase:default`.

#### Silent pushes

A silent push is a data-only message with two keys: `action`, and `data`, a
JSON text. The plugin's native code receives it, so it works while the app's
own code does not run.

- `clear` removes the delivered notifications whose thread id (iOS) or tag
  (Android) equals `data.group`. It does nothing else, and never joins the
  queue.
- Every other action joins the queue as `{ action, data, at }`: `data` parsed
  from its JSON text, and `at` in milliseconds since 1970. The queue keeps the
  20 newest entries, and drops an entry after 24 hours. It lives in the app's
  own `UserDefaults` or `SharedPreferences`, so an app the system stopped
  keeps it.
- A message with a notification part is not a silent push. On Android the
  library shows it while the app is in the background, and nothing shows it
  while the app is open.

iOS limits silent pushes to a few an hour, and drops them for an app the
player swiped away. Android can hold them while the phone sleeps. A silent
push can only prepare the next opening: never make it the only way a change
reaches the app.

#### How iOS gets the APNs token

Messaging makes a token only after it has the APNs token. iOS hands that
token to the app delegate's
`application(_:didRegisterForRemoteNotificationsWithDeviceToken:)`, and a
refusal to `application(_:didFailToRegisterForRemoteNotificationsWithError:)`.

Firebase's app delegate proxy would add both, but it tries once, in
`FirebaseApp.configure()`. A Tauri app creates its plugins in
`Builder::build()`, before `UIApplicationMain` creates the application and its
delegate, so the proxy finds no delegate and never starts. The plugin
therefore waits for `UIApplication.didFinishLaunchingNotification`, then adds
both methods to the delegate's class itself. The first sets
`Messaging.messaging().apnsToken`. The second ends the wait at once and logs
the error. When the delegate already has a method, the plugin's version calls
it first. When Firebase's proxy did start, Messaging gets the token twice,
which does no harm.

#### How iOS receives a silent push

iOS hands a silent push to the app delegate's
`application(_:didReceiveRemoteNotification:fetchCompletionHandler:)`. A Tauri
app's delegate has none, so the plugin adds it to the delegate's class once
the app has finished launching:

- If the class already has the method, the plugin's version handles the push
  first, then calls the original with the system's handler. The original then
  calls that handler. Otherwise the plugin calls it, once.
- In an app whose delegate exists before Firebase starts, the plugin adds
  the method first, and Firebase's app delegate proxy then finds it and wraps it: Firebase's wrapper calls the plugin's
  method with a handler of its own, and calls the system's handler once,
  after every part has answered.
- If Firebase proxied the delegate first, the delegate's class is Firebase's
  subclass, and its method is Firebase's wrapper. The plugin's version then
  wraps Firebase's, by the first rule.
- When the plugin adds the method, it sets the app delegate again, because
  UIKit reads which methods a delegate has only when the delegate is set.
  Firebase does the same.
- The plugin sets `Messaging.messaging().delegate` and never
  `UNUserNotificationCenter`'s delegate, which belongs to the app's
  notification plugin. A tap on a push reaches the app through that plugin.

The app adds:

- the Push Notifications capability, with `aps-environment` in its
  entitlements,
- `remote-notification` in `UIBackgroundModes` in `Info.plist`,
- Apple's push key in the Firebase console.

`FirebaseAppDelegateProxyEnabled` may stay unset or be `NO`: the plugin passes
the APNs token to Messaging itself.

#### How Android receives a silent push

The library's manifest declares `PushService`, a `FirebaseMessagingService`
that takes `com.google.firebase.MESSAGING_EVENT` ahead of the library's own
service. Do not declare a second service for that event in the app. Its
`onMessageReceived` handles data-only messages only.

#### Firebase's own settings

- By default, Firebase Messaging makes a token with Google at every start,
  before the player opts in. The plugin keeps it off until the app asks:
  - Android: the library's manifest sets `firebase_messaging_auto_init_enabled`
    to `false`.
  - iOS: set `FirebaseMessagingAutoInitEnabled` to `NO` in the app's
    `Info.plist`. A library cannot set it there.
  - `pushToken()` turns auto-init on before it asks for the token, and
    `deletePushToken()` turns it off after the delete. Without that, Firebase
    makes a new token at the next start. Firebase keeps the setting across
    launches.
- Leave `FirebaseMessagingInstallationIdEnabled` (iOS) and
  `firebase_messaging_installation_id_enabled` (Android) unset. They replace
  the token with the Firebase installation id, and the token calls then stop
  working. Firebase marks the token calls deprecated for that mode, but it is
  off by default.

### Build notes

- iOS: Firebase Analytics ships as prebuilt static frameworks. `build.rs`
  links them into the crate, because the Rust link does not see them. It finds
  them in the downloaded `.xcframework` slices, so debug and release builds
  work alike.
- iOS: no `-ObjC` flag is needed, and adding one to the app fails with
  duplicate symbols, because every Tauri plugin carries its own copy of
  Tauri's Swift API. Firebase's Objective-C categories need their objects
  loaded, so `build.rs` writes a reference to one symbol in each Firebase
  object instead.
- iOS: a `GoogleService-Info.plist` with a malformed value, such as an API key
  of the wrong length, stops the app at start. Firebase throws an Objective-C
  exception that Swift cannot catch. Use the file the Firebase console gives.
- Firebase starts when the plugin is created, not when the webview loads, so
  the plugin works whether the app registers it on the builder or in
  `setup`.
- iOS: Firebase Messaging builds from source with the Swift package, so it
  needs no step in `build.rs`.
- Android: the library uses Firebase BoM 34.19.0. BoM 35 needs Kotlin 2.1 or
  later in the app, and Tauri's Android template uses Kotlin 1.9.
- Firebase's iOS resource bundles, with their privacy manifests, do not reach
  the app. Declare what they declare in the app's own `PrivacyInfo.xcprivacy`.

### Setup (Rust)

```rust
app.handle().plugin(tauri_plugin_firebase::init(Default::default()))?;
```

Add `firebase:default` to a capability for every window that reads values or
push data, desktop included. Put `GoogleService-Info.plist` in the iOS app's resources
and `google-services.json` in the Android app, with Google's Gradle plugin.

### Use (TypeScript)

```ts
import {
  activate,
  crashLog,
  fetch,
  getAll,
  init,
  logEvent,
  onPushData,
  onPushToken,
  pushToken,
  recordError,
  setCollection,
  setCrashCollection,
  setCrashKeys,
  setDefaults,
  takePushData,
} from "tauri-plugin-firebase-api";

// The web and the desktop only. A phone reads its own Firebase file.
await init({ options: firebaseWebConfig, minimumFetchIntervalMillis: 15 * 60_000 });
await setDefaults({ newShop: false, maxSeats: 6 });
const values = await getAll(); // { newShop: { value: "false", source: "default" }, ... }

if ((await fetch()) === "fetched") {
  // later, at a moment the app picks
  await activate();
}

await setCollection(playerAllowsCounts);
await logEvent("round_ended", { game: "chess", seats: 2 });

await setCrashCollection(!isDevelopmentBuild);
await setCrashKeys({ game: "chess" });
await crashLog("round started");
try {
  await loadBoard();
} catch (error) {
  if (error instanceof Error) await recordError(error.name, error.message, error.stack ?? "");
}

// After the player allowed notifications.
const token = await pushToken(); // null on the web, a desktop, or when denied
const stopToken = await onPushToken((next) => sendToServer(next));
for (const entry of await takePushData()) handle(entry); // { action, data, at }
const stopData = await onPushData(handle);
```

On the web the package loads `firebase` (12.8.0 or later) with a dynamic
`import()`. Add it to the app's dependencies only if the app runs on the web
or a desktop.

## `tauri-plugin-remote-settings`

Remote settings and feature flags for a Tauri app and its web build. The app
reads a global file and its GrowthBook rules from its own domain, through
Cloudflare's cache, so a read runs no Worker and never calls GrowthBook. The
JS package evaluates the rules on the device, with the same code on the web
and in the app. New values apply by the app's mode: when the app goes out of
sight, when the user is at rest, or at once. Firebase Remote Config can sit
behind the global file's `source` switch.

The Rust crate reads the two files at start, before the webview runs, and
keeps a small store and an install id. It needs no Swift or Kotlin.

Setup, the keys, the modes and test groups are in
[`packages/plugin-remote-settings/README.md`](packages/plugin-remote-settings/README.md).

## `remote-settings-hub`

A Cloudflare Worker library, not a Tauri plugin. It copies one GrowthBook
project to R2 as one encrypted rules file for each app, for
`tauri-plugin-remote-settings` to read through the cache. A device never
calls it. Setup, the deploy and GrowthBook's settings are in
[`packages/remote-settings-hub/README.md`](packages/remote-settings-hub/README.md).

## Development

Each Android library sets its JVM target in `kotlin { compilerOptions { } }`,
so the app needs the Kotlin Gradle plugin 2.0 or later. Kotlin 2.3 and later
refuse the older `kotlinOptions` block.

```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npm ci
npm test --workspaces --if-present
npm run typecheck --workspaces --if-present
npm run build --workspaces --if-present
```
