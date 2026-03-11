use super::opcodes::{AddressingMode, Instruction, OPCODE_TABLE};
use super::{Cpu, Memory, StatusFlags};

impl Cpu {
    /// Execute one instruction. Returns the number of cycles consumed.
    pub fn step(&mut self, mem: &mut dyn Memory) -> u8 {
        let opcode = self.fetch(mem);

        let entry = match &OPCODE_TABLE[opcode as usize] {
            Some(e) => e,
            None => {
                // Illegal opcode: treat as NOP (1 byte, 2 cycles)
                return 2;
            }
        };

        let instruction = entry.instruction;
        let mode = entry.mode;
        let base_cycles = entry.cycles;
        let mut extra_cycles: u8 = 0;

        // Resolve the operand address (if applicable).
        let addr = self.resolve_address(mode, mem, &mut extra_cycles);

        match instruction {
            // --- Load/Store ---
            Instruction::LDA => {
                self.a = self.read_operand(addr, mode, mem);
                self.update_nz(self.a);
            }
            Instruction::LDX => {
                self.x = self.read_operand(addr, mode, mem);
                self.update_nz(self.x);
            }
            Instruction::LDY => {
                self.y = self.read_operand(addr, mode, mem);
                self.update_nz(self.y);
            }
            Instruction::STA => {
                mem.write(addr, self.a);
                extra_cycles = 0; // stores don't have page-cross penalty
            }
            Instruction::STX => {
                mem.write(addr, self.x);
            }
            Instruction::STY => {
                mem.write(addr, self.y);
            }

            // --- Arithmetic ---
            Instruction::ADC => {
                let operand = self.read_operand(addr, mode, mem);
                self.adc(operand);
            }
            Instruction::SBC => {
                let operand = self.read_operand(addr, mode, mem);
                self.sbc(operand);
            }

            // --- Compare ---
            Instruction::CMP => {
                let operand = self.read_operand(addr, mode, mem);
                self.compare(self.a, operand);
            }
            Instruction::CPX => {
                let operand = self.read_operand(addr, mode, mem);
                self.compare(self.x, operand);
            }
            Instruction::CPY => {
                let operand = self.read_operand(addr, mode, mem);
                self.compare(self.y, operand);
            }

            // --- Logic ---
            Instruction::AND => {
                self.a &= self.read_operand(addr, mode, mem);
                self.update_nz(self.a);
            }
            Instruction::ORA => {
                self.a |= self.read_operand(addr, mode, mem);
                self.update_nz(self.a);
            }
            Instruction::EOR => {
                self.a ^= self.read_operand(addr, mode, mem);
                self.update_nz(self.a);
            }
            Instruction::BIT => {
                let operand = self.read_operand(addr, mode, mem);
                self.status.set(StatusFlags::Z, (self.a & operand) == 0);
                self.status.set(StatusFlags::V, operand & 0x40 != 0);
                self.status.set(StatusFlags::N, operand & 0x80 != 0);
            }

            // --- Shifts and Rotates ---
            Instruction::ASL => {
                if mode == AddressingMode::Accumulator {
                    let old = self.a;
                    self.a = old << 1;
                    self.status.set(StatusFlags::C, old & 0x80 != 0);
                    self.update_nz(self.a);
                } else {
                    let val = mem.read(addr);
                    let result = val << 1;
                    self.status.set(StatusFlags::C, val & 0x80 != 0);
                    mem.write(addr, result);
                    self.update_nz(result);
                }
                extra_cycles = 0;
            }
            Instruction::LSR => {
                if mode == AddressingMode::Accumulator {
                    let old = self.a;
                    self.a = old >> 1;
                    self.status.set(StatusFlags::C, old & 0x01 != 0);
                    self.update_nz(self.a);
                } else {
                    let val = mem.read(addr);
                    let result = val >> 1;
                    self.status.set(StatusFlags::C, val & 0x01 != 0);
                    mem.write(addr, result);
                    self.update_nz(result);
                }
                extra_cycles = 0;
            }
            Instruction::ROL => {
                let carry_in = if self.status.contains(StatusFlags::C) { 1 } else { 0 };
                if mode == AddressingMode::Accumulator {
                    let old = self.a;
                    self.a = (old << 1) | carry_in;
                    self.status.set(StatusFlags::C, old & 0x80 != 0);
                    self.update_nz(self.a);
                } else {
                    let val = mem.read(addr);
                    let result = (val << 1) | carry_in;
                    self.status.set(StatusFlags::C, val & 0x80 != 0);
                    mem.write(addr, result);
                    self.update_nz(result);
                }
                extra_cycles = 0;
            }
            Instruction::ROR => {
                let carry_in = if self.status.contains(StatusFlags::C) { 0x80 } else { 0 };
                if mode == AddressingMode::Accumulator {
                    let old = self.a;
                    self.a = (old >> 1) | carry_in;
                    self.status.set(StatusFlags::C, old & 0x01 != 0);
                    self.update_nz(self.a);
                } else {
                    let val = mem.read(addr);
                    let result = (val >> 1) | carry_in;
                    self.status.set(StatusFlags::C, val & 0x01 != 0);
                    mem.write(addr, result);
                    self.update_nz(result);
                }
                extra_cycles = 0;
            }

            // --- Increment/Decrement ---
            Instruction::INC => {
                let val = mem.read(addr).wrapping_add(1);
                mem.write(addr, val);
                self.update_nz(val);
                extra_cycles = 0;
            }
            Instruction::DEC => {
                let val = mem.read(addr).wrapping_sub(1);
                mem.write(addr, val);
                self.update_nz(val);
                extra_cycles = 0;
            }
            Instruction::INX => {
                self.x = self.x.wrapping_add(1);
                self.update_nz(self.x);
            }
            Instruction::DEX => {
                self.x = self.x.wrapping_sub(1);
                self.update_nz(self.x);
            }
            Instruction::INY => {
                self.y = self.y.wrapping_add(1);
                self.update_nz(self.y);
            }
            Instruction::DEY => {
                self.y = self.y.wrapping_sub(1);
                self.update_nz(self.y);
            }

            // --- Branches ---
            Instruction::BCC => {
                extra_cycles = self.branch_if(!self.status.contains(StatusFlags::C), addr);
            }
            Instruction::BCS => {
                extra_cycles = self.branch_if(self.status.contains(StatusFlags::C), addr);
            }
            Instruction::BEQ => {
                extra_cycles = self.branch_if(self.status.contains(StatusFlags::Z), addr);
            }
            Instruction::BNE => {
                extra_cycles = self.branch_if(!self.status.contains(StatusFlags::Z), addr);
            }
            Instruction::BMI => {
                extra_cycles = self.branch_if(self.status.contains(StatusFlags::N), addr);
            }
            Instruction::BPL => {
                extra_cycles = self.branch_if(!self.status.contains(StatusFlags::N), addr);
            }
            Instruction::BVC => {
                extra_cycles = self.branch_if(!self.status.contains(StatusFlags::V), addr);
            }
            Instruction::BVS => {
                extra_cycles = self.branch_if(self.status.contains(StatusFlags::V), addr);
            }

            // --- Jumps/Calls ---
            Instruction::JMP => {
                self.pc = addr;
            }
            Instruction::JSR => {
                // JSR pushes the address of the last byte of the JSR instruction (PC - 1)
                let ret = self.pc.wrapping_sub(1);
                self.push_word(mem, ret);
                self.pc = addr;
            }
            Instruction::RTS => {
                let ret = self.pull_word(mem);
                self.pc = ret.wrapping_add(1);
            }
            Instruction::RTI => {
                let status = self.pull(mem);
                self.status = StatusFlags::from_bits_truncate(status) | StatusFlags::U;
                self.status.remove(StatusFlags::B);
                self.pc = self.pull_word(mem);
            }

            // --- Stack ---
            Instruction::PHA => {
                let a = self.a;
                self.push(mem, a);
            }
            Instruction::PHP => {
                // PHP pushes status with B and U bits set
                let val = self.status.bits() | StatusFlags::B.bits() | StatusFlags::U.bits();
                self.push(mem, val);
            }
            Instruction::PLA => {
                self.a = self.pull(mem);
                self.update_nz(self.a);
            }
            Instruction::PLP => {
                let val = self.pull(mem);
                self.status = StatusFlags::from_bits_truncate(val) | StatusFlags::U;
                self.status.remove(StatusFlags::B);
            }

            // --- Flag operations ---
            Instruction::CLC => self.status.remove(StatusFlags::C),
            Instruction::SEC => self.status.insert(StatusFlags::C),
            Instruction::CLI => self.status.remove(StatusFlags::I),
            Instruction::SEI => self.status.insert(StatusFlags::I),
            Instruction::CLD => self.status.remove(StatusFlags::D),
            Instruction::SED => self.status.insert(StatusFlags::D),
            Instruction::CLV => self.status.remove(StatusFlags::V),

            // --- Transfer ---
            Instruction::TAX => {
                self.x = self.a;
                self.update_nz(self.x);
            }
            Instruction::TAY => {
                self.y = self.a;
                self.update_nz(self.y);
            }
            Instruction::TXA => {
                self.a = self.x;
                self.update_nz(self.a);
            }
            Instruction::TYA => {
                self.a = self.y;
                self.update_nz(self.a);
            }
            Instruction::TSX => {
                self.x = self.sp;
                self.update_nz(self.x);
            }
            Instruction::TXS => {
                self.sp = self.x;
                // TXS does NOT affect flags
            }

            // --- Misc ---
            Instruction::BRK => {
                self.pc = self.pc.wrapping_add(1); // BRK skips one byte (padding)
                let pc = self.pc;
                self.push_word(mem, pc);
                let status = self.status.bits() | StatusFlags::B.bits() | StatusFlags::U.bits();
                self.push(mem, status);
                self.status.insert(StatusFlags::I);
                let lo = mem.read(0xFFFE) as u16;
                let hi = mem.read(0xFFFF) as u16;
                self.pc = (hi << 8) | lo;
            }
            Instruction::NOP => {}
        }

        base_cycles + extra_cycles
    }

