pub mod bus;
pub mod cpu;
pub mod tia;
pub mod riot;
pub mod cartridge;

pub use cartridge::Cartridge;

use bus::Bus;
use cpu::Cpu;

pub struct Atari2600 {
    pub cpu: Cpu,
    pub bus: Bus,
}

impl Atari2600 {
    pub fn new(cart: Cartridge) -> Self {
        Self {
            cpu: Cpu::new(),
            bus: Bus::new(cart),
        }
    }

    pub fn reset(&mut self) {
        self.cpu.reset(&mut self.bus);
    }

    pub fn step(&mut self) -> u8 {
        let cycles = self.cpu.step(&mut self.bus);
        let stall = self.bus.tia.tick(cycles);
        let total = cycles + stall;
        self.bus.riot.tick(total);
        total
    }

    pub fn frame_ready(&mut self) -> bool {
        self.bus.tia.take_frame_ready()
    }

    pub fn framebuffer(&self) -> &[u8; tia::WIDTH * tia::HEIGHT] {
        self.bus.tia.framebuffer()
    }

    /// Set Player 0 joystick directions. All active-low (0 = pressed).
    pub fn set_joystick_p0(&mut self, up: bool, down: bool, left: bool, right: bool) {
        let lower = self.bus.riot.read_reg(0x00) & 0x0F; // preserve P1 nibble
        // Note: read_reg with 0x00 reads SWCHA but doesn't have side effects for this register
        let upper = (if right { 0 } else { 0x80 })
            | (if left { 0 } else { 0x40 })
            | (if down { 0 } else { 0x20 })
            | (if up { 0 } else { 0x10 });
        self.bus.riot.set_swcha(upper | lower);
    }

    /// Set Player 0 fire button.
    pub fn set_fire_p0(&mut self, pressed: bool) {
        self.bus.tia.set_inpt4(pressed);
    }

    /// Set console switches (reset, select). Active-low (0 = pressed).
    pub fn set_console_switches(&mut self, reset: bool, select: bool) {
        let mut val = self.bus.riot.read_reg(0x02);
        // Bit 0 = reset, bit 1 = select (active-low)
        if reset {
            val &= !0x01;
        } else {
            val |= 0x01;
        }
        if select {
            val &= !0x02;
        } else {
            val |= 0x02;
        }
        self.bus.riot.set_swchb(val);
    }

    /// Run emulation until a frame is ready or the cycle budget is exhausted.
    /// Budget: 2× a full NTSC frame (2 × 262 scanlines × 76 cycles = 39,824).
    /// This guarantees the call always returns, even if the ROM never fires VSYNC.
    pub fn step_frame(&mut self) -> u32 {
        const CYCLE_BUDGET: u32 = 40_000;
        let mut total: u32 = 0;
        loop {
            total += self.step() as u32;
            if self.frame_ready() || total >= CYCLE_BUDGET {
                break;
            }
        }
        total
    }
}