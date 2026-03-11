use std::io::Write;

use crossterm::{cursor, queue, style};

use crate::palette::{luminance, NTSC_PALETTE};

/// Atari framebuffer dimensions.
const FB_WIDTH: usize = 160;
const FB_HEIGHT: usize = 220;

/// NTSC pixel aspect ratio correction: Atari pixels are ~1.6x wide,
/// so the corrected display is approximately 256×192 (4:3).
const CORRECTED_WIDTH: f64 = 256.0;
const CORRECTED_HEIGHT: f64 = 192.0;

/// ASCII luminance ramp from dark to bright.
const ASCII_RAMP: &[u8] = b" .:-=+*#%@";

/// How the framebuffer is mapped to terminal output.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RenderMode {
    /// Half-block `▀` characters with full RGB color (default).
    /// Each terminal cell encodes 2 vertical FB pixels.
    Color,
    /// ASCII luminance ramp — monochrome, `--ascii` flag.
    /// Each terminal cell encodes 1 FB pixel.
    Ascii,
}

pub struct Renderer {
    out_cols: usize,
    out_cell_rows: usize,
    col_offset: u16,
    row_offset: u16,
    /// Maps output column index → source FB x coordinate.
    x_map: Vec<usize>,
    /// Maps output pixel-row index → source FB y coordinate.
    /// Length = out_cell_rows * pixels_per_cell_y for the current mode.
    y_map: Vec<usize>,
    mode: RenderMode,
}

impl Renderer {
    pub fn new(term_cols: u16, term_rows: u16, mode: RenderMode) -> Self {
        let (out_cols, out_cell_rows, col_offset, row_offset) =
            compute_output_size(term_cols, term_rows, mode);

        // y_map length depends on how many FB rows each terminal cell encodes.
        let y_entries = match mode {
            RenderMode::Color => out_cell_rows * 2,
            RenderMode::Ascii => out_cell_rows,
        };

        let x_map: Vec<usize> = (0..out_cols)
            .map(|ox| (ox * FB_WIDTH / out_cols).min(FB_WIDTH - 1))
            .collect();
        let y_map: Vec<usize> = (0..y_entries)
            .map(|oy| (oy * FB_HEIGHT / y_entries).min(FB_HEIGHT - 1))
            .collect();

        Self {
            out_cols,
            out_cell_rows,
            col_offset,
            row_offset,
            x_map,
            y_map,
            mode,
        }
    }

    pub fn render<W: Write>(
        &self,
        stdout: &mut W,
        framebuffer: &[u8; FB_WIDTH * FB_HEIGHT],
    ) -> std::io::Result<()> {
        match self.mode {
            RenderMode::Color => self.render_color(stdout, framebuffer),
            RenderMode::Ascii => self.render_ascii(stdout, framebuffer),
        }
    }

    // --- Color (half-block) ---

    fn render_color<W: Write>(
        &self,
        stdout: &mut W,
        fb: &[u8; FB_WIDTH * FB_HEIGHT],
    ) -> std::io::Result<()> {
        for cell_row in 0..self.out_cell_rows {
            let top_src_row = self.y_map[cell_row * 2];
            let bot_src_row = self.y_map[cell_row * 2 + 1];

            queue!(
                stdout,
                cursor::MoveTo(self.col_offset, self.row_offset + cell_row as u16)
            )?;

            let mut prev_fg: Option<style::Color> = None;
            let mut prev_bg: Option<style::Color> = None;

            for col in 0..self.out_cols {
                let src_x = self.x_map[col];

                let top_idx = (fb[top_src_row * FB_WIDTH + src_x] >> 1) as usize;
                let bot_idx = (fb[bot_src_row * FB_WIDTH + src_x] >> 1) as usize;

                let top_rgb = NTSC_PALETTE[top_idx];
                let bot_rgb = NTSC_PALETTE[bot_idx];

                let fg = style::Color::Rgb {
                    r: top_rgb[0],
                    g: top_rgb[1],
                    b: top_rgb[2],
                };
                let bg = style::Color::Rgb {
                    r: bot_rgb[0],
                    g: bot_rgb[1],
                    b: bot_rgb[2],
                };

                if prev_fg != Some(fg) {
                    queue!(stdout, style::SetForegroundColor(fg))?;
                    prev_fg = Some(fg);
                }
                if prev_bg != Some(bg) {
                    queue!(stdout, style::SetBackgroundColor(bg))?;
                    prev_bg = Some(bg);
                }

                queue!(stdout, style::Print('▀'))?;
            }

            queue!(stdout, style::ResetColor)?;
        }

        stdout.flush()
    }

