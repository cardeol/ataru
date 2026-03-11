pub const WIDTH: usize = 160;
pub const HEIGHT: usize = 220;

const VISIBLE_START: u16 = 40;
const VISIBLE_END: u16 = VISIBLE_START + HEIGHT as u16; // 232

pub struct Tia {
    write_regs: [u8; 64],
    color_clock: u16,
    scanline: u16,
    wsync_halt: bool,
    vsync: bool,
    vblank: bool,
    frame_ready: bool,

    // Framebuffer: 160 wide × 192 visible scanlines, 7-bit Atari color indices
    framebuffer: [u8; WIDTH * HEIGHT],

    // Object horizontal positions (0-159 visible range)
    player0_x: u8,
    player1_x: u8,
    missile0_x: u8,
    missile1_x: u8,
    ball_x: u8,

    // Vertical delay double-buffering.
    // *_current holds the value active during rendering.
    // *_old holds the previous value selected when VDELPx/VDELBL is set.
    // *_pending holds a write queued for the start of the next tick() so that
    // the TIA's 1-color-clock pipeline delay is approximated at instruction
    // granularity (the new value takes effect from the next instruction onward,
    // not retroactively for the clocks already rendered this instruction).
    grp0_current: u8,
    grp1_current: u8,
    grp0_old: u8,
    grp1_old: u8,
    enabl_current: bool,
    enabl_old: bool,
    grp0_pending: Option<u8>,
    grp1_pending: Option<u8>,
    enabl_pending: Option<bool>,

    // Input ports (fire buttons)
    inpt4: u8,
    inpt5: u8,

    // Collision latches: CXM0P, CXM1P, CXP0FB, CXP1FB, CXM0FB, CXM1FB, CXBLPF, CXPPMM
    cx_regs: [u8; 8],
}

impl Tia {
    pub fn new() -> Self {
        Self {
            write_regs: [0; 64],
            color_clock: 0,
            scanline: 0,
            wsync_halt: false,
            vsync: false,
            vblank: false,
            frame_ready: false,
            framebuffer: [0; WIDTH * HEIGHT],
            player0_x: 0,
            player1_x: 0,
            missile0_x: 0,
            missile1_x: 0,
            ball_x: 0,
            grp0_current: 0,
            grp1_current: 0,
            grp0_old: 0,
            grp1_old: 0,
            enabl_current: false,
            enabl_old: false,
            grp0_pending: None,
            grp1_pending: None,
            enabl_pending: None,
            inpt4: 0x80,
            inpt5: 0x80,
            cx_regs: [0; 8],
        }
    }

    pub fn read(&mut self, addr: u8) -> u8 {
        match addr & 0x0F {
            0x00..=0x07 => self.cx_regs[(addr & 0x07) as usize],
            0x0C => self.inpt4,
            0x0D => self.inpt5,
            _ => 0,
        }
    }

    pub fn set_inpt4(&mut self, pressed: bool) {
        self.inpt4 = if pressed { 0x00 } else { 0x80 };
    }

    pub fn set_inpt5(&mut self, pressed: bool) {
        self.inpt5 = if pressed { 0x00 } else { 0x80 };
    }

    pub fn write(&mut self, addr: u8, val: u8) {
        let addr = addr & 0x3F;
        self.write_regs[addr as usize] = val;

        match addr {
            0x00 => {
                // VSYNC: bit 1 controls vsync signal
                let was_on = self.vsync;
                self.vsync = val & 0x02 != 0;
                if !was_on && self.vsync {
                    // Rising edge: game signals a new frame is starting.
                    // The previous frame (visible area + overscan) is complete.
                    self.frame_ready = true;
                }
                if was_on && !self.vsync {
                    // Falling edge: reset scanline counter so the new frame's
                    // visible lines map to the correct framebuffer rows.
                    self.scanline = 0;
                }
            }
            0x01 => {
                // VBLANK: bit 1 controls vertical blank
                self.vblank = val & 0x02 != 0;
            }
            0x02 => {
                // WSYNC: halt CPU until end of scanline
                self.wsync_halt = true;
            }
            0x10 => {
                // RESP0: reset player 0 X position
                self.player0_x = self.position_from_clock();
            }
            0x11 => {
                // RESP1: reset player 1 X position
                self.player1_x = self.position_from_clock();
            }
            0x12 => {
                // RESM0: reset missile 0 X position
                self.missile0_x = self.position_from_clock();
            }
            0x13 => {
                // RESM1: reset missile 1 X position
                self.missile1_x = self.position_from_clock();
            }
            0x14 => {
                // RESBL: reset ball X position
                self.ball_x = self.position_from_clock();
            }
            0x1B => {
                // GRP0: latch shadow, queue new value for next tick (1-clock delay).
                // No cross-coupling: GRP0 write does not affect GRP1's shadow.
                self.grp0_old = self.grp0_current;
                self.grp0_pending = Some(val);
            }
            0x1C => {
                // GRP1: latch shadow, queue new value for next tick (1-clock delay).
                // Cross-coupling: writing GRP1 also latches GRP0's current value
                // into grp0_old so that VDELP0 sees the most recent GRP0 data.
                // (Real hardware: STR GRP1 copies GRP0 to the GRP0 delay latch.)
                self.grp1_old = self.grp1_current;
                self.grp0_old = self.grp0_current; // cross-coupling
                self.grp1_pending = Some(val);
            }
            0x1F => {
                // ENABL: latch shadow, queue new value for next tick (1-clock delay).
                // Cross-coupling: writing ENABL also latches GRP1's current value
                // into grp1_old so that VDELP1 sees the most recent GRP1 data.
                // (Real hardware: STR ENABL copies GRP1 to the GRP1 delay latch.)
                self.enabl_old = self.enabl_current;
                self.grp1_old = self.grp1_current; // cross-coupling
                self.enabl_pending = Some(val & 0x02 != 0);
            }
            0x28 => {
                // RESMP0: lock missile 0 to player 0 center
                if val & 0x02 != 0 {
                    self.missile0_x = self.player0_x.wrapping_add(4);
                }
            }
            0x29 => {
                // RESMP1: lock missile 1 to player 1 center
                if val & 0x02 != 0 {
                    self.missile1_x = self.player1_x.wrapping_add(4);
                }
            }
            0x2A => {
                // HMOVE: apply horizontal motion to all objects
                self.apply_hmove();
            }
            0x2B => {
                // HMCLR: clear all HM registers
                for reg in 0x20..=0x24 {
                    self.write_regs[reg] = 0;
                }
            }
            0x2C => {
                // CXCLR: clear all collision latches
                self.cx_regs = [0; 8];
            }
            _ => {}
        }
    }

