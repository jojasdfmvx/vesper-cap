# Research: gpu-screen-recorder control protocol and CLI surface

Resolves [issue #2](https://github.com/jojasdfmvx/vesper-cap/issues/2) (`wayfinder:research`).

- **Source**: reference checkout `/mnt/Megan/reference/gpu-screen-recorder`, upstream `6.2.3-4-gbcb651e` (version 6.2.3 in `meson.build:1`; the man pages are stamped 6.1.5 and its `--version` section still says 5.10.2 — the version string is a build-time define, `meson.build:151`). All `file:line` references below are into that checkout.
- **Purpose**: the v0.2 BackendAdapter will drive the stock `gpu-screen-recorder` binary (this repo's engine is replaced in phases; the v0.1 engine is `MockBackend`). This document records the protocol facts the v0.1 engine Command/Event interface must be shaped around so no breaking redesign is needed later.

---

## 1. CLI flags

Authoritative list: `src/args_parser.c:564-603` (flags + types + ranges), `src/args_parser.c:273-298` (defaults), man page `gpu-screen-recorder.1`. Everything is optional; audio-only recording is allowed (`-a` without `-w`, `args_parser.c:250-271`).

### 1.1 Capture

| Flag | Type / values | Default | Notes |
|---|---|---|---|
| `-w` | string (single) | — | capture source: `window`/`screen`/`screen-direct`/`focused`/`portal`/`region`/monitor name/`/dev/videoN`; sources combinable with `\|`, per-source options appended after `;` (`x=..;y=..;width=..;height=..;halign/valign;hflip/vflip`; camera adds `pixfmt;camera_fps;camera_width;camera_height`) |
| `-region` | `WxH+X+Y` | — | only valid with `-w region` (`main.c:298-332`) |
| `-s` | `WxH` | `0x0` | output resolution limit; required with `-w focused` |
| `-f` | int 1–1000 | 60 | FPS (max FPS in vfr mode) |
| `-fm` | `vfr`/`cfr`/`content` | `vfr` | `content` only on X11/portal |
| `-cursor` | yes/no | yes | |
| `-restore-portal-session` | yes/no | no | |
| `-portal-session-token-filepath` | path | `~/.config/gpu-screen-recorder/restore_token` | |

### 1.2 Output

| Flag | Type | Default | Notes |
|---|---|---|---|
| `-o` | path/URL | `/dev/stdout` when omitted | replay mode: directory (required, `args_parser.c:460-466`); URLs (`http(s)://`, `rtmp(s)://`, `rtsp://`, `srt://`, `tcp://`, `udp://`) are detected as livestreams (`args_parser.c:224-240`) |
| `-c` | container | extension of `-o` | `mkv` is rewritten to `matroska` (`args_parser.c:420-421`); required in replay mode and when `-o` is omitted |
| `-ro` | directory | — | output dir for regular recordings started *during* replay/stream mode |
| `-df` | yes/no | no | date-based subfolders for replays/recordings |
| `-write-first-frame-ts` | yes/no | no | writes `<output>.ts` with `monotonic_us<TAB>realtime_us`; ignored when livestreaming or piped |
| `-exclude-metadata` | yes/no | no | drops personal metadata (e.g. audio track titles) |
| `-sc` | path | — | post-save script; must be a regular, user-executable file (`args_parser.c:321-335`); run as `script <filepath> <type>` with type ∈ `regular`/`replay`/`screenshot` (`commands.c:121-166`); ignored for livestreams |
| `-auth` | token | env `GSR_AUTH` | bearer token for whip streaming; `-auth` wins over the env var (`args_parser.c:493-497`) |
| `-ipc` | socket path | — | enables the control socket (section 2.2); no effect for screenshots (`main.c:648-649`) |

### 1.3 Video/audio

| Flag | Values | Default | Notes |
|---|---|---|---|
| `-k` | `auto,h264,hevc,av1,vp8,vp9,hevc_hdr,av1_hdr,hevc_10bit,av1_10bit` + `*_vulkan` variants | `auto`→h264 | |
| `-bm` | `auto/qp/vbr/cbr` | `auto`→qp (vbr on Steam Deck, `args_parser.c:721-728`) | cbr recommended for replay/stream |
| `-q` | `medium/high/very_high/ultra` or kbps int | `very_high` | integer form **required** with `-bm cbr` (`args_parser.c:341-360`) |
| `-pixfmt` | `yuv420/yuv444` | `yuv420` | |
| `-cr` | `limited/full` | `limited` | |
| `-tune` | `performance/quality` | `performance` | NVIDIA only |
| `-keyint` | float 0–500 | 2.0 | seconds |
| `-encoder` | `gpu/cpu` | `gpu` | cpu = software H264 only |
| `-fallback-cpu-encoding` | yes/no | no | |
| `-low-power` | yes/no | no | AMD only; implies `-fm content` advice |
| `-ac` | `opus/aac/flac/mp3` | `opus` for mp4/mkv, `aac` otherwise | flac currently maps to opus with a warning (`args_parser.c:307-310`) |
| `-ab` | int 0–50000 | 0 = auto | kbps |
| `-a` | string, **repeatable** | — | `default_output`/`default_input`/`device:name`/`app:name`/`app-inverse:name`, combinable with `\|` |
| `-r` | int 2–86400 | — | replay buffer seconds; **presence** enables replay mode (`args_parser.c:423`); internally padded by `keyint+0.5` s (`args_parser.c:415-417`) |
| `-replay-storage` | `ram/disk` | `ram` | |
| `-restart-replay-on-save` | yes/no | no | clears buffer after a *full-buffer* save |
| `-p` | path, **repeatable** | — | graphics-overlay plugin `.so` |
| `-ffmpeg-opts` / `-ffmpeg-video-opts` / `-ffmpeg-audio-opts` | `k=v;k=v` | — | override gsr's ffmpeg options of the same name |
| `-v` | yes/no | **yes** | prints `gsr info: update fps: N, damage fps: M` once per second (`recorder.c:561`) |
| `-gl-debug` | yes/no | no | |
| `-oc` | yes/no | no | deprecated no-op, prints an info line (`args_parser.c:303-305`) |

Informational commands (mutually exclusive, checked as `argv[1]`, `args_parser.c:505-561`): `--help`/`-h` (prints usage to **stdout** and exits **1** — a quirk), `--version`, `--info`, `--list-capture-options [card_path]`, `--list-monitors`, `--list-v4l2-devices`, `--list-audio-devices`, `--list-application-audio`. Exit codes: 0 ok, 1 windowing failure, 22 OpenGL load failure (`commands.c:240-292,344-362`).

Interaction rules worth encoding in the adapter's config validation: audio-only (`-a` without `-w`) forbids replay (`-r`) and `-ro` (`args_parser.c:258-268`); replay mode requires `-c` and a **directory** `-o` (`args_parser.c:444-456`); livestream + replay is rejected (`args_parser.c:428-432`); gsr refuses to run as root (`main.c:679-682`).

## 2. Start/stop protocol

### 2.1 Signals (`main.c:204-216`)

| Signal | Action |
|---|---|
| `SIGINT`, `SIGTERM` | stop and save (replay mode: stop **without** saving) |
| `SIGUSR1` | save whole replay buffer |
| `SIGUSR2` | toggle pause (unsupported in replay/stream mode) |
| `SIGRTMIN` | toggle regular recording during replay/stream (needs `-ro`) |
| `SIGRTMIN+1..+6` | save replay of 10 s / 30 s / 60 s / 5 min / 10 min / 30 min |

Signals arriving before the recorder exists are queued and applied after startup (`main.c:30-83`).

### 2.2 IPC (`-ipc <path>`, `src/cli/ipc.c` + `include/cli/ipc.h`)

- Unix **stream** socket, `mode 0600` (`ipc.c:34,794-797`), created **before** the recorder finishes starting and removed on exit; a stale socket from a killed instance is detected and replaced (`ipc.c:770-788`); a leftover file that is not a socket is an error. Up to 8 clients (`ipc.h:10`); requests max 4096 bytes (`ipc.h:11`); slow readers get disconnected (`ipc.c:214-217`).
- Framing: newline-terminated JSON objects, one request → exactly one reply (`ipc.c:530-543`).
- Request: `{"id":<int>,"name":"<command>","data":<optional>}` — missing/invalid `id`/`name` → error reply with `id:0` (`ipc.c:275-333`).
- Reply: `{"id":<int>,"result":"ok"|"error","data":<optional>}`; `error.data` is a human-readable string; `ok.data` (when present) is the saved file path (`ipc.c:251-273`).

Commands (`ipc.c:459-495`; handlers wired in `main.c:486-495`):

| name | data | semantics | reply timing |
|---|---|---|---|
| `stop` | — | stop and save (replay mode: stop, no save) | **deferred** — after the file is written and `-sc` has been started; `ok.data` = file path (absent in replay mode) |
| `save-replay` | `{seconds?:int>0, restart-replay?:bool}` | save replay; omitted/`null` data or `seconds` ⇒ whole buffer | **deferred**; `ok.data` = file path |
| `stop-replay-recording` | — | stop the `-ro` recording; fails with `no recording is running` if none | **deferred**; `ok.data` = file path |
| `toggle-pause` | — | unsupported in replay mode → error `pausing is not supported when recording a replay` (`main.c:129-138`) | immediate |
| `set-paused` | `true`/`false` | like toggle-pause but idempotent | immediate |
| `toggle-replay-recording` | — | needs `-ro` else error `option -ro is required to start a recording` (`main.c:151-160`) | immediate |
| `start-replay-recording` | — | idempotent start of the `-ro` recording | immediate |
| (unknown) | | error `unknown request name '<name>'` | immediate |

Deferred-request mechanics (`ipc.c:399-451,948-966`): each of the three file-saving commands allows exactly one in-flight instance; a duplicate gets `GPU Screen Recorder is already stopping` / `a replay is already being saved` / `the recording is already being stopped`. The reply is sent when the recorder reports completion (`gsr_ipc_complete_request`, called from the save callbacks in `main.c:345-385`) — i.e. **file-saving commands are asynchronous and acknowledged after the artifact exists**. If gsr exits with a request still pending, the client gets `GPU Screen Recorder exited before the request finished` (`ipc.c:661`). On graceful exit the pending `stop` is completed with the recording path (`main.c:501`).

### 2.3 gsr-cli (`tools/gsr-cli/main.c`, man `gsr-cli.1`)

`gsr-cli -ipc <path> <command> [args]`: builds the same JSON requests (fixed id 1), prints the un-escaped `ok.data` (file path) to **stdout**, errors to **stderr**, exit 0/1. `status` just probes the socket: prints `running`/`not running`, exit 0 only when running. `stop`/`stop-replay-recording`/`save-replay` wait indefinitely for the deferred reply (no timeout); the rest time out after 10 s (`main.c:18-19,323,339,353,358`).

### 2.4 Service wrapper

`extra/gpu-screen-recorder.service` (systemd **user** unit): runs gsr with `-v no` in replay mode (`-r $REPLAYDURATION`), `KillSignal=SIGINT` so a stop equals "save and quit", `Restart=on-failure`, options supplied via environment files `~/.config/gpu-screen-recorder.env` / `~/.config/gpu-screen-recorder/gpu-screen-recorder.env` plus `ADDITIONAL_ARGS`.

## 3. Replay-save trigger

Replay mode is a *mode of the whole session*: with `-r N` set, gsr continuously encodes every frame into a ring buffer (RAM or disk) from process start; there is no separate "start replay" action — only saves. (`args_parser.c:415-423`, `src/replay_buffer/replay_buffer_{ram,disk}.c`.)

Triggers: `SIGUSR1` (full buffer), `SIGRTMIN+1..+6` (fixed durations), IPC `save-replay` (arbitrary duration + per-save `restart-replay` override), via `gsr-cli save-replay [seconds] [restart-replay=true|false]`. The UI-facing trigger is therefore **"save now, with a duration"**, not "record/stop".

Mechanics (`src/recorder/replay_save.c`): the request is posted through atomics (`recorder.c:1070-1073`); the save clones the replay buffer under the encoder mutex, seeks back `seconds` (or to buffer start), lands on the nearest preceding video keyframe (`replay_save.c:142-149` — fails with `failed to save replay: failed to find a video keyframe...` if nothing recorded yet), re-muxes packets on a **separate thread** with pts offsets stripped, and polls/joins from the recorder loop (`replay_save.c:200-211`). Output file: `<-o dir>/Replay_<YYYY-MM-DD_HH-MM-SS>.<ext>`, or with `-df yes` `<-o dir>/<YYYY-MM-DD>/Replay_<HH-MM-SS>.<ext>` (`muxer.c:258-294`, `utils.c:904-920`). The `-ro` regular-recording files use prefix `Video_` with the same convention (`recorder.c:761`).

Completion side effects, in order (`main.c:345-360`): the file path is printed to **stdout**, the `-sc` script runs with type `replay`, and the deferred IPC reply is completed. The buffer is cleared only when the **whole** buffer was saved and `restart-replay` (option or per-save override) says so. Only one save may run at a time (IPC rejects duplicates; see 2.2).

## 4. stdout/stderr output format

Two distinct channels (`src/log.c:18-21`, `main.c:345-385`, `commands.c`):

- **stderr — diagnostics**: default handler prints `gsr <level>: <message>\n` with level ∈ `debug|info|warning|error`; threshold is INFO by default (debug discarded, `log.c:23`). The handler is replaceable and may be called from any thread (`log.h:11-18`). Examples: `gsr error: option -s is required when using '-w focused' option`, `gsr info: update fps: 60, damage fps: 5` (only with `-v yes`), plus gsr-kms-server's own lines `kms server info|error|warning: ...` (`kms_server.c:644-673`).
- **stdout — machine-readable events**:
  - the saved file path as a bare line (`puts`) when a replay save or recording stop succeeds (`main.c:354-355,379-380`);
  - `gsr error: Failed to save replay` / `Failed to start recording` / `Failed to save recording` on the corresponding failures (`main.c:348,365,372`);
  - usage/help text (`args_parser.c:200-221`);
  - informational commands in a section/`key|value` text format: `section=video_codecs`, `section=video_yuv444` (bare codec names), `section=system_info` (`display_server|wayland`, `supports_app_audio|yes|no`, `is_steam_deck|...`, `gsr_version|...`), `section=gpu_info` (`vendor|amd|intel|nvidia|...`, `card_path|/dev/dri/cardN`), `section=image_formats`, `section=containers`, `section=capture_options` (bare names: `window`, `focused`, `region`, monitor `NAME|WxH`, v4l2 `path|WxH@hz|pixfmt`) (`commands.c:28-119,173-238`).

Exit codes: gsr's error enum is negated into exit codes (`include/recorder/error.h:14-26`): 1 generic, 2 unsupported, 3 capture failed, 11 codec query failed, 22 OpenGL load failed, 50 audio device not found, 51 monitor not found, 52 no video codec available, 53 codec resolution unsupported, 54 codec unsupported. `main` leaves via `_exit()` (`main.c:720-724`). gsr-cli: 0/1 only.

## 5. gsr-kms-server interaction

**When**: monitor capture goes through DRM/KMS whenever `display_server == wayland || vendor != nvidia` (`windowing.c:67-69`); on NVIDIA X11 it uses NvFBC instead. So on this project's target environment (Wayland + GTX 750 Ti) monitor capture **always** involves gsr-kms-server. Window/portal capture does not.

**Launch** (`kms/client/kms_client.c:217-398`): gsr locates `gsr-kms-server` next to its own binary (`/proc/self/exe`) or in `PATH`, then fork+execs it as a **child process** with argv `<socket_path> <card_path>` (`kms_server.c:607-608`). Privilege ladder:
1. running as root, or the binary carries `cap_sys_admin` file capability (installed via `meson -Dcapabilities=true`, default; post-install script runs `setcap cap_sys_admin+ep` on it, `extra/meson_post_install.sh:4`, `meson_options.txt:3`, `meson.build:167`) → direct exec;
2. otherwise → `pkexec gsr-kms-server ...` (polkit password prompt);
3. inside Flatpak → `flatpak-spawn --host .../kms-server-proxy <socket> <card> <home>`.

The card path is the DRM card of the monitor being captured (`windowing.c:157-170`, `capture_setup.c:297-317`); the server requires a DRM primary node and sets `UNIVERSAL_PLANES` (mandatory) and `ATOMIC` (optional, warning only) client caps (`kms_server.c:619-642`).

**Handshake**: gsr creates a file-backed UDS at `/tmp/.gsr-kms-socket-<10 random chars>` (`$HOME` inside Flatpak), binds and listens (`kms_client.c:126-142,301-327`); the server connects back with a 5 s timeout, 30 ms retries (`kms_server.c:644-676`). The client then sends a `REPLACE_CONNECTION` request passing one end of an in-memory `socketpair` over `SCM_RIGHTS` (`kms_client.c:438-469`); all later traffic rides the socketpair and the file socket is deleted — this exists because `pkexec` cannot inherit socketpair fds (`kms_client.c:350-351`).

**Protocol** (`kms/kms_shared.h`, version 7): fixed binary structs over the UDS.
- Request `{u32 version; int type; int new_connection_fd}`; types `REPLACE_CONNECTION`, `GET_KMS`.
- Response `{u32 version; int result; char err_msg[128]; item items[8]; int num_items}`; results `OK / INVALID_REQUEST / FAILED_TO_GET_PLANE / FAILED_TO_GET_PLANES / FAILED_TO_SEND`.
- Each item: up to 4 dma-buf fds (+pitch/offset each) delivered via `SCM_RIGHTS`, plus width/height, pixel format, modifier, `crtc_id`, plane type (primary/cursor/overlay), rotation, src/dst rects, zpos, optional HDR output metadata. The client re-requests `GET_KMS` each frame cycle (`capture_setup.c:125-131`) and composites primary+overlay+cursor planes by zpos (`capture/kms.c:902-967`).

**Lifecycle**: the server is killed with `SIGKILL` when the client deinits (`kms_client.c:400-436`) and self-exits (code 3) when the client disconnects (`kms_server.c:685-688`); exit codes: 0/1 usage, 2 startup failure, 3 client shutdown. Only one instance per DRM card at a time (`gsr-kms-server.1:45`).

## 6. Impact on the v0.1 engine Command/Event interface

Cross-referenced with the map's settled engine boundary (tokio mpsc commands UI→engine; state out as a watch, latest wins; one-shot notifications on a separate channel; preview frames never on the state bus). The protocol facts above pin down the vocabulary `vesper-core`'s `Command`/`Event`/`AppState` and `Backend` trait need so the v0.2 gsr adapter drops in without a breaking redesign:

1. **A session is created once with an immutable config, then controlled.** gsr has no "change capture source/codec/replay duration at runtime". So: `Command::Start(RecordingConfig)` (+ `Command::Shutdown`/`Stop` at engine level) with `RecordingConfig` carrying capture source, fps, audio tracks, codec/bitrate settings, output destination (`File(path) | Replay{directory, duration_secs, storage, restart_on_save} | Stream(url)`), and (for v0.2) the ipc socket path + post-save hook. v0.1's `vesper-config` should keep these fields reserved even though the Encoder/Replay tabs render disabled.
2. **Control commands map 1:1 to the gsr surface**: `Stop`, `TogglePause`, `SetPaused(bool)`, `SaveReplay { seconds: Option<u64>, restart: Option<bool> }`, `StartRegularRecording`, `StopRegularRecording`. Nothing more is needed for v0.2 parity; unknown-name rejection in gsr (`unknown request name`) is the model for the adapter treating extra commands as errors.
3. **File-producing commands are asynchronous and *idempotence-guarded*.** Only one stop/save may be in flight (gsr replies `a replay is already being saved` etc.). The v0.1 interface must therefore be able to express commands whose outcome arrives later as an event — not just synchronous `Result` — and the state machine needs an in-flight flag per file-producing operation (mock it, don't defer the design).
4. **Event set** (one-shot notifications channel): `RecordingStarted{path?}`, `RecordingStopped{Result<path>}`, `ReplaySaved{Result<path>}`, `EngineExited{exit_code}` (deferred requests fail with "exited before the request finished" in gsr), and `CommandRejected{reason}` for the four domain errors gsr distinguishes (`-ro` required, `-r` required, pausing unsupported in replay, no recording running). The engine should also emit completion of `Stop` with the saved path (replay mode: no path).
5. **State (watch) fields**: session mode (`Idle | Recording | Paused | ReplayActive | ReplaySaving | RegularRecording`), whether a replay save / regular recording is in flight, last saved file path, last error. Note gsr itself has **no state-query request** — `gsr-cli status` only probes the socket — so the adapter must derive state from its own commands + events; the v0.1 `Backend` trait must not assume a queryable backend.
6. **Completion notifications carry the artifact path.** The saved file path arrives via the deferred reply/stdout line (`Replay_…` / `Video_…` naming, section 3); the Gallery tab and `-sc`-style hooks depend on it.
7. **Lifecycle**: gsr refuses root, creates the IPC socket before it is ready (early commands are answered late), deletes it on exit, and is designed to run as a systemd user service with `KillSignal=SIGINT`. The v0.1 engine should model "starting" as a distinct state (commands may be accepted but answered later) and shutdown must tolerate the backend dying mid-operation (`EngineExited` while a save is in flight).
8. **KMS helper is invisible to the control plane** — it is forked by the backend process itself (privilege ladder: setcap → pkexec → flatpak proxy). v0.1 needs nothing for it, but v0.2's adapter must (a) tolerate a pkexec prompt at session start on Wayland monitor capture, and (b) not assume capture failures map to exit code 1 only (gsr maps server death to exit 3 semantics via the client). Nothing in the v0.1 interface should preclude a privileged-helper start step.

Sources: everything above is read from the reference checkout listed in the header; section numbers in this doc give the `file:line` citations.