    /// Resolve the effective address for the given addressing mode.
    /// Sets `extra_cycles` for page-crossing penalties where applicable.
    fn resolve_address(
        &mut self,
        mode: AddressingMode,
        mem: &mut dyn Memory,
        extra_cycles: &mut u8,
    ) -> u16 {
        match mode {
            AddressingMode::Implicit | AddressingMode::Accumulator => 0,

            AddressingMode::Immediate => {
                let addr = self.pc;
                self.pc = self.pc.wrapping_add(1);
                addr
            }

            AddressingMode::ZeroPage => self.fetch(mem) as u16,

            AddressingMode::ZeroPageX => {
                let base = self.fetch(mem);
                base.wrapping_add(self.x) as u16
            }

            AddressingMode::ZeroPageY => {
                let base = self.fetch(mem);
                base.wrapping_add(self.y) as u16
            }

            AddressingMode::Absolute => self.fetch_word(mem),

            AddressingMode::AbsoluteX => {
                let base = self.fetch_word(mem);
                let addr = base.wrapping_add(self.x as u16);
                if pages_differ(base, addr) {
                    *extra_cycles = 1;
                }
                addr
            }

            AddressingMode::AbsoluteY => {
                let base = self.fetch_word(mem);
                let addr = base.wrapping_add(self.y as u16);
                if pages_differ(base, addr) {
                    *extra_cycles = 1;
                }
                addr
            }

            AddressingMode::Indirect => {
                let ptr = self.fetch_word(mem);
                self.read_word_bug(mem, ptr)
            }

            AddressingMode::IndirectX => {
                let base = self.fetch(mem);
                let ptr = base.wrapping_add(self.x) as u16;
                let lo = mem.read(ptr) as u16;
                let hi = mem.read(ptr.wrapping_add(1) & 0xFF) as u16;
                (hi << 8) | lo
            }

            AddressingMode::IndirectY => {
                let ptr = self.fetch(mem) as u16;
                let lo = mem.read(ptr) as u16;
                let hi = mem.read((ptr + 1) & 0xFF) as u16;
                let base = (hi << 8) | lo;
                let addr = base.wrapping_add(self.y as u16);
                if pages_differ(base, addr) {
                    *extra_cycles = 1;
                }
                addr
            }

            AddressingMode::Relative => {
                let offset = self.fetch(mem) as i8;
                self.pc.wrapping_add(offset as u16)
            }
        }
    }

