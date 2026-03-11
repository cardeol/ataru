pub mod instructions;
pub mod opcodes;

use bitflags::bitflags;

/// Trait for memory access. `read` takes `&mut self` because
/// TIA registers have read side-effects.
pub trait Memory {
    fn read(&mut self, addr: u16) -> u8;
    fn write(&mut self, addr: u16, val: u8);
}

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct StatusFlags: u8 {
        const C = 0b0000_0001; // Carry
        const Z = 0b0000_0010; // Zero
        const I = 0b0000_0100; // Interrupt Disable
        const D = 0b0000_1000; // Decimal Mode
        const B = 0b0001_0000; // Break
        const U = 0b0010_0000; // Unused (always 1)
        const V = 0b0100_0000; // Overflow
        const N = 0b1000_0000; // Negative
    }
}

pub struct Cpu {
    pub a: u8,
    pub x: u8,
    pub y: u8,
    pub sp: u8,
    pub pc: u16,
    pub status: StatusFlags,
}

impl Default for Cpu {
    fn default() -> Self {
        Self::new()
    }
}

impl Cpu {
    pub fn new() -> Self {
        Self {
            a: 0,
            x: 0,
            y: 0,
            sp: 0xFD,
            pc: 0,
            status: StatusFlags::U | StatusFlags::I,
        }
    }

    pub fn reset(&mut self, mem: &mut dyn Memory) {
        let lo = mem.read(0xFFFC) as u16;
        let hi = mem.read(0xFFFD) as u16;
        self.pc = (hi << 8) | lo;
        self.sp = 0xFD;
        self.status = StatusFlags::U | StatusFlags::I;
    }

    // --- Flag helpers ---

    pub fn update_nz(&mut self, val: u8) {
        self.status.set(StatusFlags::Z, val == 0);
        self.status.set(StatusFlags::N, val & 0x80 != 0);
    }

    // --- Stack helpers ---

    pub fn push(&mut self, mem: &mut dyn Memory, val: u8) {
        mem.write(0x0100 | self.sp as u16, val);
        self.sp = self.sp.wrapping_sub(1);
    }

    pub fn pull(&mut self, mem: &mut dyn Memory) -> u8 {
        self.sp = self.sp.wrapping_add(1);
        mem.read(0x0100 | self.sp as u16)
    }

    pub fn push_word(&mut self, mem: &mut dyn Memory, val: u16) {
        self.push(mem, (val >> 8) as u8);
        self.push(mem, val as u8);
    }

    pub fn pull_word(&mut self, mem: &mut dyn Memory) -> u16 {
        let lo = self.pull(mem) as u16;
        let hi = self.pull(mem) as u16;
        (hi << 8) | lo
    }

    /// Fetch one byte at PC and advance PC.
    pub fn fetch(&mut self, mem: &mut dyn Memory) -> u8 {
        let val = mem.read(self.pc);
        self.pc = self.pc.wrapping_add(1);
        val
    }

    /// Fetch a 16-bit word (little-endian) at PC and advance PC by 2.
    pub fn fetch_word(&mut self, mem: &mut dyn Memory) -> u16 {
        let lo = self.fetch(mem) as u16;
        let hi = self.fetch(mem) as u16;
        (hi << 8) | lo
    }

    /// Read a 16-bit word from an arbitrary address (with 6502 page-wrap bug for indirect).
    pub fn read_word(&self, mem: &mut dyn Memory, addr: u16) -> u16 {
        let lo = mem.read(addr) as u16;
        let hi = mem.read(addr.wrapping_add(1)) as u16;
        (hi << 8) | lo
    }

