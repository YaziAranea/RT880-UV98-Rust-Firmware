//! Cortex-M4 helper for check_lcd_dma.py. This binary is for the emulator only.
#![no_std]
#![no_main]

use at32f4xx_pac::at32f423::Peripherals;
use core::{num::NonZeroU32, panic::PanicInfo};
use uv98_board_pins::BoardPins;
use uv98_display::DisplayBus;
use uv98_lcd_at32::hardware::{
    dma_probe::{Error, Spi3TxProbe},
    Spi3Lcd,
};
use uv98_lcd_at32::{BusTiming, Config, Divider, Mode, TimingPhase};

#[unsafe(no_mangle)]
#[unsafe(link_section = ".probe_pixels")]
static PROBE_PIXELS: [u8; 480] = {
    let mut row = [0; 480];
    let pattern = [0x12, 0x34, 0xf8, 0x00, 0x07, 0xe0, 0x00, 0x1f];
    let mut i = 0;
    while i < row.len() {
        row[i] = pattern[i % pattern.len()];
        i += 1;
    }
    row
};

#[unsafe(no_mangle)]
static PROBE_FLASH: [u8; 2] = [0x0a, 0xb0];

struct Timing;
impl BusTiming for Timing {
    fn wait(&mut self, _phase: TimingPhase) {}
}

#[panic_handler]
fn panic(_: &PanicInfo<'_>) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn probe_entry(length: usize) -> u32 {
    // The Python runner creates a fresh CPU and a quiescent modeled bus.
    let mut p = unsafe { Peripherals::steal() };
    let pins = BoardPins::split(p.GPIOA, p.GPIOB, p.GPIOC, p.GPIOD);
    let mut lcd = unsafe {
        Spi3Lcd::from_quiescent(
            p.SPI3,
            pins.lcd,
            &mut p.CRM,
            Config {
                divider: Divider::Div4,
                mode: Mode::Mode0,
                poll_budget: NonZeroU32::new(4).unwrap(),
            },
            Timing,
        )
    };
    let mut dma = match unsafe { Spi3TxProbe::from_quiescent(p.DMA1, &mut p.CRM) } {
        Ok(p) => p,
        Err(Error::DmaBusy) => return 8,
        Err(_) => return 0x80,
    };
    let source: &'static [u8] = if length > PROBE_PIXELS.len() {
        &PROBE_FLASH
    } else {
        &PROBE_PIXELS[..length]
    };
    let result = unsafe { lcd.probe_dma_rgb565(&mut dma, source, NonZeroU32::new(4).unwrap()) };
    let code = match result {
        Ok(()) => 0,
        Err(Error::DmaFault) => 1,
        Err(Error::DmaTimeout) => 2,
        Err(Error::ChannelStillEnabled) => 3,
        Err(Error::Display(uv98_lcd_at32::Error::Timeout(_))) => 4,
        Err(Error::InvalidSource) => 5,
        Err(_) => 0x80,
    };
    // The poisoned driver should refuse even an empty operation after a fault.
    // Exclude ordinary Drop events so the emulator observes only the transfer.
    if (1..=4).contains(&code) && lcd.data(&[]) != Err(uv98_lcd_at32::Error::Poisoned) {
        return 0x81;
    }
    core::mem::forget(lcd);
    code
}