    /// Advance the TIA by the given number of CPU cycles.
    /// Returns extra CPU-cycle stall count consumed by WSYNC.
    pub fn tick(&mut self, cpu_cycles: u8) -> u8 {
        let clocks = cpu_cycles as u16 * 3;
        self.advance_clocks(clocks);

        let stall = if self.wsync_halt {
            self.wsync_halt = false;
            // If color_clock is 0 the instruction already crossed a scanline
            // boundary — no additional stall needed.
            if self.color_clock > 0 {
                let remaining = 228 - self.color_clock;
                let stall = remaining.div_ceil(3);
                self.advance_clocks(remaining);
                stall as u8
            } else {
                0
            }
        } else {
            0
        };

        // Flush pending GRP0/GRP1/ENABL writes at the END of the tick.
        // Real TIA hardware applies these 1 color-clock after the write.  At
        // instruction granularity we approximate that as: the color clocks
        // rendered during the write instruction still see the OLD value; the
        // new value becomes visible from the very next instruction onward.
        if let Some(v) = self.grp0_pending.take() { self.grp0_current = v; }
        if let Some(v) = self.grp1_pending.take() { self.grp1_current = v; }
        if let Some(v) = self.enabl_pending.take() { self.enabl_current = v; }

        stall
    }

    /// Advance color clock by `clocks` ticks, rendering pixels and advancing
    /// scanlines incrementally. Register values visible to the renderer are
    /// exactly those written before this call — mid-scanline writes made by
    /// the CPU between two `tick()` calls are therefore captured at the
    /// correct pixel column rather than applied to the whole scanline.
    fn advance_clocks(&mut self, mut clocks: u16) {
        while clocks > 0 {
            let avail = (228 - self.color_clock).min(clocks);
            self.render_clock_range(self.color_clock, avail);
            self.color_clock += avail;
            clocks -= avail;

            if self.color_clock >= 228 {
                self.color_clock = 0;
                self.scanline += 1;
                if self.scanline >= 262 {
                    self.scanline = 0;
                    self.frame_ready = true;
                }
            }
        }
    }

    /// Render pixels (and detect collisions) for color clocks
    /// `[start, start + count)` on the current scanline.
    /// Clocks 0–67 are horizontal blank and produce no output.
    fn render_clock_range(&mut self, start: u16, count: u16) {
        let visible = self.scanline >= VISIBLE_START
            && self.scanline < VISIBLE_END
            && !self.vblank;
        let row_offset = if visible {
            Some((self.scanline - VISIBLE_START) as usize * WIDTH)
        } else {
            None
        };
        let colubk = self.write_regs[0x09];

        for i in 0..count {
            let clock = start + i;
            if clock < 68 {
                continue; // H-blank: no pixel, no collision
            }
            let x = (clock - 68) as u8;
            if x as usize >= WIDTH {
                break; // safety — can't happen within a 228-clock scanline
            }

            // Collision latches are sticky; hardware updates them every pixel
            // regardless of vblank or scanline visibility.
            self.detect_collisions(x);

            if let Some(off) = row_offset {
                let color = self.pixel_color(x, colubk);
                self.framebuffer[off + x as usize] = color;
            }
        }
    }

    /// Returns and clears the frame-ready flag.
    pub fn take_frame_ready(&mut self) -> bool {
        let ready = self.frame_ready;
        self.frame_ready = false;
        ready
    }

    pub fn framebuffer(&self) -> &[u8; WIDTH * HEIGHT] {
        &self.framebuffer
    }

    pub fn vsync(&self) -> bool {
        self.vsync
    }

    pub fn vblank(&self) -> bool {
        self.vblank
    }

    pub fn scanline(&self) -> u16 {
        self.scanline
    }

    pub fn color_clock(&self) -> u16 {
        self.color_clock
    }

    // --- Private helpers ---

    fn position_from_clock(&self) -> u8 {
        if self.color_clock >= 68 {
            ((self.color_clock - 68) % 160) as u8
        } else {
            0
        }
    }

    fn apply_hmove(&mut self) {
        self.player0_x = Self::apply_motion(self.player0_x, self.write_regs[0x20]);
        self.player1_x = Self::apply_motion(self.player1_x, self.write_regs[0x21]);
        self.missile0_x = Self::apply_motion(self.missile0_x, self.write_regs[0x22]);
        self.missile1_x = Self::apply_motion(self.missile1_x, self.write_regs[0x23]);
        self.ball_x = Self::apply_motion(self.ball_x, self.write_regs[0x24]);
    }

    fn apply_motion(pos: u8, hm_reg: u8) -> u8 {
        // Signed 4-bit value in bits 4-7. Positive HM = move left.
        let hm = (hm_reg as i8) >> 4;
        pos.wrapping_sub(hm as u8)
    }

