//! A queued row uses static SRAM so cancellation and a stuck channel cannot
//! extend a borrow of a caller-owned pixel slice.
use super::{
    dma_tx::{Fault, Tx, ROW_PIXELS, SRAM},
    Mmio, Spi3Lcd, CRM,
};
use crate::{engine::Engine, BusTiming, Error};
use at32f4xx_pac::at32f423::DMA1;
use core::{
    mem::size_of,
    ptr::addr_of_mut,
    slice,
    sync::atomic::{AtomicBool, Ordering},
};

type Rows = [[u16; ROW_PIXELS]; 2];
static mut ROWS: Rows = [[0; ROW_PIXELS]; 2];
static ROWS_CLAIMED: AtomicBool = AtomicBool::new(false);

#[derive(PartialEq, Eq)]
enum Transfer {
    Idle,
    Pending,
    Stuck,
}

pub(super) struct Pipeline {
    tx: Tx,
    next: usize,
    transfer: Transfer,
}

impl<T: BusTiming> Spi3Lcd<T> {
    /// Run a whole row with the panel deselected before its first reset.
    /// A stopped channel and an idle SPI allow fallback to polling because
    /// no display transaction has started. Never retry a partial panel write.
    ///
    /// # Safety
    /// Call immediately after enable_dma with CS high and no other SPI users.
    pub unsafe fn qualify_dma(&mut self) -> Result<[u32; 3], Error> {
        let dma = self.dma.as_mut().ok_or(Error::DmaUnavailable)?;
        if dma.transfer != Transfer::Idle {
            return Err(Error::DmaUnavailable);
        }
        let spi = &self.engine.registers.spi;
        let budget = self.engine.poll_budget();
        // SAFETY: statically initialized SRAM, exclusively claimed by enable_dma.
        unsafe {
            dma.tx
                .start(spi, addr_of_mut!(ROWS).cast(), (ROW_PIXELS * 2) as u16)
        };
        dma.transfer = Transfer::Pending;
        let result = dma
            .tx
            .wait(budget.saturating_mul(core::num::NonZeroU32::new(8).unwrap()));
        let sample = dma.tx.snapshot(spi);
        if !dma.tx.stop(spi, budget) {
            dma.transfer = Transfer::Stuck;
            self.engine.abort();
            return Err(Error::DmaChannelStillEnabled);
        }
        dma.transfer = Transfer::Idle;
        if let Err(error) = self.engine.finish_transaction() {
            self.engine.abort();
            return Err(error);
        }
        if result.is_err() || sample[1] != 0 {
            self.dma = None;
        }
        Ok(sample)
    }

    /// Enable asynchronous pixel queuing on DMA1 channel 3.
    ///
    /// # Safety
    /// Take exclusive ownership of DMA1, its channels and DMAMUX for the
    /// lifetime of this backend. DMA1 and SPI3 clocks must stay enabled.
    /// Serialize CRM writes against its other users. No interrupt or other
    /// context may drive these peripherals or issue SPI3 DMA requests.
    pub unsafe fn enable_dma(&mut self, dma: DMA1, crm: &mut CRM) -> Result<(), Error> {
        self.engine.healthy()?;
        let start = addr_of_mut!(ROWS) as usize;
        if self.dma.is_some()
            || !(SRAM.start..=SRAM.end - size_of::<Rows>()).contains(&start)
            || self
                .engine
                .registers
                .spi
                .ctrl2()
                .read()
                .dmaten()
                .is_enabled()
        {
            return Err(Error::DmaUnavailable);
        }
        ROWS_CLAIMED
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .map_err(|_| Error::DmaUnavailable)?;
        let Some(tx) = Tx::from_quiescent(dma, crm) else {
            ROWS_CLAIMED.store(false, Ordering::Release);
            return Err(Error::DmaUnavailable);
        };
        self.dma = Some(Pipeline {
            tx,
            next: 0,
            transfer: Transfer::Idle,
        });
        Ok(())
    }
}

impl Pipeline {
    pub(super) fn queue(
        &mut self,
        engine: &mut Engine<Mmio, impl BusTiming>,
        pixels: &[u16],
    ) -> Result<(), Error> {
        engine.healthy()?;
        for chunk in pixels.chunks(ROW_PIXELS) {
            // Only the other row may be in use by DMA. Limit the temporary
            // reference to this exact row and end the borrow before starting DMA.
            let row = unsafe { addr_of_mut!(ROWS).cast::<u16>().add(self.next * ROW_PIXELS) };
            let output = unsafe { slice::from_raw_parts_mut(row, chunk.len()) };
            for (word, pixel) in output.iter_mut().zip(chunk) {
                *word = pixel.to_be();
            }
            self.flush(engine)?;
            if let Err(error) = engine.begin_transaction(true) {
                engine.abort();
                return Err(error);
            }
            // Each row is exclusively reserved for the DMA channel until
            // shutdown is confirmed, including after errors or Drop.
            unsafe {
                self.tx.start(
                    &engine.registers.spi,
                    row.cast(),
                    (chunk.len() * size_of::<u16>()) as u16,
                );
            }
            self.transfer = Transfer::Pending;
            self.next ^= 1;
        }
        Ok(())
    }

    #[inline(never)]
    pub(super) fn flush(&mut self, engine: &mut Engine<Mmio, impl BusTiming>) -> Result<(), Error> {
        if self.transfer != Transfer::Pending {
            return engine.healthy();
        }
        let budget = engine.poll_budget();
        // A full row takes 61,440 core cycles at 150 MHz / 9.375 MHz SPI.
        // The ordinary per-byte poll limit can expire before that transfer.
        // Give a whole row its own finite budget, even with fast MMIO reads.
        let dma_result = self
            .tx
            .wait(budget.saturating_mul(core::num::NonZeroU32::new(8).unwrap()));
        let result = if self.tx.stop(&engine.registers.spi, budget) {
            self.transfer = Transfer::Idle;
            match dma_result {
                Ok(()) => engine.finish_transaction(),
                Err(Fault::Transfer) => Err(Error::DmaFault),
                Err(Fault::Timeout) => Err(Error::DmaTimeout),
            }
        } else {
            self.transfer = Transfer::Stuck;
            Err(Error::DmaChannelStillEnabled)
        };
        if result.is_err() {
            engine.abort();
        }
        result
    }
}

impl Drop for Pipeline {
    fn drop(&mut self) {
        // A failed stop deliberately keeps both SRAM rows reserved until reboot.
        if self.transfer == Transfer::Idle {
            ROWS_CLAIMED.store(false, Ordering::Release);
        }
    }
}
