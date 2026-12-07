//! Shared SPI3 TX DMA1 channel 3 setup and shutdown for AT32F423.
use super::{CRM, SPI3};
use at32f4xx_pac::at32f423::DMA1;
use core::{num::NonZeroU32, ops::Range};

const SPI3_TX_REQUEST: u32 = 15;
const CH3_FLAGS: u32 = 0x0f << 8;
const COMPLETE: u32 = 1 << 9;
const ERROR: u32 = 1 << 11;
// DTD=1 (memory to peripheral), MINCM=1. Byte widths, normal mode, no IRQs.
const CONFIG: u32 = (1 << 4) | (1 << 7);
pub(super) const SRAM: Range<usize> = 0x2000_0000..0x2000_c000;
pub(super) const ROW_PIXELS: usize = 240;

pub(super) enum Fault {
    Transfer,
    Timeout,
}

pub(super) struct Tx(DMA1);

impl Tx {
    pub(super) fn from_quiescent(dma: DMA1, crm: &mut CRM) -> Option<Self> {
        crm.ahben1().modify(|_, w| w.dma1().set_bit());
        // Early takeover holds both DMA controllers in reset. Release only
        // our exclusively owned DMA1 and confirm it before touching its mux.
        if crm.ahben1().read().dma1().bit_is_clear() {
            return None;
        }
        crm.ahbrst1().modify(|_, w| w.dma1().clear_bit());
        if crm.ahbrst1().read().dma1().bit_is_set() {
            return None;
        }
        // Entry: DMA1 reset release, DSB SY.
        // Registers: No GPR operands or clobbers.
        // Exit: Continue after prior explicit memory accesses complete.
        // Stack: no stack access
        // Flags: APSR and PRIMASK unchanged
        // Why: Finish the reset write before inspecting the channel enable bits.
        unsafe { core::arch::asm!("dsb sy", options(nostack, preserves_flags)) };
        if dma
            .channel_iter()
            .any(|channel| channel.ctrl().read().chen().is_enabled())
        {
            return None;
        }
        dma.dma_muxsel().modify(|_, w| w.tbl_sel().set_bit());
        dma.muxc3ctrl()
            .write(|w| unsafe { w.bits(SPI3_TX_REQUEST) });
        Some(Self(dma))
    }

    #[cfg(feature = "dma-probe")]
    pub(super) fn busy(&self, spi: &SPI3) -> bool {
        self.0.channel3().ctrl().read().chen().is_enabled()
            || spi.ctrl2().read().dmaten().is_enabled()
    }

    /// The source must occupy DMA-accessible SRAM and stay immutable and live
    /// until the channel has acknowledged disable, even on transfer failure.
    pub(super) unsafe fn start(&self, spi: &SPI3, source: *const u8, len: u16) {
        let channel = self.0.channel3();
        self.0.clr().write(|w| unsafe { w.bits(CH3_FLAGS) });
        channel
            .paddr()
            .write(|w| unsafe { w.bits(SPI3::ptr() as u32 + 0x0c) });
        channel.maddr().write(|w| unsafe { w.bits(source as u32) });
        channel.dtcnt().write(|w| unsafe { w.bits(len) });
        // Order CPU writes to the source before enabling the channel.
        barrier();
        channel.ctrl().write(|w| unsafe { w.bits(CONFIG | 1) });
        spi.ctrl2().modify(|_, w| w.dmaten().enable());
    }

    #[cfg(feature = "dma-pipeline")]
    pub(super) fn snapshot(&self, spi: &SPI3) -> [u32; 3] {
        [
            self.0.sts().read().bits(),
            self.0.channel3().dtcnt().read().bits() as u32,
            spi.sts().read().bits(),
        ]
    }

    pub(super) fn wait(&self, budget: NonZeroU32) -> Result<(), Fault> {
        for _ in 0..budget.get() {
            let status = self.0.sts().read().bits();
            if status & ERROR != 0 {
                return Err(Fault::Transfer);
            }
            if status & COMPLETE != 0 {
                return Ok(());
            }
        }
        Err(Fault::Timeout)
    }

    pub(super) fn stop(&self, spi: &SPI3, budget: NonZeroU32) -> bool {
        spi.ctrl2().modify(|_, w| w.dmaten().disable());
        let channel = self.0.channel3();
        channel.ctrl().modify(|_, w| w.chen().disable());
        let stopped = (0..budget.get()).any(|_| channel.ctrl().read().chen().is_disabled());
        self.0.clr().write(|w| unsafe { w.bits(CH3_FLAGS) });
        barrier();
        stopped
    }
}

#[inline(always)]
fn barrier() {
    // Entry: DMA1 handoff, DMB SY before channel enable and after stop.
    // Registers: No GPR operands or clobbers.
    // Exit: Following data accesses are ordered after prior ones.
    // Stack: no stack access
    // Flags: APSR and PRIMASK unchanged
    // Why: Publish source bytes before DMA can read them and order shutdown before reuse. Only
    //    channel readback confirms disable. This barrier does not wait for SPI to drain.
    // Cortex-M4 AT32F423 has no data cache to maintain.
    unsafe { core::arch::asm!("dmb sy", options(nostack, preserves_flags)) };
}