    /// Update collision latches for pixel column x.
    /// Latches are sticky (OR-assigned) and cleared only by CXCLR.
    fn detect_collisions(&mut self, x: u8) {
        let p0 = self.player_pixel_p0(x);
        let p1 = self.player_pixel_p1(x);
        let m0 = self.missile_pixel_m0(x);
        let m1 = self.missile_pixel_m1(x);
        let bl = self.ball_pixel(x);
        let pf = self.playfield_pixel(x);

        // CXM0P  (0x00): bit7=M0∩P1, bit6=M0∩P0
        if m0 && p1 { self.cx_regs[0] |= 0x80; }
        if m0 && p0 { self.cx_regs[0] |= 0x40; }
        // CXM1P  (0x01): bit7=M1∩P0, bit6=M1∩P1
        if m1 && p0 { self.cx_regs[1] |= 0x80; }
        if m1 && p1 { self.cx_regs[1] |= 0x40; }
        // CXP0FB (0x02): bit7=P0∩PF, bit6=P0∩BL
        if p0 && pf { self.cx_regs[2] |= 0x80; }
        if p0 && bl { self.cx_regs[2] |= 0x40; }
        // CXP1FB (0x03): bit7=P1∩PF, bit6=P1∩BL
        if p1 && pf { self.cx_regs[3] |= 0x80; }
        if p1 && bl { self.cx_regs[3] |= 0x40; }
        // CXM0FB (0x04): bit7=M0∩PF, bit6=M0∩BL
        if m0 && pf { self.cx_regs[4] |= 0x80; }
        if m0 && bl { self.cx_regs[4] |= 0x40; }
        // CXM1FB (0x05): bit7=M1∩PF, bit6=M1∩BL
        if m1 && pf { self.cx_regs[5] |= 0x80; }
        if m1 && bl { self.cx_regs[5] |= 0x40; }
        // CXBLPF (0x06): bit7=BL∩PF (bit6 unused)
        if bl && pf { self.cx_regs[6] |= 0x80; }
        // CXPPMM (0x07): bit7=P0∩P1, bit6=M0∩M1
        if p0 && p1 { self.cx_regs[7] |= 0x80; }
        if m0 && m1 { self.cx_regs[7] |= 0x40; }
    }

    fn pixel_color(&self, x: u8, colubk: u8) -> u8 {
        let pf_priority = self.write_regs[0x0A] & 0x04 != 0;

        let pf = self.playfield_pixel(x);
        let bl = self.ball_pixel(x);
        let p0 = self.player_pixel_p0(x);
        let m0 = self.missile_pixel_m0(x);
        let p1 = self.player_pixel_p1(x);
        let m1 = self.missile_pixel_m1(x);

        let colup0 = self.write_regs[0x06];
        let colup1 = self.write_regs[0x07];
        let pf_color = self.playfield_color(x);

        if pf_priority {
            // PF/BL > P0/M0 > P1/M1 > BK
            if pf || bl {
                pf_color
            } else if p0 || m0 {
                colup0
            } else if p1 || m1 {
                colup1
            } else {
                colubk
            }
        } else {
            // P0/M0 > P1/M1 > PF/BL > BK
            if p0 || m0 {
                colup0
            } else if p1 || m1 {
                colup1
            } else if pf || bl {
                pf_color
            } else {
                colubk
            }
        }
    }

    fn playfield_pixel(&self, x: u8) -> bool {
        // Build 20-bit playfield from PF0 (bits 4-7), PF1 (bits 7→0), PF2 (bits 0→7)
        let pf0 = self.write_regs[0x0D];
        let pf1 = self.write_regs[0x0E];
        let pf2 = self.write_regs[0x0F];

        // Each PF bit covers 4 visible pixels, so pixel x maps to PF bit x/4
        let pf_index = if x < 80 {
            (x / 4) as usize
        } else {
            let right_index = ((x - 80) / 4) as usize;
            let reflect = self.write_regs[0x0A] & 0x01 != 0;
            if reflect {
                19 - right_index
            } else {
                right_index
            }
        };

        // PF bit layout (indices 0-19):
        // 0-3:   PF0 bits 4,5,6,7
        // 4-11:  PF1 bits 7,6,5,4,3,2,1,0
        // 12-19: PF2 bits 0,1,2,3,4,5,6,7
        if pf_index < 4 {
            (pf0 >> (4 + pf_index)) & 1 != 0
        } else if pf_index < 12 {
            (pf1 >> (7 - (pf_index - 4))) & 1 != 0
        } else {
            (pf2 >> (pf_index - 12)) & 1 != 0
        }
    }

    fn playfield_color(&self, x: u8) -> u8 {
        let score_mode = self.write_regs[0x0A] & 0x02 != 0;
        if score_mode {
            if x < 80 {
                self.write_regs[0x06] // COLUP0
            } else {
                self.write_regs[0x07] // COLUP1
            }
        } else {
            self.write_regs[0x08] // COLUPF
        }
    }

    fn player_pixel_p0(&self, x: u8) -> bool {
        let graphic = if self.write_regs[0x25] & 0x01 != 0 {
            self.grp0_old
        } else {
            self.grp0_current
        };
        let reflect = self.write_regs[0x0B] & 0x08 != 0;
        let nusiz = self.write_regs[0x04] & 0x07;
        Self::sprite_pixel_nusiz(x, self.player0_x, graphic, reflect, nusiz)
    }

    fn player_pixel_p1(&self, x: u8) -> bool {
        let graphic = if self.write_regs[0x26] & 0x01 != 0 {
            self.grp1_old
        } else {
            self.grp1_current
        };
        let reflect = self.write_regs[0x0C] & 0x08 != 0;
        let nusiz = self.write_regs[0x05] & 0x07;
        Self::sprite_pixel_nusiz(x, self.player1_x, graphic, reflect, nusiz)
    }

