//! Feature-gated, observational DSB lab page. Only the runtime may choose
//! a radio mode; this panel renders its published status and key hints.
use super::*;

pub const BK_DSB_LAB_STATUS_ROWS: (u16, u16) = (108, 192);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BkDsbLabStatus {
    #[default]
    Reference,
    Starting,
    Af4,
    Af5,
    Blocked,
}

pub fn render_bk_dsb_lab_rows<B: DisplayBus, D: Delay>(
    display: &mut Display<B, D>,
    status: BkDsbLabStatus,
    language: Language,
    start: u16,
    end: u16,
) -> Result<(), RenderError<B::Error>> {
    if start > end || end > HEIGHT {
        return Err(RenderError::Model(Error::InvalidRange));
    }
    if start == end {
        return Ok(());
    }
    display
        .begin_window(0, start, WIDTH as u16, end - start)
        .map_err(RenderError::Display)?;
    let mut pixels = [0; WIDTH];
    for y in start..end {
        let out = &mut Row {
            pixels: &mut pixels,
            language,
        };
        paint(y, out, status);
        display
            .write_pixels(&pixels)
            .map_err(RenderError::Display)?;
    }
    display.finish_pixels().map_err(RenderError::Display)
}

fn paint(row: u16, out: &mut Row<'_>, status: BkDsbLabStatus) {
    out.fill(color::BACKGROUND);
    rect(row, out, 0, 0, WIDTH, 27, color::PANEL);
    text(row, out, 12, 10, 1, "R64 / BK DSB LAB", color::ACCENT);
    centered(row, out, 62, 1, "\x1f1AE", color::TEXT);
    let (top, bottom) = BK_DSB_LAB_STATUS_ROWS;
    rect(row, out, 12, top, 216, bottom - top, color::PANEL);
    let (value, ink) = match status {
        BkDsbLabStatus::Reference => ("AM / FM", color::TEXT),
        BkDsbLabStatus::Starting => ("\x1f0AC", color::ACCENT),
        BkDsbLabStatus::Af4 => ("AF4", color::GOOD),
        BkDsbLabStatus::Af5 => ("AF5", color::GOOD),
        BkDsbLabStatus::Blocked => ("\x1f1AF", color::WARNING),
    };
    centered(row, out, 143, 2, value, ink);
    centered(row, out, 219, 1, "4: AF4   5: AF5   0: AM/FM", color::TEXT);
    centered(row, out, 243, 1, "\x1f036", color::MUTED);
    rect(row, out, 0, 296, WIDTH, 24, color::PANEL);
    text(row, out, 12, 305, 1, "\x1f012", color::TEXT);
}
