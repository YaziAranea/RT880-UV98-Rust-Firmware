//! Cortex-M4 helper for the SPI3 DMA pipeline emulator.
#![no_std]
#![no_main]

use at32f4xx_pac::at32f423::Peripherals;
use core::{hint::black_box, num::NonZeroU32, panic::PanicInfo, ptr};
use uv98_board_pins::BoardPins;
use uv98_display::{Delay, Display, DisplayBus};
use uv98_lcd_at32::hardware::Spi3Lcd;
use uv98_lcd_at32::{BusTiming, Config, Divider, Error, Mode, TimingPhase, Wait};

const FIRST: [u16; 240] = {
    let mut row = [0; 240];
    let pattern = [0x12ab, 0xf800, 0x07e0, 0x001f];
    let mut index = 0;
    while index < row.len() {
        row[index] = pattern[index % pattern.len()];
        index += 1;
    }
    row
};
const SECOND: [u16; 7] = [0xaaaa, 0xcafe, 0x5555, 0x4321, 0x0908, 0x2468, 0xbbcc];

fn mark(value: u32) {
    // Reserved by the fixture and observed by Unicorn, outside buffers and stack.
    unsafe { ptr::write_volatile(0x2000_b000 as *mut u32, value) };
}

struct Timing;
impl BusTiming for Timing {
    fn wait(&mut self, phase: TimingPhase) {
        mark(match phase {
            TimingPhase::Setup => 0x100,
            TimingPhase::Hold => 0x101,
            TimingPhase::Inactive => 0x102,
        });
    }
}

struct NoDelay;
impl Delay for NoDelay {
    fn delay_ms(&mut self, _: u32) {}
}

#[panic_handler]
fn panic(_: &PanicInfo<'_>) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

fn lcd(dma_enabled: bool) -> Result<Spi3Lcd<Timing>, Error> {
    // Used only on a quiescent emulator or intentionally rejected after stuck DMA.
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
    if dma_enabled {
        unsafe { lcd.enable_dma(p.DMA1, &mut p.CRM)? };
    }
    Ok(lcd)
}

#[unsafe(no_mangle)]
pub extern "C" fn pipeline_entry(case: u32) -> u32 {
    if case == 10 {
        assert!(matches!(lcd(true), Err(Error::DmaUnavailable)));
        return 0;
    }
    let mut panel = match lcd(case != 7) {
        Ok(panel) => panel,
        Err(_) => return 0x80,
    };
    if case == 8 {
        let mut display = Display::new_portrait(panel, NoDelay);
        display.initialize().unwrap();
        mark(8);
        display.begin_window(2, 3, 7, 2).unwrap();
        display.write_pixels(&SECOND).unwrap();
        assert_eq!(
            display.finish_pixels(),
            Err(uv98_display::Error::IncompletePixels { remaining: 7 })
        );
        assert_eq!(
            display.write_pixels(&FIRST[..8]),
            Err(uv98_display::Error::TooManyPixels)
        );
        mark(1);
        display.write_pixels(&FIRST[..7]).unwrap();
        assert_eq!(display.remaining_pixels(), 0);
        mark(2);
        display.finish_pixels().unwrap();
        mark(3);
        return 0;
    }
    match case {
        0 => {
            let mut source = black_box(FIRST);
            panel.queue_pixels_rgb565(&source).unwrap();
            black_box(&mut source).fill(0xffff);
            mark(1);
            panel.queue_pixels_rgb565(&SECOND).unwrap();
            mark(2);
            panel.queue_pixels_rgb565(&FIRST[..9]).unwrap();
            mark(3);
            panel.flush_pixels().unwrap();
            mark(4);
        }
        1..=4 => {
            panel.queue_pixels_rgb565(&SECOND).unwrap();
            mark(1);
            let expected = match case {
                1 => Error::DmaFault,
                2 => Error::DmaTimeout,
                3 => Error::Timeout(Wait::NotBusy),
                4 => Error::DmaChannelStillEnabled,
                _ => unreachable!(),
            };
            assert_eq!(panel.flush_pixels(), Err(expected));
            assert_eq!(panel.queue_pixels_rgb565(&FIRST), Err(Error::Poisoned));
            assert_eq!(panel.data(&[]), Err(Error::Poisoned));
            assert_eq!(panel.flush_pixels(), Err(Error::Poisoned));
            drop(panel);
            if case == 4 {
                // The model clears CHEN after the failed driver's drop, as if
                // the controller later stopped. The static claim must persist.
                mark(9);
                assert!(matches!(lcd(true), Err(Error::DmaUnavailable)));
            }
            mark(2);
            return 0;
        }
        5 => {
            panel.queue_pixels_rgb565(&SECOND).unwrap();
            panel.command(0x36).unwrap();
            panel.queue_pixels_rgb565(&SECOND).unwrap();
            panel.data(&[0x08]).unwrap();
            panel.queue_pixels_rgb565(&SECOND).unwrap();
            panel.reset(false).unwrap();
            panel.queue_pixels_rgb565(&SECOND).unwrap();
            panel.pixels_rgb565(&[0xabcd]).unwrap();
        }
        6 => {
            panel.queue_pixels_rgb565(&SECOND).unwrap();
            mark(1);
            drop(panel);
            mark(2);
            // Once stopped normally, the next exclusive owner can use both rows.
            let mut replacement = lcd(true).unwrap();
            replacement.queue_pixels_rgb565(&FIRST[..9]).unwrap();
            replacement.flush_pixels().unwrap();
            return 0;
        }
        7 => {
            panel.queue_pixels_rgb565(&SECOND).unwrap();
            mark(1);
            panel.flush_pixels().unwrap();
            mark(2);
        }
        9 => {
            let words = [0xb05f; 243];
            panel.queue_pixels_rgb565(&words).unwrap();
            mark(1);
            panel.flush_pixels().unwrap();
            mark(2);
        }
        11 | 12 => {
            mark(10);
            // SAFETY: SP13 CS is inactive and the fixture has exclusive SPI3.
            let sample = unsafe { panel.qualify_dma() }.unwrap();
            if case == 11 {
                assert_eq!(sample[..2], [1 << 9, 0]);
            } else {
                assert_eq!(sample[..2], [0, 480]);
            }
            mark(11);
            panel.queue_pixels_rgb565(&SECOND).unwrap();
            mark(1);
            panel.flush_pixels().unwrap();
            mark(2);
        }
        _ => return 0x81,
    }
    0
}