    /// NUSIZ copy offsets: positions of additional copies relative to sprite_x.
    /// Returns (slice of copy offsets, pixel width per graphic bit).
    fn nusiz_params(nusiz: u8) -> (&'static [u8], u8) {
        match nusiz {
            0 => (&[0], 1),             // one copy
            1 => (&[0, 16], 1),         // two copies, close
            2 => (&[0, 32], 1),         // two copies, medium
            3 => (&[0, 16, 32], 1),     // three copies, close
            4 => (&[0, 64], 1),         // two copies, wide
            5 => (&[0], 2),             // one copy, double-size
            6 => (&[0, 32, 64], 1),     // three copies, medium
            7 => (&[0], 4),             // one copy, quad-size
            _ => unreachable!(),
        }
    }

    fn sprite_pixel_nusiz(x: u8, sprite_x: u8, graphic: u8, reflect: bool, nusiz: u8) -> bool {
        if graphic == 0 {
            return false;
        }
        let (offsets, pixel_width) = Self::nusiz_params(nusiz);
        let sprite_width = 8 * pixel_width;
        for &copy_offset in offsets {
            let copy_x = sprite_x.wrapping_add(copy_offset);
            let offset = x.wrapping_sub(copy_x);
            if offset < sprite_width {
                let bit_pos = offset / pixel_width;
                let bit_index = if reflect { bit_pos } else { 7 - bit_pos };
                if (graphic >> bit_index) & 1 != 0 {
                    return true;
                }
            }
        }
        false
    }

    fn missile_pixel_m0(&self, x: u8) -> bool {
        let enabled = self.write_regs[0x1D] & 0x02 != 0;
        if !enabled {
            return false;
        }
        let nusiz = self.write_regs[0x04];
        // Bits 4-5: missile size (1, 2, 4, or 8 pixels)
        let size = 1u8 << ((nusiz >> 4) & 0x03);
        // Bits 0-2: same copy pattern as P0
        let (offsets, _) = Self::nusiz_params(nusiz & 0x07);
        for &copy_offset in offsets {
            let copy_x = self.missile0_x.wrapping_add(copy_offset);
            if x.wrapping_sub(copy_x) < size {
                return true;
            }
        }
        false
    }

    fn missile_pixel_m1(&self, x: u8) -> bool {
        let enabled = self.write_regs[0x1E] & 0x02 != 0;
        if !enabled {
            return false;
        }
        let nusiz = self.write_regs[0x05];
        // Bits 4-5: missile size; bits 0-2: same copy pattern as P1
        let size = 1u8 << ((nusiz >> 4) & 0x03);
        let (offsets, _) = Self::nusiz_params(nusiz & 0x07);
        for &copy_offset in offsets {
            let copy_x = self.missile1_x.wrapping_add(copy_offset);
            if x.wrapping_sub(copy_x) < size {
                return true;
            }
        }
        false
    }

    fn ball_pixel(&self, x: u8) -> bool {
        let enabled = if self.write_regs[0x27] & 0x01 != 0 {
            self.enabl_old
        } else {
            self.enabl_current
        };
        if !enabled {
            return false;
        }
        let ctrlpf = self.write_regs[0x0A];
        let size = 1u8 << ((ctrlpf >> 4) & 0x03);
        let offset = x.wrapping_sub(self.ball_x);
        offset < size
    }
}

impl Default for Tia {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Helper: create a TIA and advance to a visible scanline
    fn tia_at_visible_line(line: u16) -> Tia {
        let mut tia = Tia::new();
        tia.scanline = line;
        tia
    }

    // --- Existing tests ---

    #[test]
    fn scanline_advances_after_76_cpu_cycles() {
        let mut tia = Tia::new();
        tia.tick(76);
        assert_eq!(tia.scanline(), 1);
        assert_eq!(tia.color_clock(), 0);
    }

    #[test]
    fn wsync_returns_correct_stall_cycles() {
        let mut tia = Tia::new();
        tia.tick(20);
        assert_eq!(tia.color_clock(), 60);
        tia.write(0x02, 0x00);
        let stall = tia.tick(2);
        assert_eq!(stall, 54);
        assert_eq!(tia.color_clock(), 0);
    }

    #[test]
    fn frame_completes_after_262_scanlines() {
        let mut tia = Tia::new();
        for _ in 0..262 {
            tia.tick(76);
        }
        assert!(tia.take_frame_ready());
        assert_eq!(tia.scanline(), 0);
    }

    #[test]
    fn frame_ready_clears_after_take() {
        let mut tia = Tia::new();
        for _ in 0..262 {
            tia.tick(76);
        }
        assert!(tia.take_frame_ready());
        assert!(!tia.take_frame_ready());
    }

    #[test]
    fn vsync_rising_edge_signals_frame_ready() {
        let mut tia = Tia::new();
        // Advance a few scanlines without VSYNC
        for _ in 0..5 {
            tia.tick(76);
        }
        assert!(!tia.take_frame_ready(), "no frame ready before VSYNC");
        // VSYNC rising edge → frame_ready
        tia.write(0x00, 0x02);
        assert!(tia.take_frame_ready(), "VSYNC rising edge must signal frame ready");
        // VSYNC falling edge → scanline reset; no second frame_ready
        tia.write(0x00, 0x00);
        assert_eq!(tia.scanline(), 0, "scanline must reset on VSYNC falling edge");
        assert!(!tia.take_frame_ready(), "no extra frame_ready on falling edge");
    }

