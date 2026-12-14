//! Optional stock identity used only when no internal settings are available.
use uv98_settings_store::Settings;

/// A failed NOR read can leave a valid-looking prefix or even a full field.
/// Keep the session usable, but do not let an unknown baseline reach either
/// automatic saves or the operator-profile export. A committed journal does
/// not depend on the stock identity and must not be penalized by an AUX fault.
pub fn resolve<S>(
    stored: Option<Settings>,
    store: &mut Option<S>,
    microphone_gain: u8,
    mut read: impl FnMut(u16, &mut [u8]) -> bool,
) -> Settings {
    if let Some(settings) = stored {
        return settings;
    }
    let mut name = [0xff; 16];
    let mut roger = [0];
    if !read(76, &mut name) || !read(166, &mut roger) {
        *store = None;
        name = [0xff; 16];
        roger = [0];
    }
    Settings {
        name,
        roger_enabled: roger[0] == 3,
        microphone_gain: Some(microphone_gain),
        positions: None,
        voice_shortcut: None,
        menu: None,
    }
}
