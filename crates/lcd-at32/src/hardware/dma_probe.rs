//! Manual test of one RGB565 row over DMA1 channel 3, opt-in on ARM.
//! The production pixel path still uses polling. See tools/lcd_dma_budget.py.
use super::{Spi3Lcd, CRM, SPI3};
use crate::BusTiming;
use at32f4xx_pac::at32f423::DMA1;
use core::{num::NonZeroU32, ops::Range};

const SPI3_TX_REQUEST: u32 = 15;
const CH3_REQUEST_FLAGS: u32 = 0x0f << 8;
const DMA_COMPLETE: u32 = 1 << 9;
const DMA_ERROR: u32 = 1 << 11;
// DTD=1 (memory to peripheral), MINCM=1. Byte widths, normal mode, no IRQs.
const DMA_CONFIG: u32 = (1 << 4) | (1 << 7);
const SRAM: Range<usize> = 0x2000_0000..0x2000_c000;
const ROW_BYTES: usize = 240 * 2;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Display(crate::Error),
    InvalidSource,
    DmaBusy,
    DmaFault,
    DmaTimeout,
    ChannelStillEnabled,
}

impl From<crate::Error> for Error {
    fn from(error: crate::Error) -> Self {
        Self::Display(error)
    }
}

/// Owns DMA1 for the test. DMA2 and the current SPI3 clock are untouched.
pub struct Spi3TxProbe(DMA1);

impl Spi3TxProbe {
    /// Route the SPI3 transmit request to DMA1 channel 3.
    ///
    /// # Safety
    /// The CPU must own DMA1, including all its channels and DMAMUX, until
    /// the probe is dropped. Ensure the clock stays enabled. No IRQ, custom
    /// MMIO or other execution context may access DMA1 or issue SPI3 DMA
    /// requests. CRM writes must be serialized against other CRM users.
    pub unsafe fn from_quiescent(dma: DMA1, crm: &mut CRM) -> Result<Self, Error> {
        crm.ahben1().modify(|_, w| w.dma1().set_bit());
        let _ = crm.ahben1().read().bits();
        if dma
            .channel_iter()
            .any(|ch| ch.ctrl().read().chen().is_enabled())
        {
            return Err(Error::DmaBusy);
        }
        dma.dma_muxsel().modify(|_, w| w.tbl_sel().set_bit());
        dma.muxc3ctrl()
            .write(|w| unsafe { w.bits(SPI3_TX_REQUEST) });
        Ok(Self(dma))
    }
}

impl<T: BusTiming> Spi3Lcd<T> {
    /// Send one already encoded RGB565 row in the current panel window.
    /// Record DWT cycles around this call and the existing polling path.
    ///
    /// The supplied bytes must reside in SRAM and remain immutable for the
    /// life of the application. A static shared slice keeps its source valid
    /// even if the peripheral does not acknowledge a disable request.
    ///
    /// # Safety
    /// The caller must establish the panel window and data-write command,
    /// and account for the row separately from the production Display driver
    /// (which tracks remaining pixels). The SPI3/LCD and DMA1 safety contracts
    /// still apply. For a bench trial, select a dedicated rectangle and keep
    /// the RF path inactive. On error reinitialize the bus and panel before
    /// using the polling path again.
    pub unsafe fn probe_dma_rgb565(
        &mut self,
        dma: &mut Spi3TxProbe,
        bytes: &'static [u8],
        budget: NonZeroU32,
    ) -> Result<(), Error> {
        let start = bytes.as_ptr() as usize;
        if !(2..=ROW_BYTES).contains(&bytes.len())
            || !bytes.len().is_multiple_of(2)
            || !SRAM.contains(&start)
            || start + bytes.len() > SRAM.end
        {
            return Err(Error::InvalidSource);
        }
        let channel = dma.0.channel3();
        if channel.ctrl().read().chen().is_enabled()
            || self
                .engine
                .registers
                .spi
                .ctrl2()
                .read()
                .dmaten()
                .is_enabled()
        {
            return Err(Error::DmaBusy);
        }

        // Existing transaction owns CS/DC, drains SPI after DMA feeds its
        // final byte, and poisons SPI on error instead of retrying a partial row.
        self.engine.transfer_with(true, false, |bus| {
            let spi = &bus.registers.spi;
            let upload = ActiveRow {
                dma: &dma.0,
                spi,
                stopped: false,
            };
            dma.0.clr().write(|w| unsafe { w.bits(CH3_REQUEST_FLAGS) });
            channel
                .paddr()
                .write(|w| unsafe { w.bits(SPI3::ptr() as u32 + 0x0c) });
            channel.maddr().write(|w| unsafe { w.bits(start as u32) });
            channel
                .dtcnt()
                .write(|w| unsafe { w.bits(bytes.len() as u16) });
            // Order CPU writes to the source before enabling peripheral access.
            // No cache maintenance is needed on the Cortex-M4 AT32F423.
            unsafe { core::arch::asm!("dmb sy", options(nostack, preserves_flags)) };
            channel.ctrl().write(|w| unsafe { w.bits(DMA_CONFIG | 1) });
            spi.ctrl2().modify(|_, w| w.dmaten().enable());

            for _ in 0..budget.get() {
                let status = dma.0.sts().read().bits();
                if status & DMA_ERROR != 0 {
                    return upload.complete(Err(Error::DmaFault));
                }
                if status & DMA_COMPLETE != 0 {
                    return upload.complete(Ok(()));
                }
            }
            upload.complete(Err(Error::DmaTimeout))
        })
    }
}

struct ActiveRow<'a> {
    dma: &'a DMA1,
    spi: &'a SPI3,
    stopped: bool,
}

impl ActiveRow<'_> {
    fn stop(&mut self) {
        self.spi.ctrl2().modify(|_, w| w.dmaten().disable());
        self.dma.channel3().ctrl().modify(|_, w| w.chen().disable());
        self.stopped = self.dma.channel3().ctrl().read().chen().is_disabled();
        self.dma
            .clr()
            .write(|w| unsafe { w.bits(CH3_REQUEST_FLAGS) });
    }

    fn complete(mut self, result: Result<(), Error>) -> Result<(), Error> {
        self.stop();
        if self.stopped {
            result
        } else {
            Err(Error::ChannelStillEnabled)
        }
    }
}

impl Drop for ActiveRow<'_> {
    fn drop(&mut self) {
        if !self.stopped {
            self.stop();
        }
    }
}