    #[test]
    fn vsync_off_resets_scanline() {
        let mut tia = Tia::new();
        for _ in 0..10 {
            tia.tick(76);
        }
        assert_eq!(tia.scanline(), 10);
        tia.write(0x00, 0x02);
        assert!(tia.vsync());
        tia.write(0x00, 0x00);
        assert!(!tia.vsync());
        assert_eq!(tia.scanline(), 0);
    }

    #[test]
    fn vblank_flag_stored_correctly() {
        let mut tia = Tia::new();
        assert!(!tia.vblank());
        tia.write(0x01, 0x02);
        assert!(tia.vblank());
        tia.write(0x01, 0x00);
        assert!(!tia.vblank());
    }

    // --- New rendering tests ---

    #[test]
    fn background_only_fills_framebuffer_row() {
        let mut tia = tia_at_visible_line(40);
        tia.write(0x09, 0x2A); // COLUBK = 0x2A
        // Trigger scanline render by ticking a full scanline
        tia.tick(76);
        let row = &tia.framebuffer[0..WIDTH];
        assert!(row.iter().all(|&c| c == 0x2A));
    }

    #[test]
    fn vblank_suppresses_rendering() {
        let mut tia = tia_at_visible_line(40);
        tia.write(0x09, 0xFF); // COLUBK
        tia.write(0x01, 0x02); // VBLANK on
        tia.tick(76);
        let row = &tia.framebuffer[0..WIDTH];
        assert!(row.iter().all(|&c| c == 0), "VBLANK should suppress rendering");
    }

    #[test]
    fn non_visible_scanlines_dont_write() {
        let mut tia = Tia::new();
        tia.write(0x09, 0xFF); // COLUBK
        // Advance through first 40 non-visible scanlines
        for _ in 0..40 {
            tia.tick(76);
        }
        // Framebuffer should still be all zeros (non-visible lines don't render)
        assert!(tia.framebuffer.iter().all(|&c| c == 0));

        // Also test scanlines >= VISIBLE_END (40+220=260)
        let mut tia2 = tia_at_visible_line(260);
        tia2.write(0x09, 0xFF);
        tia2.tick(76);
        assert!(tia2.framebuffer.iter().all(|&c| c == 0));
    }

    #[test]
    fn playfield_pf0_all_set() {
        let mut tia = tia_at_visible_line(40);
        tia.write(0x0D, 0xF0); // PF0 bits 4-7 all set
        tia.write(0x08, 0x44); // COLUPF
        tia.write(0x09, 0x00); // COLUBK
        tia.tick(76);
        let row = &tia.framebuffer[0..WIDTH];
        // PF0 bits 4-7 cover pixels 0-15 (4 bits × 4 pixels each)
        for x in 0..16 {
            assert_eq!(row[x], 0x44, "pixel {} should be PF color", x);
        }
        // Pixel 16 onward (PF1=0) should be background
        assert_eq!(row[16], 0x00);
    }

    #[test]
    fn playfield_reflect_mirrors_right_half() {
        let mut tia = tia_at_visible_line(40);
        tia.write(0x0A, 0x01); // CTRLPF reflect bit
        tia.write(0x0D, 0xF0); // PF0 bits 4-7 all set
        tia.write(0x0E, 0x00); // PF1 clear
        tia.write(0x0F, 0x00); // PF2 clear
        tia.write(0x08, 0x44); // COLUPF
        tia.write(0x09, 0x00); // COLUBK
        tia.tick(76);
        let row = &tia.framebuffer[0..WIDTH];
        // Left half: PF0 set → pixels 0-15 colored
        for x in 0..16 {
            assert_eq!(row[x], 0x44, "left pixel {} should be PF", x);
        }
        // Right half reflected: PF2(bits 7,6,5,4) maps to rightmost pixels
        // In reflected mode, right half index 19→0 maps to PF indices.
        // PF0 (indices 0-3) maps to right-half indices 19-16, which are pixels 156-159
        for x in 156..160 {
            assert_eq!(row[x], 0x44, "right pixel {} should be PF (reflected)", x);
        }
        // Middle of right half should be background
        assert_eq!(row[100], 0x00);
    }

    #[test]
    fn playfield_score_mode_uses_player_colors() {
        let mut tia = tia_at_visible_line(40);
        tia.write(0x0A, 0x02); // CTRLPF score mode
        tia.write(0x0D, 0xF0); // PF0 set
        tia.write(0x06, 0x30); // COLUP0
        tia.write(0x07, 0x60); // COLUP1
        tia.write(0x09, 0x00); // COLUBK
        tia.tick(76);
        let row = &tia.framebuffer[0..WIDTH];
        // Left half PF uses COLUP0
        assert_eq!(row[0], 0x30);
        // Right half: PF0 is not set in repeat mode (indices 0-3 again),
        // but since we didn't set reflect, right half repeats left.
        // Pixels 80-95 should use COLUP1
        assert_eq!(row[80], 0x60);
    }

    #[test]
    fn player_sprite_renders_at_position() {
        let mut tia = tia_at_visible_line(40);
        tia.player0_x = 20;
        tia.write(0x1B, 0xFF); // GRP0 = all bits set (pending)
        tia.write(0x06, 0x50); // COLUP0
        tia.write(0x09, 0x00); // COLUBK
        // 1 CPU cycle = 3 H-blank clocks → flushes GRP0 pending;
        // the sprite is at x=20 so the beam hasn't reached it yet.
        tia.tick(1);
        tia.tick(75); // render the rest of scanline 40
        let row = &tia.framebuffer[0..WIDTH];
        for x in 20..28 {
            assert_eq!(row[x], 0x50, "pixel {} should be player", x);
        }
        assert_eq!(row[19], 0x00);
        assert_eq!(row[28], 0x00);
    }

