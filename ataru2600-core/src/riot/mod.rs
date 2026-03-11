pub struct Riot {
    ram: [u8; 128],
    timer: u8,
    prescaler_count: u32,
    prescaler_reload: u32,
    /// True once the timer has underflowed; the timer then decrements every
    /// CPU cycle regardless of the prescaler.  This flag is NOT cleared by
    /// reading INTIM — only a new timer-load resets it.
    free_running: bool,
    /// TIMINT bit 7: set on underflow, cleared when INTIM (0x04) is read.
    /// Independent of free_running so that the free-run continues even after
    /// the CPU acknowledges the interrupt by reading INTIM.
    interrupt_flag: bool,
    swcha: u8,
    swchb: u8,
}

impl Riot {
    pub fn new() -> Self {
        Self {
            ram: [0; 128],
            timer: 0,
            prescaler_count: 1024,
            prescaler_reload: 1024,
            free_running: false,
            interrupt_flag: false,
            swcha: 0xFF,
            swchb: 0x0B,
        }
    }

    pub fn read_ram(&self, addr: u8) -> u8 {
        self.ram[(addr & 0x7F) as usize]
    }

    pub fn write_ram(&mut self, addr: u8, val: u8) {
        self.ram[(addr & 0x7F) as usize] = val;
    }

    pub fn read_reg(&mut self, addr: u8) -> u8 {
        match addr & 0x1F {
            0x00 => self.swcha,
            0x02 => self.swchb,
            0x04 => {
                // Reading INTIM clears the interrupt flag but does NOT stop
                // free-running.  The timer keeps decrementing at 1/cycle.
                self.interrupt_flag = false;
                self.timer
            }
            0x05 => {
                // TIMINT: bit 7 = timer interrupt flag.
                // Reading TIMINT does not clear the flag (only INTIM reads do).
                if self.interrupt_flag { 0x80 } else { 0x00 }
            }
            _ => 0,
        }
    }

    pub fn set_swcha(&mut self, val: u8) {
        self.swcha = val;
    }

    pub fn set_swchb(&mut self, val: u8) {
        self.swchb = val;
    }

    pub fn write_reg(&mut self, addr: u8, val: u8) {
        match addr & 0x1F {
            0x14 => self.load_timer(val, 1),
            0x15 => self.load_timer(val, 8),
            0x16 => self.load_timer(val, 64),
            0x17 => self.load_timer(val, 1024),
            _ => {}
        }
    }

    fn load_timer(&mut self, val: u8, prescaler: u32) {
        self.timer = val;
        self.prescaler_reload = prescaler;
        self.prescaler_count = prescaler;
        self.free_running = false;
        self.interrupt_flag = false;
    }

    pub fn tick(&mut self, cycles: u8) {
        for _ in 0..cycles {
            if self.free_running {
                self.timer = self.timer.wrapping_sub(1);
            } else {
                self.prescaler_count -= 1;
                if self.prescaler_count == 0 {
                    if self.timer == 0 {
                        self.free_running = true;
                        self.interrupt_flag = true;
                        self.timer = 0xFF;
                        self.prescaler_count = 1;
                    } else {
                        self.timer -= 1;
                        self.prescaler_count = self.prescaler_reload;
                    }
                }
            }
        }
    }
}

impl Default for Riot {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timer_load_and_readback() {
        let mut riot = Riot::new();
        riot.write_reg(0x14, 0x42); // TIM1T
        assert_eq!(riot.read_reg(0x04), 0x42);
    }

    #[test]
    fn timer_countdown_prescaler_1() {
        let mut riot = Riot::new();
        riot.write_reg(0x14, 3); // TIM1T, value=3
        riot.tick(1);
        assert_eq!(riot.read_reg(0x04), 2);
        riot.tick(1);
        assert_eq!(riot.read_reg(0x04), 1);
        riot.tick(1);
        assert_eq!(riot.read_reg(0x04), 0);
    }

    #[test]
    fn timer_countdown_prescaler_8() {
        let mut riot = Riot::new();
        riot.write_reg(0x15, 2); // TIM8T, value=2
        riot.tick(8);
        assert_eq!(riot.read_reg(0x04), 1);
        riot.tick(8);
        assert_eq!(riot.read_reg(0x04), 0);
    }

    #[test]
    fn underflow_flag_set() {
        let mut riot = Riot::new();
        riot.write_reg(0x14, 1); // TIM1T, value=1
        // After 1 tick: timer=0
        riot.tick(1);
        assert_eq!(riot.read_reg(0x05), 0x00); // not yet underflowed
        // After 1 more tick: timer wraps past 0 → underflow
        riot.tick(1);
        assert_eq!(riot.read_reg(0x05), 0x80);
    }

    #[test]
    fn post_underflow_freerun() {
        let mut riot = Riot::new();
        riot.write_reg(0x14, 0); // TIM1T, value=0
        // 1 tick: timer wraps past 0, free_running set, timer=0xFF
        riot.tick(1);
        assert!(riot.free_running);
        assert_eq!(riot.timer, 0xFF);
        // Each subsequent tick decrements at 1-cycle rate
        riot.tick(1);
        assert_eq!(riot.timer, 0xFE);
        riot.tick(3);
        assert_eq!(riot.timer, 0xFB);
    }

    /// Reading INTIM must NOT stop the timer free-run.
    /// Previously the single `underflow` field was cleared by INTIM reads,
    /// which halted the free-run countdown — this test catches that regression.
    #[test]
    fn intim_read_does_not_stop_freerun() {
        let mut riot = Riot::new();
        riot.write_reg(0x14, 0); // TIM1T, value=0
        riot.tick(1); // underflow: free_running=true, timer=0xFF
        assert_eq!(riot.read_reg(0x04), 0xFF); // INTIM read — clears interrupt_flag only
        riot.tick(1);
        assert_eq!(riot.read_reg(0x04), 0xFE); // free-run still active
        riot.tick(2);
        assert_eq!(riot.read_reg(0x04), 0xFC); // still counting down
    }

    #[test]
    fn swcha_default_is_0xff() {
        let riot = Riot::new();
        assert_eq!(riot.swcha, 0xFF);
    }

    #[test]
    fn swchb_default_has_bits_0_1_high() {
        let riot = Riot::new();
        assert!(riot.swchb & 0x01 != 0, "reset bit should be high");
        assert!(riot.swchb & 0x02 != 0, "select bit should be high");
    }

    #[test]
    fn set_swcha_readback() {
        let mut riot = Riot::new();
        riot.set_swcha(0xEF);
        assert_eq!(riot.read_reg(0x00), 0xEF);
    }

    #[test]
    fn set_swchb_readback() {
        let mut riot = Riot::new();
        riot.set_swchb(0x09);
        assert_eq!(riot.read_reg(0x02), 0x09);
    }

    #[test]
    fn reading_intim_clears_interrupt_flag() {
        let mut riot = Riot::new();
        riot.write_reg(0x14, 0);
        riot.tick(1); // underflow → interrupt_flag=true, free_running=true
        assert_eq!(riot.read_reg(0x05), 0x80); // TIMINT shows flag set
        let _ = riot.read_reg(0x04); // reading INTIM clears interrupt_flag
        assert_eq!(riot.read_reg(0x05), 0x00); // flag now clear
        // free-run must still be active despite interrupt_flag being cleared
        assert!(riot.free_running);
    }
}
