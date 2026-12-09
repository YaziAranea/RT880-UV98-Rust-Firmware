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
        if let Err(error) = result {
            self.armed = false;
            self.error = true;
            self.message = error.to_string().into();
            return;
        }
        self.begin_operator_capture(CaptureJob {
            cancel,
            receiver,
            output,
        });
    }

    // A separate read must not turn a completed transfer into an apparent
    // cleanup failure, or permit another erase without a new BIN choice.
    fn begin_operator_capture(&mut self, job: CaptureJob) {
        self.armed = false;
        self.error = false;
        self.operator_capture = Some(job);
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

#[cfg(test)]
#[test]
fn profile_capture_keeps_previous_transfer_success() {
    for lang in Language::ALL {
        let mut pane = super::tests::pane_without_file_or_port();
        pane.set_language(lang);
        let ctx = egui::Context::default();
        let (send, receive) = mpsc::channel();
        pane.receiver = Some(receive);
        send.send(Event::Progress(Progress {
            phase: LocalizedText::default(),
            completed_blocks: 246,
            total_blocks: 246,
            destructive_started: true,
            final_ack_received: true,
        }))
        .unwrap();
        send.send(Event::Finished(Ok(FlashReport {
            confirmed_blocks: 246,
            total_blocks: 246,
        })))
        .unwrap();
        pane.poll(&ctx);
        assert!(pane.finished && pane.transfer_acknowledged());

        let (send, receiver) = mpsc::channel();
        pane.begin_operator_capture(CaptureJob {
            cancel: Arc::new(AtomicBool::new(false)),
            receiver,
            output: "offline.uv98profile".into(),
        });
        assert!(pane.finished && pane.busy() && !pane.armed);
        send.send(Ok(true)).unwrap();
        pane.poll(&ctx);
        assert!(pane.finished && pane.transfer_acknowledged());
        assert!(!pane.error && !pane.busy() && !pane.armed);
        assert!(pane.message.as_str(lang).contains("offline.uv98profile"));
        assert!(pane.check_transfer_selection().is_err());

        let mut frame = ctx.run_ui(egui::RawInput::default(), |ui| pane.ui(ui, false));
        frame.textures_delta.clear();
        let mut texts = Vec::new();
        for shape in &frame.shapes {
            crate::ui_language_tests::collect_text(&shape.shape, &mut texts);
        }
        let correction = tr!(
            lang,
            "Не повторяйте запись",
            "Do not reflash",
            "Nicht wegen eines Abschlussfehlers"
        );
        assert!(
            !texts.iter().any(|line| line.contains(correction)),
            "{texts:?}"
        );
    }
}