    #[test]
    fn player_reflect_mirrors_graphic() {
        let mut tia = tia_at_visible_line(40);
        tia.player0_x = 10;
        tia.write(0x1B, 0x80); // GRP0 = bit 7 only (pending)
        tia.write(0x06, 0x50); // COLUP0
        tia.write(0x09, 0x00); // COLUBK
        tia.tick(1);  // flush pending
        tia.tick(75); // render scanline 40
        let row = &tia.framebuffer[0..WIDTH];
        // Without reflect: bit 7 draws at offset 0 (x=10)
        assert_eq!(row[10], 0x50);
        assert_eq!(row[17], 0x00);

        // Now with reflect
        let mut tia2 = tia_at_visible_line(40);
        tia2.player0_x = 10;
        tia2.write(0x1B, 0x80); // GRP0 = bit 7 only (pending)
        tia2.write(0x0B, 0x08); // REFP0 bit 3
        tia2.write(0x06, 0x50);
        tia2.write(0x09, 0x00);
        tia2.tick(1);  // flush pending
        tia2.tick(75); // render scanline 40
        let row2 = &tia2.framebuffer[0..WIDTH];
        // Reflected: bit 7 draws at offset 7 (x=17)
        assert_eq!(row2[17], 0x50);
        assert_eq!(row2[10], 0x00);
    }

    #[test]
    fn missile_enabled_with_size_4() {
        let mut tia = tia_at_visible_line(40);
        tia.missile0_x = 50;
        tia.write(0x1D, 0x02); // ENAM0 enabled
        tia.write(0x04, 0x20); // NUSIZ0: bits 4-5 = 0b10 → size 4
        tia.write(0x06, 0x70); // COLUP0
        tia.write(0x09, 0x00);
        tia.tick(76);
        let row = &tia.framebuffer[0..WIDTH];
        for x in 50..54 {
            assert_eq!(row[x], 0x70, "missile pixel {} should be drawn", x);
        }
        assert_eq!(row[49], 0x00);
        assert_eq!(row[54], 0x00);
    }

    #[test]
    fn ball_enabled_with_ctrlpf_size() {
        let mut tia = tia_at_visible_line(40);
        tia.ball_x = 80;
        tia.write(0x1F, 0x02); // ENABL (pending)
        tia.write(0x0A, 0x10); // CTRLPF bits 4-5 = 0b01 → size 2
        tia.write(0x08, 0x88); // COLUPF
        tia.write(0x09, 0x00);
        tia.tick(1);  // flush ENABL pending
        tia.tick(75); // render scanline 40
        let row = &tia.framebuffer[0..WIDTH];
        assert_eq!(row[80], 0x88);
        assert_eq!(row[81], 0x88);
        assert_eq!(row[82], 0x00);
    }

    #[test]
    fn pf_priority_draws_over_player() {
        let mut tia = tia_at_visible_line(40);
        tia.write(0x0A, 0x04); // CTRLPF PF priority
        tia.write(0x0D, 0xF0); // PF0 set
        tia.write(0x08, 0x44); // COLUPF
        tia.player0_x = 0;
        tia.write(0x1B, 0xFF); // GRP0 all set
        tia.write(0x06, 0x50); // COLUP0
        tia.write(0x09, 0x00);
        tia.tick(76);
        let row = &tia.framebuffer[0..WIDTH];
        // PF priority: playfield should win over player in overlap
        assert_eq!(row[0], 0x44);
    }

    #[test]
    fn normal_priority_player_over_playfield() {
        let mut tia = tia_at_visible_line(40);
        // No PF priority flag
        tia.write(0x0D, 0xF0); // PF0 set
        tia.write(0x08, 0x44); // COLUPF
        tia.player0_x = 0;
        tia.write(0x1B, 0xFF); // GRP0 all set (pending)
        tia.write(0x06, 0x50); // COLUP0
        tia.write(0x09, 0x00);
        tia.tick(1);  // flush GRP0 pending (H-blank clocks, sprite not yet visible)
        tia.tick(75); // render scanline 40
        let row = &tia.framebuffer[0..WIDTH];
        // Normal: player wins over playfield
        assert_eq!(row[0], 0x50);
    }

    #[test]
    fn resp0_sets_position_from_clock() {
        let mut tia = Tia::new();
        // Simulate color_clock at 100 (visible area starts at 68)
        tia.color_clock = 100;
        tia.write(0x10, 0x00); // RESP0
        assert_eq!(tia.player0_x, 32); // 100 - 68 = 32
    }

    #[test]
    fn hmove_applies_signed_offset() {
        let mut tia = Tia::new();
        tia.player0_x = 80;
        tia.player1_x = 80;

        // HMP0 = 0x10 → signed value +1 → move left by 1
        tia.write_regs[0x20] = 0x10;
        // HMP1 = 0xF0 → signed value -1 → move right by 1
        tia.write_regs[0x21] = 0xF0;

        tia.write(0x2A, 0x00); // HMOVE
        assert_eq!(tia.player0_x, 79, "positive HM should move left");
        assert_eq!(tia.player1_x, 81, "negative HM should move right");
    }

    #[test]
    fn nusiz_two_copies_close() {
        // NUSIZ=1: two copies, 16px apart
        let mut tia = tia_at_visible_line(40);
        tia.player0_x = 10;
        tia.write(0x04, 0x01); // NUSIZ0 = 1
        tia.write(0x1B, 0xFF); // GRP0 all bits set (pending)
        tia.write(0x06, 0x50); // COLUP0
        tia.write(0x09, 0x00); // COLUBK
        tia.tick(1);  // flush GRP0 pending (H-blank clocks)
        tia.tick(75); // render scanline 40
        let row = &tia.framebuffer[0..WIDTH];
        // First copy at x=10..17
        assert_eq!(row[10], 0x50, "first copy start");
        assert_eq!(row[17], 0x50, "first copy end");
        // Second copy at x=26..33
        assert_eq!(row[26], 0x50, "second copy start");
        assert_eq!(row[33], 0x50, "second copy end");
        // Gap between copies should be background
        assert_eq!(row[18], 0x00, "gap between copies");
    }

