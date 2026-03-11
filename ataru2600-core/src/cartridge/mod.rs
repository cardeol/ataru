use std::fs;
use std::path::Path;

pub struct Cartridge {
    pub rom: Vec<u8>,
}

impl Cartridge {
    pub fn from_file<P: AsRef<Path>>(path: P) -> std::io::Result<Self> {
        let rom = fs::read(path)?;
        Ok(Self { rom })
    }

    /// Read a byte from the cartridge ROM.
    /// Only handles the ROM region (0x1000–0x1FFF mapped to ROM).
    /// Full address decoding (TIA, RIOT, RAM) belongs in the bus module.
    pub fn read(&self, addr: u16) -> u8 {
        let index = (addr & 0x0FFF) as usize;
        if index < self.rom.len() {
            self.rom[index]
        } else {
            0
        }
    }

    /// Write to cartridge space (no-op for standard 4KB carts).
    /// Bank-switching will be handled here later.
    pub fn write(&mut self, _addr: u16, _val: u8) {
        // No-op for standard 4KB carts; bank-switch logic goes here later.
    }
}