    /// Read the operand value based on addressing mode.
    /// For Immediate mode, reads from the address (which is where the immediate byte lives).
    fn read_operand(&self, addr: u16, mode: AddressingMode, mem: &mut dyn Memory) -> u8 {
        match mode {
            AddressingMode::Accumulator => self.a,
            _ => mem.read(addr),
        }
    }

    /// ADC - Add with Carry (binary mode only, no BCD for now).
    fn adc(&mut self, operand: u8) {
        let carry = if self.status.contains(StatusFlags::C) { 1u16 } else { 0 };
        let sum = self.a as u16 + operand as u16 + carry;
        let result = sum as u8;

        self.status.set(StatusFlags::C, sum > 0xFF);
        // Overflow: set if sign of result differs from both inputs
        self.status.set(
            StatusFlags::V,
            (self.a ^ result) & (operand ^ result) & 0x80 != 0,
        );
        self.a = result;
        self.update_nz(self.a);
    }

    /// SBC - Subtract with Carry (binary mode only).
    fn sbc(&mut self, operand: u8) {
        // SBC is equivalent to ADC with the operand complemented
        self.adc(!operand);
    }

    /// Compare register value with operand.
    fn compare(&mut self, reg: u8, operand: u8) {
        let result = reg.wrapping_sub(operand);
        self.status.set(StatusFlags::C, reg >= operand);
        self.update_nz(result);
    }

    /// Conditionally branch. Returns extra cycles (0 if not taken, 1 if taken same page, 2 if page cross).
    fn branch_if(&mut self, condition: bool, target: u16) -> u8 {
        if condition {
            let extra = if pages_differ(self.pc, target) { 2 } else { 1 };
            self.pc = target;
            extra
        } else {
            0
        }
    }
}

fn pages_differ(a: u16, b: u16) -> bool {
    (a & 0xFF00) != (b & 0xFF00)
}
