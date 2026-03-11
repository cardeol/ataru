use crate::cartridge::Cartridge;
use crate::cpu::Memory;
use crate::riot::Riot;
use crate::tia::Tia;

pub struct Bus {
    pub tia: Tia,
    pub riot: Riot,
    pub cart: Cartridge,
}

impl Bus {
    pub fn new(cart: Cartridge) -> Self {
        Self {
            tia: Tia::new(),
            riot: Riot::new(),
            cart,
        }
    }
}

impl Memory for Bus {
    fn read(&mut self, addr: u16) -> u8 {
        let addr13 = addr & 0x1FFF;

        if addr13 & 0x1000 != 0 {
            self.cart.read(addr13)
        } else if addr13 & 0x0200 != 0 {
            self.riot.read_reg((addr13 & 0x1F) as u8)
        } else if addr13 & 0x0080 != 0 {
            self.riot.read_ram(addr13 as u8)
        } else {
            self.tia.read((addr13 & 0x0F) as u8)
        }
    }

    fn write(&mut self, addr: u16, val: u8) {
        let addr13 = addr & 0x1FFF;

        if addr13 & 0x1000 != 0 {
            self.cart.write(addr13, val);
        } else if addr13 & 0x0200 != 0 {
            self.riot.write_reg((addr13 & 0x1F) as u8, val);
        } else if addr13 & 0x0080 != 0 {
            self.riot.write_ram(addr13 as u8, val);
        } else {
            self.tia.write((addr13 & 0x3F) as u8, val);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_bus() -> Bus {
        let cart = Cartridge { rom: vec![0; 4096] };
        Bus::new(cart)
    }

    #[test]
    fn riot_ram_roundtrip() {
        let mut bus = make_bus();
        // RIOT RAM lives at $80–$FF (bit 7 set, bit 12 clear)
        bus.write(0x0080, 0xAB);
        assert_eq!(bus.read(0x0080), 0xAB);
        bus.write(0x00FF, 0xCD);
        assert_eq!(bus.read(0x00FF), 0xCD);
    }

    #[test]
    fn tia_write_read_back() {
        let mut bus = make_bus();
        // TIA write register at $00–$3F (bits 12,9,7 all clear)
        bus.write(0x0000, 0x42);
        // Reading $0000 returns CXM0P (collision latch), which starts at 0
        assert_eq!(bus.read(0x0000), 0x00);
    }

    #[test]
    fn cartridge_rom_read() {
        let mut bus = make_bus();
        bus.cart.rom[0x000] = 0xEA; // NOP at start of ROM
        bus.cart.rom[0xFFC] = 0x00; // reset vector low
        bus.cart.rom[0xFFD] = 0xF0; // reset vector high
        assert_eq!(bus.read(0xF000), 0xEA);
        assert_eq!(bus.read(0xFFFC), 0x00);
        assert_eq!(bus.read(0xFFFD), 0xF0);
    }

    #[test]
    fn address_mirroring() {
        let mut bus = make_bus();
        // RIOT RAM at $80 mirrors to $0180 (bit 7 set, bit 9 clear, bit 12 clear)
        bus.write(0x0080, 0x77);
        assert_eq!(bus.read(0x0180), 0x77);
    }

    #[test]
    fn riot_registers_at_0x0280() {
        let mut bus = make_bus();
        // 0x0280 = SWCHA — bit 9 is set, so it should route to RIOT registers
        bus.riot.set_swcha(0xEF);
        assert_eq!(bus.read(0x0280), 0xEF);
    }

    #[test]
    fn riot_ram_at_0x0080_still_works() {
        let mut bus = make_bus();
        // 0x0080 has bit 7 set, bit 9 clear → RIOT RAM
        bus.write(0x0080, 0xAA);
        assert_eq!(bus.read(0x0080), 0xAA);
    }
}