    // --- ASCII luminance ramp ---

    fn render_ascii<W: Write>(
        &self,
        stdout: &mut W,
        fb: &[u8; FB_WIDTH * FB_HEIGHT],
    ) -> std::io::Result<()> {
        let ramp_max = ASCII_RAMP.len() - 1;

        for cell_row in 0..self.out_cell_rows {
            let src_row = self.y_map[cell_row];

            queue!(
                stdout,
                cursor::MoveTo(self.col_offset, self.row_offset + cell_row as u16)
            )?;

            for col in 0..self.out_cols {
                let src_x = self.x_map[col];
                let color_idx = (fb[src_row * FB_WIDTH + src_x] >> 1) as usize;
                let rgb = NTSC_PALETTE[color_idx];
                let lum = luminance(rgb);
                let ramp_idx = (lum as usize * ramp_max) / 255;
                let ch = ASCII_RAMP[ramp_idx] as char;
                queue!(stdout, style::Print(ch))?;
            }
        }

        stdout.flush()
    }

}

// --- Layout computation ---

/// Compute terminal output dimensions that fit within the terminal while
/// preserving the Atari 2600's 4:3 aspect ratio.
///
/// Returns `(out_cols, out_cell_rows, col_offset, row_offset)`.
fn compute_output_size(
    term_cols: u16,
    term_rows: u16,
    mode: RenderMode,
) -> (usize, usize, u16, u16) {
    let tc = term_cols as f64;
    let tr = term_rows as f64;

    // How many FB pixels each terminal cell encodes in each dimension.
    // pix_per_cell_x > 1 means fewer terminal columns are needed to cover the image.
    let (pix_per_cell_x, pix_per_cell_y): (f64, f64) = match mode {
        RenderMode::Color => (1.0, 2.0),
        RenderMode::Ascii => (1.0, 1.0),
    };

    let scale_x = (tc * pix_per_cell_x) / CORRECTED_WIDTH;
    let scale_y = (tr * pix_per_cell_y) / CORRECTED_HEIGHT;
    let scale = scale_x.min(scale_y);

    let out_cols = (CORRECTED_WIDTH * scale / pix_per_cell_x)
        .floor()
        .max(1.0) as usize;
    let out_cell_rows = (CORRECTED_HEIGHT * scale / pix_per_cell_y)
        .floor()
        .max(1.0) as usize;

    let col_offset = ((term_cols as usize).saturating_sub(out_cols) / 2) as u16;
    let row_offset = ((term_rows as usize).saturating_sub(out_cell_rows) / 2) as u16;

    (out_cols, out_cell_rows, col_offset, row_offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compute_output_size_returns_positive_values() {
        let (cols, rows, _, _) = compute_output_size(80, 24, RenderMode::Color);
        assert!(cols > 0);
        assert!(rows > 0);
    }

    #[test]
    fn compute_output_size_fits_within_terminal() {
        let (cols, rows, _, _) = compute_output_size(80, 24, RenderMode::Color);
        assert!(cols <= 80);
        assert!(rows <= 24);
    }

    #[test]
    fn compute_output_size_approximately_4_3() {
        let (cols, rows, _, _) = compute_output_size(200, 60, RenderMode::Color);
        let pixel_width = cols as f64;
        let pixel_height = (rows * 2) as f64;
        let ratio = pixel_width / pixel_height;
        let expected = 4.0 / 3.0;
        assert!(
            (ratio - expected).abs() < 0.15,
            "ratio {} should be close to {}",
            ratio,
            expected
        );
    }

    #[test]
    fn ascii_mode_differs_from_color_mode() {
        let (cols_c, rows_c, _, _) = compute_output_size(80, 24, RenderMode::Color);
        let (cols_a, rows_a, _, _) = compute_output_size(80, 24, RenderMode::Ascii);
        assert!(
            cols_c != cols_a || rows_c != rows_a,
            "ASCII and color modes should produce different dimensions"
        );
    }

    #[test]
    fn offsets_center_output() {
        let (cols, rows, col_off, row_off) = compute_output_size(200, 60, RenderMode::Color);
        assert_eq!(col_off, ((200 - cols) / 2) as u16);
        assert_eq!(row_off, ((60 - rows) / 2) as u16);
    }

    #[test]
    fn tiny_terminal_still_works() {
        for mode in [RenderMode::Color, RenderMode::Ascii] {
            let (cols, rows, _, _) = compute_output_size(10, 5, mode);
            assert!(cols >= 1);
            assert!(rows >= 1);
        }
    }
}