    #[test]
    fn nusiz_three_copies_close() {
        // NUSIZ=3: three copies, 16px apart
        let mut tia = tia_at_visible_line(40);
        tia.player0_x = 0;
        tia.write(0x04, 0x03); // NUSIZ0 = 3
        tia.write(0x1B, 0xFF); // GRP0 (pending)
        tia.write(0x06, 0x50);
        tia.write(0x09, 0x00);
        tia.tick(1);  // flush GRP0 pending (H-blank clocks)
        tia.tick(75); // render scanline 40
        let row = &tia.framebuffer[0..WIDTH];
        // Copies at 0, 16, 32
        assert_eq!(row[0], 0x50);
        assert_eq!(row[16], 0x50);
        assert_eq!(row[32], 0x50);
    }

    #[test]
    fn nusiz_double_size_player() {
        // NUSIZ=5: one copy, 2px wide per bit (16px total)
        let mut tia = tia_at_visible_line(40);
        tia.player0_x = 0;
        tia.write(0x04, 0x05); // NUSIZ0 = 5 (double size)
        tia.write(0x1B, 0x80); // GRP0: only bit 7 set (pending)
        tia.write(0x06, 0x50);
        tia.write(0x09, 0x00);
        tia.tick(1);  // flush GRP0 pending (H-blank clocks)
        tia.tick(75); // render scanline 40
        let row = &tia.framebuffer[0..WIDTH];
        // Bit 7 (leftmost) → pixels 0 and 1 (2px wide)
        assert_eq!(row[0], 0x50, "double-size bit occupies px 0");
        assert_eq!(row[1], 0x50, "double-size bit occupies px 1");
        assert_eq!(row[2], 0x00, "next bit is 0");
    }

    #[test]
    fn inpt4_default_not_pressed() {
        let mut tia = Tia::new();
        assert_eq!(tia.read(0x0C), 0x80);
    }

    #[test]
    fn inpt4_pressed_returns_zero() {
        let mut tia = Tia::new();
        tia.set_inpt4(true);
        assert_eq!(tia.read(0x0C), 0x00);
    }

    #[test]
    fn inpt5_default_not_pressed() {
        let mut tia = Tia::new();
        assert_eq!(tia.read(0x0D), 0x80);
    }

    #[test]
    fn inpt4_release_restores_bit7() {
        let mut tia = Tia::new();
        tia.set_inpt4(true);
        tia.set_inpt4(false);
        assert_eq!(tia.read(0x0C), 0x80);
    }

    #[test]
    fn collision_missile0_hits_player1() {
        // Place M0 and P1 at the same x position
        let mut tia = tia_at_visible_line(40);
        tia.missile0_x = 50;
        tia.player1_x = 50;
        tia.write(0x1D, 0x02); // ENAM0 enabled
        tia.write(0x04, 0x00); // NUSIZ0: missile size 1
        tia.write(0x1C, 0xFF); // GRP1 all bits (pending)
        tia.write(0x07, 0x50); // COLUP1
        tia.tick(1);  // flush GRP1 pending (H-blank clocks, sprite at x=50 not yet reached)
        tia.tick(75); // render scanline 40
        // CXM0P bit 7 should be set (M0 ∩ P1)
        assert_eq!(tia.read(0x00) & 0x80, 0x80, "CXM0P bit7 should be set");
    }

    #[test]
    fn collision_missile0_hits_playfield() {
        let mut tia = tia_at_visible_line(40);
        tia.missile0_x = 0;
        tia.write(0x1D, 0x02); // ENAM0
        tia.write(0x04, 0x00); // size 1
        tia.write(0x0D, 0xF0); // PF0 set → pixels 0-15
        tia.tick(76);
        // CXM0FB bit 7 should be set (M0 ∩ PF)
        assert_eq!(tia.read(0x04) & 0x80, 0x80, "CXM0FB bit7 should be set");
    }

    #[test]
    fn cxclr_clears_all_collision_latches() {
        let mut tia = tia_at_visible_line(40);
        tia.missile0_x = 0;
        tia.player1_x = 0;
        tia.write(0x1D, 0x02); // ENAM0
        tia.write(0x1C, 0xFF); // GRP1 (pending)
        tia.tick(1);  // flush GRP1 pending (H-blank clocks)
        tia.tick(75); // generate collision
        assert_ne!(tia.read(0x00), 0, "collision should be set");
        tia.write(0x2C, 0x00); // CXCLR
        assert_eq!(tia.read(0x00), 0, "collision should be cleared");
    }

    /// Verify that a mid-scanline register write is reflected in the pixels
    /// drawn AFTER the write, not applied retroactively to the whole scanline.
    /// Old batch approach: entire row rendered with final register value.
    /// New per-clock approach: first segment uses old value, second uses new.
    #[test]
    fn mid_scanline_colubk_change_splits_row() {
        let mut tia = tia_at_visible_line(40);
        // Start of scanline: background = 0x2A
        tia.write(0x09, 0x2A); // COLUBK
        // Advance 50 CPU cycles (150 color clocks → 82 visible pixels: x=0..81)
        tia.tick(50);
        // Mid-scanline: change background to 0x4E
        tia.write(0x09, 0x4E); // COLUBK
        // Advance remaining 26 CPU cycles (78 color clocks → x=82..159)
        tia.tick(26);

        let row = &tia.framebuffer[0..WIDTH];
        // First 82 pixels (color clocks 68–149) must use 0x2A
        for x in 0..82 {
            assert_eq!(row[x], 0x2A, "pixel {} should be 0x2A (pre-write)", x);
        }
        // Remaining pixels (color clocks 150–227, x=82–159) must use 0x4E
        for x in 82..WIDTH {
            assert_eq!(row[x], 0x4E, "pixel {} should be 0x4E (post-write)", x);
        }
    }

