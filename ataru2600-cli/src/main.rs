mod palette;
mod renderer;

use std::io::stdout;
use std::process;
use std::time::{Duration, Instant};

use clap::Parser;
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::terminal::{self, ClearType, EnterAlternateScreen, LeaveAlternateScreen};
use crossterm::{cursor, execute};

use ataru2600_core::{Atari2600, Cartridge};

use renderer::{RenderMode, Renderer};

/// Target frame duration: ~60 Hz NTSC
const FRAME_DURATION: Duration = Duration::from_micros(16_667);

#[derive(Parser)]
#[command(name = "ataru", about = "Atari 2600 emulator with ASCII renderer")]
struct Args {
    /// Path to the ROM file
    rom: String,

    /// Use plain ASCII luminance-ramp rendering instead of colored half-blocks
    #[arg(long)]
    ascii: bool,
}

fn main() {
    let args = Args::parse();

    let cart = Cartridge::from_file(&args.rom).unwrap_or_else(|e| {
        eprintln!("Failed to load ROM '{}': {}", args.rom, e);
        process::exit(1);
    });

    let mut emu = Atari2600::new(cart);
    emu.reset();

    let mut stdout = stdout();

    // Enter raw mode and alternate screen
    terminal::enable_raw_mode().unwrap_or_else(|e| {
        eprintln!("Failed to enable raw mode: {}", e);
        process::exit(1);
    });
    execute!(stdout, EnterAlternateScreen, cursor::Hide).unwrap_or_else(|e| {
        let _ = terminal::disable_raw_mode();
        eprintln!("Failed to enter alternate screen: {}", e);
        process::exit(1);
    });

    let mode = if args.ascii {
        RenderMode::Ascii
    } else {
        RenderMode::Color
    };

    let mut input = InputState::default();
    let result = run_loop(&mut emu, &mut stdout, mode, &mut input);

    // Cleanup always runs
    let _ = execute!(stdout, cursor::Show, LeaveAlternateScreen);
    let _ = terminal::disable_raw_mode();

    if let Err(e) = result {
        eprintln!("Error: {}", e);
        process::exit(1);
    }
}

#[derive(Default)]
struct InputState {
    up: bool,
    down: bool,
    left: bool,
    right: bool,
    fire: bool,
    reset: bool,
    select: bool,
}

fn run_loop(
    emu: &mut Atari2600,
    stdout: &mut impl std::io::Write,
    mode: RenderMode,
    input: &mut InputState,
) -> std::io::Result<()> {
    let (cols, rows) = terminal::size()?;
    let mut renderer = Renderer::new(cols, rows, mode);

    loop {
        let frame_start = Instant::now();

        // Per-frame directional/fire state: reset each frame so that on terminals
        // that don't send Release events the input doesn't stay stuck. Terminals
        // that send Repeat events (held key) will re-set the flag on each frame.
        input.up = false;
        input.down = false;
        input.left = false;
        input.right = false;
        input.fire = false;

        // Drain pending events
        while event::poll(Duration::ZERO)? {
            match event::read()? {
                Event::Key(key_event) => {
                    // Treat Repeat the same as Press so held keys work on terminals
                    // that support the enhanced keyboard protocol.
                    let pressed = key_event.kind == KeyEventKind::Press
                        || key_event.kind == KeyEventKind::Repeat;
                    let released = key_event.kind == KeyEventKind::Release;
                    if pressed || released {
                        let state = pressed;
                        match key_event.code {
                            KeyCode::Esc => {
                                if pressed {
                                    return Ok(());
                                }
                            }
                            KeyCode::Char('c') if key_event.modifiers.contains(KeyModifiers::CONTROL) => {
                                if pressed {
                                    return Ok(());
                                }
                            }
                            KeyCode::Char('q') if !key_event.modifiers.contains(KeyModifiers::SHIFT) => {
                                if pressed {
                                    return Ok(());
                                }
                            }
                            KeyCode::Up | KeyCode::Char('w') => input.up = state,
                            KeyCode::Down | KeyCode::Char('s') => input.down = state,
                            KeyCode::Left | KeyCode::Char('a') => input.left = state,
                            KeyCode::Right | KeyCode::Char('d') => input.right = state,
                            KeyCode::Char(' ') | KeyCode::Char('j') => input.fire = state,
                            // Console switches are momentary: latch on press,
                            // ignore release (cleared each frame after applying).
                            KeyCode::F(1) => { if pressed { input.reset = true; } }
                            KeyCode::F(2) => { if pressed { input.select = true; } }
                            _ => {}
                        }
                    }
                }
                Event::Resize(new_cols, new_rows) => {
                    execute!(stdout, terminal::Clear(ClearType::All))?;
                    renderer = Renderer::new(new_cols, new_rows, mode);
                }
                _ => {}
            }
        }

        // Apply input state to emulator
        emu.set_joystick_p0(input.up, input.down, input.left, input.right);
        emu.set_fire_p0(input.fire);
        emu.set_console_switches(input.reset, input.select);
        // Reset/select are one-shot pulses; clear after applying so a quick
        // tap (or a terminal that doesn't send key-release events) works correctly.
        input.reset = false;
        input.select = false;

        // Run one frame of emulation
        emu.step_frame();

        // Render the framebuffer
        renderer.render(stdout, emu.framebuffer())?;

        // Sleep for remainder of frame budget
        let elapsed = frame_start.elapsed();
        if elapsed < FRAME_DURATION {
            std::thread::sleep(FRAME_DURATION - elapsed);
        }
    }
}
