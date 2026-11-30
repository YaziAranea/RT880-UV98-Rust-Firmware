use super::*;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

pub(super) struct CaptureJob {
    cancel: Arc<AtomicBool>,
    receiver: Receiver<Result<bool, LocalizedText>>,
    output: PathBuf,
}

impl FirmwarePane {
    pub(super) fn start_operator_capture(&mut self, ctx: &egui::Context) {
        let lang = self.language;
        let Some(output) = rfd::FileDialog::new()
            .set_file_name("operator.uv98profile")
            .add_filter(
                tr!(lang, "Профиль настроек", "Operator profile", "Bedienprofil"),
                &["uv98profile"],
            )
            .save_file()
        else {
            return;
        };
        let port = self.port.trim().to_ascii_uppercase();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        let path = output.clone();
        let ctx = ctx.clone();
        let (sender, receiver) = mpsc::channel();
        let result = thread::Builder::new()
            .name("operator-profile-capture".into())
            .spawn(move || {
                let result = firmware::operator_profile::capture(&port, &path, &worker_cancel);
                let _ = sender.send(result);
                ctx.request_repaint();
            });
        self.armed = false;
        self.finished = false;
        self.error = result.is_err();
        if let Err(error) = result {
            self.message = error.to_string().into();
            return;
        }
        self.operator_capture = Some(CaptureJob {
            cancel,
            receiver,
            output,
        });
        self.message = msg!(
            "Выключите рацию. Удерживая EXIT, включите её без PTT. Отпустите EXIT после сохранения профиля. Ожидание до 45 с.",
            "Turn off the radio. Hold EXIT and power it on with PTT released. Release EXIT once the profile is saved. Wait up to 45 s.",
            "Schalten Sie das Funkgerät aus. Halten Sie EXIT gedrückt und schalten Sie es ohne PTT ein. Lassen Sie EXIT nach dem Speichern los. Wartezeit bis zu 45 s."
        );
    }

    pub(super) fn poll_operator_capture(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.operator_capture else {
            return;
        };
        let result = match job.receiver.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(100));
                return;
            }
            Err(TryRecvError::Disconnected) => Err(msg!(
                "Чтение профиля завершилось без результата.",
                "Profile capture ended without a result.",
                "Die Profilerfassung endete ohne Ergebnis."
            )),
        };
        self.error = result.is_err();
        self.message = match result {
            Ok(true) => msgf!(
                "Профиль настроек сохранён в {}. COM-порт закрыт.",
                "Operator profile saved to {}. The COM port is closed.",
                "Bedienprofil unter {} gespeichert. Der COM-Port ist geschlossen.",
                job.output.display()
            ),
            Ok(false) => msg!(
                "Чтение профиля отменено. COM-порт закрыт.",
                "Profile capture cancelled. The COM port is closed.",
                "Profilerfassung abgebrochen. Der COM-Port ist geschlossen."
            ),
            Err(error) => error,
        };
        self.operator_capture = None;
    }

    pub(super) fn operator_capture_controls(&self, ui: &mut egui::Ui) {
        let Some(job) = &self.operator_capture else {
            return;
        };
        if ui
            .add_enabled(
                !job.cancel.load(Ordering::Relaxed),
                egui::Button::new(tr!(
                    self.language,
                    "Отменить чтение профиля",
                    "Cancel profile capture",
                    "Profilerfassung abbrechen",
                )),
            )
            .clicked()
        {
            job.cancel.store(true, Ordering::Relaxed);
        }
    }
}
