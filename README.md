# Ataru

An Atari 2600 emulator written in Rust that renders games in terminal, no GUI required

This is in an early stage and is not really stable but works somehow.

128 bytes RAM, 2k to 4k ROMS, 160x192 TIA, 128 Colors NTSC

## Features

- **Color mode** (default) — half-block `▀` characters with full RGB color; each terminal cell encodes 2 vertical pixels
- **ASCII mode** — monochrome luminance ramp (` .:-=+*#%@`)
- NTSC palette, 128 colors and ~60 Hz frame rate
- Correct 4:3 aspect ratio with terminal resize detection
- Joystick and console switch input


## Project Structure

```
ataru/
├── ataru2600-core/   # Emulator library (CPU, TIA, RIOT, bus, cartridge)
└── ataru2600-cli/    # Terminal frontend (renderer, input, main loop)
```

## Requirements

- Rust (stable)
- A terminal with true color (24-bit) support for color/ascii modes

## Building

```sh
cargo build --release
```

## Usage

```sh
cargo run -p ataru2600-cli -- <path/to/rom.bin>
```

### Render modes

```sh
# Color (default) — colored half-block characters
cargo run -p ataru2600-cli -- rom.bin

# ASCII — monochrome luminance ramp
cargo run -p ataru2600-cli -- --ascii rom.bin
```

## Controls

| Key               | Action          |
|-------------------|-----------------|
| Arrow keys / WASD | Joystick        |
| Space / J         | Fire            |
| F1                | Reset           |
| F2                | Select          |
| Esc / Q / Ctrl+C  | Quit            |

## ROM compatibility

The emulator loads standard `.bin` ROM files. Partial support for 4k cartriges
