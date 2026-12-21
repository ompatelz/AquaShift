# AquaShift

A boat / submarine open-world game in Rust ([macroquad](https://macroquad.rs) 0.4), ported from an HTML three.js prototype.

![Surface](screenshots/surface.png)
![Island](screenshots/island.png)
![Dive](screenshots/dive.png)
![Menu](screenshots/menu.png)
![Night](screenshots/night.png)

Built with Claude Code; the session export is in [claude-sessions/](claude-sessions/).

## Run it

1. Install Rust (stable) from https://rustup.rs
2. Clone and run:

```
git clone https://github.com/ompatelz/AquaShift.git
cd AquaShift
cargo run --release
```

The first build takes a minute or two. Always use `--release`; debug builds are much slower.
On Linux you also need the ALSA and X11/GL dev packages (e.g. `libasound2-dev libx11-dev libxi-dev libgl1-mesa-dev`).
Progress is saved to `aquashift_save.txt` next to the executable.

## Treasure hunt

Collect five map fragments: four are hidden underwater (wreck, reef, trench, northern deep; sonar and the white minimap dot help), and one is won in a race (first place, or finishing a solo race). The finished map leads to the **Leviathan** in the deep south. Dive near it to start the fight, move once its charge starts, and fire only while it glows.

## Jump pads

Hit an orange pad at speed to launch the boat; longer air time pays more gold.

## Controls

| Key | Action |
|---|---|
| W / S, A / D | Throttle / reverse, steer |
| Shift | Turbo boost |
| Space | Dive / surface (surfacing makes the sub hop out of the water) |
| Q / E or Up / Down | Change depth while submerged (down to 85 m) |
| X | Sonar sweep: takes ~4 s, reveals treasure and sharks on the minimap |
| Left click or G | Fire harpoon at the creature under the cursor (sharks take 3 hits, others 1) |
| Left-drag | Orbit the camera (eases back when released) |
| R | Start a nearby race |
| V | Cycle rival difficulty: Easy / Medium / Undefeatable |
| U or B | Garage / upgrade shop |
| Tab | Quit race |
| Esc or P | Pause |
| M, F, F11 | Mute, FPS counter, fullscreen |
| N | Toggle day / night |

The pause menu's settings change quality, which also sets draw distance (300 / 500 / 800 m).

## Develop

```
cargo test --release     # unit tests
```

Dev aid: set `AQUASHIFT_SHOT=<path>.png` to auto-play ~130 frames, save screenshots, and exit.
