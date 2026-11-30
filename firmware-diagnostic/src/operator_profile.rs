use uv98_boot_log::{hardware::TxLogger, Frame};
use uv98_settings_store::{operator_profile as profile, MenuBytes, Settings};

#[used]
#[no_mangle]
static UV98_OPERATOR_PROFILE: [u8; 12] = profile::MAGIC;

pub fn unavailable(log: &mut TxLogger) {
    let _ = log.emit(Frame::new(profile::UNAVAILABLE_FRAME, [0; 3]));
}

#[cold]
#[inline(never)]
pub fn emit(log: &mut TxLogger, settings: &Settings, positions: [u32; 2], menu: &MenuBytes) {
    // SAFETY: this fixed byte array is in readable Flash. A volatile access
    // retains the marker so CPS can identify a compatible journal layout.
    let magic = unsafe { core::ptr::read_volatile(&raw const UV98_OPERATOR_PROFILE) };
    let words = profile::encode(
        core::array::from_fn(|index| u32::from_le_bytes(magic.as_chunks::<4>().0[index])),
        super::expected_calibration_digest(),
        settings,
        positions,
        menu,
    );
    for (index, &details) in words.as_chunks::<3>().0.iter().enumerate() {
        super::feed();
        if log
            .emit(Frame::new(profile::FIRST_FRAME + index as u32, details))
            .is_err()
        {
            break;
        }
    }
}
