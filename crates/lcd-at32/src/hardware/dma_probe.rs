//! Manual test of one RGB565 row over DMA1 channel 3, opt-in on ARM.
//! Available independently of the DMA pipeline. See tools/lcd_dma_budget.py.
use super::{
    dma_tx::{Fault, Tx, ROW_PIXELS, SRAM},
    Spi3Lcd, CRM, SPI3,
};
use crate::BusTiming;
use at32f4xx_pac::at32f423::DMA1;
use core::num::NonZeroU32;

const ROW_BYTES: usize = ROW_PIXELS * 2;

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
pub struct Spi3TxProbe(Tx);

impl Spi3TxProbe {
    /// Route the SPI3 transmit request to DMA1 channel 3.
    ///
    /// # Safety
    /// The CPU must own DMA1, including all its channels and DMAMUX, until
    /// the probe is dropped. Ensure the clock stays enabled. No IRQ, custom
    /// MMIO or other execution context may access DMA1 or issue SPI3 DMA
    /// requests. CRM writes must be serialized against other CRM users.
    pub unsafe fn from_quiescent(dma: DMA1, crm: &mut CRM) -> Result<Self, Error> {
        Tx::from_quiescent(dma, crm).map(Self).ok_or(Error::DmaBusy)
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
        if dma.0.busy(&self.engine.registers.spi) {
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
            unsafe { dma.0.start(spi, bytes.as_ptr(), bytes.len() as u16) };
            upload.complete(dma.0.wait(budget).map_err(|fault| match fault {
                Fault::Transfer => Error::DmaFault,
                Fault::Timeout => Error::DmaTimeout,
            }))
        })
    }
}

struct ActiveRow<'a> {
    dma: &'a Tx,
    spi: &'a SPI3,
    stopped: bool,
}

impl ActiveRow<'_> {
    fn stop(&mut self) {
        self.stopped = self.dma.stop(self.spi, NonZeroU32::MIN);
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