    /// Read a 16-bit word with the 6502 indirect JMP bug:
    /// if the low byte of `addr` is 0xFF, the high byte wraps within the page.
    pub fn read_word_bug(&self, mem: &mut dyn Memory, addr: u16) -> u16 {
        let lo = mem.read(addr) as u16;
        let hi_addr = (addr & 0xFF00) | ((addr.wrapping_add(1)) & 0x00FF);
        let hi = mem.read(hi_addr) as u16;
        (hi << 8) | lo
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockMemory {
        ram: [u8; 65536],
    }

    impl MockMemory {
        fn new() -> Self {
            Self { ram: [0; 65536] }
        }
    }

    impl Memory for MockMemory {
        fn read(&mut self, addr: u16) -> u8 {
            self.ram[addr as usize]
        }
        fn write(&mut self, addr: u16, val: u8) {
            self.ram[addr as usize] = val;
        }
    }

    #[test]
    fn test_reset_reads_vector() {
        let mut cpu = Cpu::new();
        let mut mem = MockMemory::new();
        mem.ram[0xFFFC] = 0x00;
        mem.ram[0xFFFD] = 0x10;
        cpu.reset(&mut mem);
        assert_eq!(cpu.pc, 0x1000);
        assert_eq!(cpu.sp, 0xFD);
        assert!(cpu.status.contains(StatusFlags::I));
        assert!(cpu.status.contains(StatusFlags::U));
    }

    #[test]
    fn test_stack_push_pull() {
        let mut cpu = Cpu::new();
        let mut mem = MockMemory::new();
        cpu.push(&mut mem, 0x42);
        assert_eq!(cpu.sp, 0xFC);
        let val = cpu.pull(&mut mem);
        assert_eq!(val, 0x42);
        assert_eq!(cpu.sp, 0xFD);
    }

    #[test]
    fn test_stack_word() {
        let mut cpu = Cpu::new();
        let mut mem = MockMemory::new();
        cpu.push_word(&mut mem, 0xABCD);
        let val = cpu.pull_word(&mut mem);
        assert_eq!(val, 0xABCD);
    }

    #[test]
    fn test_lda_immediate() {
        let mut cpu = Cpu::new();
        let mut mem = MockMemory::new();
        // LDA #$42
        mem.ram[0x1000] = 0xA9;
        mem.ram[0x1001] = 0x42;
        mem.ram[0xFFFC] = 0x00;
        mem.ram[0xFFFD] = 0x10;
        cpu.reset(&mut mem);
        let cycles = cpu.step(&mut mem);
        assert_eq!(cpu.a, 0x42);
        assert_eq!(cpu.pc, 0x1002);
        assert!(!cpu.status.contains(StatusFlags::Z));
        assert!(!cpu.status.contains(StatusFlags::N));
        assert_eq!(cycles, 2);
    }

    #[test]
    fn test_lda_zero_flag() {
        let mut cpu = Cpu::new();
        let mut mem = MockMemory::new();
        // LDA #$00
        mem.ram[0x1000] = 0xA9;
        mem.ram[0x1001] = 0x00;
        mem.ram[0xFFFC] = 0x00;
        mem.ram[0xFFFD] = 0x10;
        cpu.reset(&mut mem);
        cpu.step(&mut mem);
        assert_eq!(cpu.a, 0x00);
        assert!(cpu.status.contains(StatusFlags::Z));
    }

    #[test]
    fn test_adc_with_carry() {
        let mut cpu = Cpu::new();
        let mut mem = MockMemory::new();
        // SEC; ADC #$01 (with A=0xFF)
        mem.ram[0x1000] = 0x38; // SEC
        mem.ram[0x1001] = 0xA9; // LDA #$FF
        mem.ram[0x1002] = 0xFF;
        mem.ram[0x1003] = 0x69; // ADC #$01
        mem.ram[0x1004] = 0x01;
        mem.ram[0xFFFC] = 0x00;
        mem.ram[0xFFFD] = 0x10;
        cpu.reset(&mut mem);
        cpu.step(&mut mem); // SEC
        cpu.step(&mut mem); // LDA #$FF
        cpu.step(&mut mem); // ADC #$01
        // 0xFF + 0x01 + 1(carry) = 0x101, A = 0x01, C = 1
        assert_eq!(cpu.a, 0x01);
        assert!(cpu.status.contains(StatusFlags::C));
        assert!(!cpu.status.contains(StatusFlags::Z));
    }

    #[test]
    fn test_branch_taken_and_not_taken() {
        let mut cpu = Cpu::new();
        let mut mem = MockMemory::new();
        // BEQ +$02 (not taken since Z=0 after LDA #$01)
        mem.ram[0x1000] = 0xA9; // LDA #$01
        mem.ram[0x1001] = 0x01;
        mem.ram[0x1002] = 0xF0; // BEQ +$02
        mem.ram[0x1003] = 0x02;
        mem.ram[0xFFFC] = 0x00;
        mem.ram[0xFFFD] = 0x10;
        cpu.reset(&mut mem);
        cpu.step(&mut mem); // LDA
        let cycles = cpu.step(&mut mem); // BEQ (not taken)
        assert_eq!(cpu.pc, 0x1004); // fell through
        assert_eq!(cycles, 2);

        // Now set Z flag and branch
        // LDA #$00; BEQ +$02
        mem.ram[0x1004] = 0xA9;
        mem.ram[0x1005] = 0x00;
        mem.ram[0x1006] = 0xF0;
        mem.ram[0x1007] = 0x02;
        cpu.step(&mut mem); // LDA #$00
        let cycles = cpu.step(&mut mem); // BEQ (taken)
        assert_eq!(cpu.pc, 0x100A); // 0x1008 + 0x02
        assert_eq!(cycles, 3); // +1 for taken
    }

    #[test]
    fn test_jsr_rts_roundtrip() {
        let mut cpu = Cpu::new();
        let mut mem = MockMemory::new();
        // JSR $2000; ... at $2000: RTS
        mem.ram[0x1000] = 0x20; // JSR $2000
        mem.ram[0x1001] = 0x00;
        mem.ram[0x1002] = 0x20;
        mem.ram[0x2000] = 0x60; // RTS
        mem.ram[0xFFFC] = 0x00;
        mem.ram[0xFFFD] = 0x10;
        cpu.reset(&mut mem);
        cpu.step(&mut mem); // JSR
        assert_eq!(cpu.pc, 0x2000);
        cpu.step(&mut mem); // RTS
        assert_eq!(cpu.pc, 0x1003);
    }

    #[test]
    fn test_pha_pla() {
        let mut cpu = Cpu::new();
        let mut mem = MockMemory::new();
        mem.ram[0x1000] = 0xA9; // LDA #$55
        mem.ram[0x1001] = 0x55;
        mem.ram[0x1002] = 0x48; // PHA
        mem.ram[0x1003] = 0xA9; // LDA #$00
        mem.ram[0x1004] = 0x00;
        mem.ram[0x1005] = 0x68; // PLA
        mem.ram[0xFFFC] = 0x00;
        mem.ram[0xFFFD] = 0x10;
        cpu.reset(&mut mem);
        cpu.step(&mut mem); // LDA #$55
        cpu.step(&mut mem); // PHA
        cpu.step(&mut mem); // LDA #$00
        assert_eq!(cpu.a, 0x00);
        cpu.step(&mut mem); // PLA
        assert_eq!(cpu.a, 0x55);
        assert!(!cpu.status.contains(StatusFlags::Z));
        assert!(!cpu.status.contains(StatusFlags::N));
    }
}