    /// GRP0/GRP1 writes must not update *_current until the next tick().
    /// This verifies the 1-clock pipeline delay: the sprite drawn during the
    /// same tick as the write still uses the OLD graphic data.
    #[test]
    fn grp_write_takes_effect_on_next_tick() {
        let mut tia = tia_at_visible_line(40);
        tia.player0_x = 0;
        tia.write(0x06, 0x50); // COLUP0
        tia.write(0x09, 0x00); // COLUBK

        // Write GRP0=0xFF — this tick should still render with the OLD value (0x00).
        tia.write(0x1B, 0xFF); // GRP0 pending, not yet active
        tia.tick(76);          // renders scanline 40 using grp0_current=0 (pending not flushed)
        let row_before = tia.framebuffer[0..WIDTH].to_vec();
        assert!(
            row_before.iter().all(|&c| c == 0x00),
            "scanline rendered in same tick as GRP0 write should use old value (0x00)"
        );

        // Next tick: pending is flushed → grp0_current=0xFF → player visible.
        tia.tick(76); // scanline 41
        let row_after = &tia.framebuffer[WIDTH..2 * WIDTH];
        assert_eq!(row_after[0], 0x50, "after flush, player pixel 0 should be COLUP0");
        assert_eq!(row_after[7], 0x50, "after flush, player pixel 7 should be COLUP0");
        assert_eq!(row_after[8], 0x00, "pixel 8 is outside sprite, should be background");
    }

    /// Writing GRP1 must cross-latch GRP0's current value into grp0_old.
    /// This is required for the 2-line VDEL kernel used by Space Invaders.
    #[test]
    fn grp1_write_cross_latches_grp0_old() {
        let mut tia = tia_at_visible_line(40);
        tia.player0_x = 0;
        tia.write(0x06, 0x50); // COLUP0
        tia.write(0x09, 0x00); // COLUBK
        tia.write(0x25, 0x01); // VDELP0 = 1 (player 0 reads grp0_old)

        // Set GRP0 to 0xFF (pending). grp0_old is still 0x00.
        tia.write(0x1B, 0xFF);

        // Write GRP1. Cross-coupling must latch grp0_current (still 0x00, pending
        // not yet flushed) into grp0_old → grp0_old = 0x00.
        tia.write(0x1C, 0x00);

        // Tick flushes GRP0 pending (grp0_current = 0xFF) and GRP1 pending.
        // With VDELP0=1, player 0 renders using grp0_old = 0x00 → invisible.
        tia.tick(76); // scanline 40
        let row = &tia.framebuffer[0..WIDTH];
        assert!(
            row.iter().all(|&c| c == 0x00),
            "VDELP0 uses grp0_old (cross-latched to 0x00 by GRP1 write) → no sprite"
        );

        // Now write GRP0 again (new sprite pattern). grp0_old = grp0_current = 0xFF.
        tia.write(0x1B, 0xAA);
        // Write GRP1 again. Cross-coupling: grp0_old = grp0_current = 0xFF.
        tia.write(0x1C, 0x00);

        // Tick: grp0_current becomes 0xAA; VDELP0 uses grp0_old = 0xFF → sprite visible.
        tia.tick(76); // scanline 41
        let row2 = &tia.framebuffer[WIDTH..2 * WIDTH];
        assert_eq!(
            row2[0], 0x50,
            "VDELP0 uses grp0_old=0xFF (cross-latched by GRP1 write) → sprite visible"
        );
    }

    /// Writing ENABL must cross-latch GRP1's current value into grp1_old.
    #[test]
    fn enabl_write_cross_latches_grp1_old() {
        let mut tia = tia_at_visible_line(40);
        tia.player1_x = 0;
        tia.write(0x07, 0x60); // COLUP1
        tia.write(0x09, 0x00); // COLUBK
        tia.write(0x26, 0x01); // VDELP1 = 1 (player 1 reads grp1_old)

        // Set GRP1 to 0xFF (pending).
        tia.write(0x1C, 0xFF);
        // Writing ENABL cross-latches grp1_current (0x00, not yet flushed) → grp1_old=0x00.
        tia.write(0x1F, 0x00);

        // Tick: GRP1 pending flushed → grp1_current=0xFF.
        // VDELP1 uses grp1_old=0x00 → player 1 invisible.
        tia.tick(76); // scanline 40
        let row = &tia.framebuffer[0..WIDTH];
        assert!(
            row.iter().all(|&c| c == 0x00),
            "VDELP1 uses grp1_old cross-latched to 0x00 by ENABL write"
        );
    }

    #[test]
    fn hmclr_zeroes_motion_registers() {
        let mut tia = Tia::new();
        tia.write_regs[0x20] = 0xF0;
        tia.write_regs[0x21] = 0x30;
        tia.write_regs[0x22] = 0x70;
        tia.write_regs[0x23] = 0x10;
        tia.write_regs[0x24] = 0x80;
        tia.write(0x2B, 0x00); // HMCLR
        for reg in 0x20..=0x24 {
            assert_eq!(tia.write_regs[reg], 0, "HM reg 0x{:02X} should be cleared", reg);
        }
    }
}
