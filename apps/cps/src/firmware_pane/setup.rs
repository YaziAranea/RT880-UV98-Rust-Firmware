//! First installation only. Uses the ordinary read-only acquisition and flash
//! workers. No port is opened by navigation, language changes or file checks.
use super::{
    firmware, FirmwarePane, Language, LocalizedText, PreparedImage, ACCENT, ERROR, WARNING,
};
use crate::radio::RadioPane;
use eframe::egui::{self, Color32, RichText};
use std::{
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const STOCK_URL: &str = "https://raw.githubusercontent.com/nicsure/RT880-FlasherX/915545ae89f4a7547f6cea37408a5ba1d48e21f6/RT-880_Upgrade_V1_16_250915.bin";
// The guided path is pinned to the three verified R64 templates. The advanced Firmware tab
// still handles other supported originals, custom images and recovery.
const R64: [&str; 3] = [
    "9a611c066bc4946ba9d81f828c4b497953f54cb07a729c033a18c17661e6ef28",
    "2064d3a5abf9a8daa423aa921e08b82c6eead7aca23ced8c7860cbe43bc86991",
    "dcf05c87bc1bbfa80127c6f4523ff6aae5e9a5770da087ccd2fa015050319021",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Check,
    Backup,
    Prepare,
    Write,
}
struct Backup {
    manifest: PathBuf,
    hash: String,
    port: String,
}
pub(crate) struct Wizard {
    step: Step,
    board: bool,
    channels: bool,
    stock: Option<PathBuf>,
    normal: bool,
    ports: Vec<String>,
    read_target: Option<Vec<u16>>,
    port: String,
    folder: Option<PathBuf>,
    reader: RadioPane,
    backup: Option<Backup>,
    duplicate: bool,
    firmware_lang: Language,
    source: PathBuf,
    writer: FirmwarePane,
    error: Option<LocalizedText>,
    #[cfg(test)]
    pub(crate) annotate: bool,
}

// A DOS target can reveal a remapped COM number. It cannot identify the
// radio at the other end of a programming cable. Never probe by sending data.
fn port_target(port: &str) -> Result<Vec<u16>, LocalizedText> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Storage::FileSystem::QueryDosDeviceW;
        let name: Vec<_> = port.encode_utf16().chain([0]).collect();
        let mut buf = vec![0u16; 4096];
        // SAFETY: name is NUL-terminated. buf has room for the supplied length.
        let n = unsafe { QueryDosDeviceW(name.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) };
        if n == 0 {
            return Err(crate::radio::localize_port_list_error(
                &std::io::Error::last_os_error(),
            ));
        }
        buf.truncate(n as usize);
        buf.truncate(buf.iter().position(|c| *c == 0).unwrap_or(buf.len()));
        if buf.is_empty() {
            return Err(incomplete());
        }
        Ok(buf)
    }
    #[cfg(not(windows))]
    {
        let _ = port;
        Err(incomplete())
    }
}

fn require_same_target(before: Option<&[u16]>, now: &[u16]) -> Result<(), LocalizedText> {
    if !now.is_empty() && before == Some(now) {
        return Ok(());
    }
    Err(msg!("Назначение COM-порта изменилось. Подключите прежний кабель и заново считайте снимок.",
        "The COM mapping changed. Reconnect the original cable and repeat the backup.",
        "Die COM-Zuordnung hat sich geändert. Ursprüngliches Kabel anschließen und Sicherung wiederholen."))
}

fn pick_bin() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .add_filter("BIN", &["bin"])
        .pick_file()
}

pub(crate) fn guide_url(doc: &str, lang: Language) -> String {
    format!(
        "https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r64/docs/{doc}.{}.md",
        lang.code()
    )
}

fn bundled(lang: Language) -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_owned))
        .unwrap_or_default()
        .join("firmware")
        .join(format!("UV98-r64-{}.bin", lang.code()))
}

fn check_stock(path: &Path) -> Result<(), LocalizedText> {
    if firmware::prepare(path)?.sha256 != firmware::STOCK_SHA256 {
        return Err(msg!(
            "Нужен исходный заводской BIN 1.16. Сверка не пройдена.",
            "Select the original stock 1.16 BIN. Checksum mismatch.",
            "Originale Werks-BIN 1.16 wählen. Die Prüfsumme stimmt nicht."
        ));
    }
    Ok(())
}
fn original(path: &Path, lang: Language) -> Result<PreparedImage, LocalizedText> {
    let image = firmware::prepare(path)?;
    if let Some(actual) = Language::ALL
        .into_iter()
        .find(|l| image.sha256 == R64[l.index()])
    {
        if actual != lang {
            return Err(msgf!(
                "Это шаблон R64 для языка {}. Выбран язык {}. Смените язык или выберите соответствующий BIN.",
                "This R64 template is for {}. The selected language is {}. Change the language or choose the matching BIN.",
                "Diese R64-Vorlage ist für {}. Ausgewählt ist {}. Sprache wechseln oder passende BIN wählen.",
                actual.autonym(), lang.autonym()
            ));
        }
    }
    if image.sha256 != R64[lang.index()] || !image.is_personalization_source() {
        return Err(msg!(
            "SHA-256 не совпал с исходным шаблоном R64 выбранного языка. Для другого выпуска используйте его инструкции, не подменяйте BIN в мастере.",
            "Not the pinned R64 template for this language. Follow the other release’s instructions instead of replacing the wizard BIN.",
            "Keine geprüfte R64-Vorlage für diese Sprache. Bei einer anderen Version deren Anleitung verwenden, nicht die BIN des Assistenten ersetzen."
        ));
    }
    Ok(image)
}
fn incomplete() -> LocalizedText {
    msg!(
        "Завершите предыдущие шаги и проверьте выбранный порт.",
        "Complete the earlier steps and check the selected port.",
        "Vorherige Schritte abschließen und gewählten Port prüfen."
    )
}

impl Wizard {
    pub(crate) fn new(lang: Language) -> Self {
        let writer = FirmwarePane {
            image: None,
            selected_path: None,
            ..FirmwarePane::default()
        };
        Self {
            step: Step::Check,
            board: false,
            channels: false,
            stock: None,
            normal: false,
            ports: vec![],
            read_target: None,
            port: String::new(),
            folder: None,
            reader: RadioPane::default(),
            backup: None,
            duplicate: false,
            firmware_lang: lang,
            source: bundled(lang),
            writer,
            error: None,
            #[cfg(test)]
            annotate: false,
        }
    }
    pub(crate) fn busy(&self) -> bool {
        self.reader.busy() || self.writer.busy()
    }
    pub(crate) fn close_blocked(&mut self) {
        if self.reader.busy() {
            self.reader.cancel();
        }
        if self.writer.busy() {
            self.writer.close_blocked();
        }
    }
    fn checked(&self) -> bool {
        self.board && self.channels && self.stock.is_some()
    }
    fn stock_ok(&self) -> Result<(), LocalizedText> {
        if !self.checked() {
            return Err(incomplete());
        }
        check_stock(self.stock.as_deref().ok_or_else(incomplete)?)
    }
    fn back(&mut self) {
        if self.busy()
            || self.writer.finished
            || self
                .writer
                .progress
                .as_ref()
                .is_some_and(|p| p.final_ack_received)
        {
            return;
        }
        self.error = None;
        self.writer.armed = false;
        self.writer.image = None;
        self.writer.error = false;
        self.writer.progress = None;
        self.writer.session_dir = None;
        self.step = match self.step {
            Step::Write => Step::Prepare,
            Step::Prepare | Step::Backup => {
                self.backup = None;
                self.duplicate = false;
                self.normal = false;
                if self.step == Step::Prepare {
                    Step::Backup
                } else {
                    Step::Check
                }
            }
            Step::Check => Step::Check,
        };
    }
    fn read(&mut self, ctx: &egui::Context) -> Result<(), LocalizedText> {
        if self.step != Step::Backup
            || self.busy()
            || !self.normal
            || !self.ports.contains(&self.port)
            || self.writer.preview
        {
            return Err(incomplete());
        }
        self.stock_ok()?;
        self.read_target = Some(port_target(&self.port)?);
        self.backup = None;
        self.duplicate = false;
        self.reader.start_full(
            ctx,
            &self.port,
            self.folder.as_deref().ok_or_else(incomplete)?,
        )
    }
    fn poll(&mut self, ctx: &egui::Context) {
        let reading = self.reader.busy();
        self.reader.poll(ctx);
        self.writer.poll(ctx);
        if reading && !self.reader.busy() {
            self.normal = false;
            match self.reader.setup_result() {
                Ok((manifest, hash)) => {
                    self.backup = Some(Backup {
                        manifest,
                        hash,
                        port: self.port.clone(),
                    });
                    self.step = Step::Prepare;
                    self.error = None;
                }
                Err(e) => self.error = Some(e),
            }
        }
    }
    fn bound_backup(&self) -> Result<&Backup, LocalizedText> {
        let b = self.backup.as_ref().ok_or_else(incomplete)?;
        if !self.duplicate
            || self.port.is_empty()
            || self.port != b.port
            || !self.ports.contains(&self.port)
            || self.busy()
            || self.writer.preview
        {
            return Err(incomplete());
        }
        self.stock_ok()?;
        Ok(b)
    }
    fn prepare(&mut self) -> Result<(), LocalizedText> {
        if self.step != Step::Prepare {
            return Err(incomplete());
        }
        let b = self.bound_backup()?;
        let folder = self.folder.as_deref().ok_or_else(incomplete)?;
        let image = original(&self.source, self.firmware_lang)?;
        firmware::profile::check_setup_backup(&b.manifest, &b.hash, None)?;
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let output = folder.join(format!("UV98-personal-{stamp}-{}", std::process::id()));
        let personal = firmware::profile::personalize(&image, &b.manifest, &output)?;
        firmware::profile::check_setup_backup(&b.manifest, &b.hash, Some(&personal))?;
        self.writer.port = b.port.clone();
        self.writer.logs_parent = folder.to_owned();
        self.writer.armed = false;
        self.writer.set_prepared(personal);
        self.step = Step::Write;
        Ok(())
    }
    fn preflight(&self) -> Result<(), LocalizedText> {
        if self.step != Step::Write
            || self
                .writer
                .progress
                .as_ref()
                .is_some_and(|p| p.final_ack_received)
            || self.writer.finished
            || !self.writer.armed
            || self.writer.port != self.port
        {
            return Err(incomplete());
        }
        let b = self.bound_backup()?;
        let image = self.writer.image.as_ref().ok_or_else(incomplete)?;
        firmware::profile::check_setup_backup(&b.manifest, &b.hash, Some(image))
    }
    fn write(&mut self, ctx: &egui::Context) -> Result<(), LocalizedText> {
        let result = self.preflight().and_then(|()| {
            let ports = uv98_radio_read::list_ports()
                .map_err(|e| crate::radio::localize_port_list_error(&e))?;
            if !ports.contains(&self.port) {
                return Err(msg!(
                    "Порт исчез. Подключите тот же кабель в прежний USB-разъём.",
                    "Port missing. Reconnect the same cable to the original USB socket.",
                    "Port fehlt. Dasselbe Kabel am bisherigen USB-Anschluss anschließen."
                ));
            }
            require_same_target(self.read_target.as_deref(), &port_target(&self.port)?)?;
            self.writer.start(ctx, false)
        });
        self.writer.armed = false;
        result
    }
}

const TEAL: Color32 = Color32::from_rgb(21, 105, 105);
fn action(ui: &mut egui::Ui, text: &str, enabled: bool, destructive: bool) -> egui::Response {
    let color = if destructive {
        Color32::from_rgb(158, 57, 38)
    } else {
        TEAL
    };
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(text).strong().color(Color32::WHITE))
            .fill(color)
            .min_size(egui::vec2(0., 37.)),
    )
}
fn path_label(ui: &mut egui::Ui, path: &Path) {
    ui.add(
        egui::Label::new(
            RichText::new(path.display().to_string())
                .monospace()
                .color(ACCENT),
        )
        .wrap(),
    );
}
impl Wizard {
    fn point(&self, _ui: &egui::Ui, _r: &egui::Response) {
        #[cfg(test)]
        if self.annotate {
            let end = _r.rect.right_center() + egui::vec2(7., 0.);
            _ui.painter().arrow(
                end + egui::vec2(44., 0.),
                egui::vec2(-44., 0.),
                egui::Stroke::new(3.5, WARNING),
            );
        }
    }
    pub(crate) fn show(&mut self, ui: &mut egui::Ui, l: Language) -> bool {
        self.poll(ui.ctx());
        let mut exit = false;
        egui::CentralPanel::default().show(ui, |ui| {
            ui.visuals_mut().widgets.noninteractive.fg_stroke.color =
                Color32::from_rgb(211, 226, 233);
            egui::ScrollArea::vertical()
                .id_salt(("install", self.step as u8))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.add_space(10.);
                    ui.horizontal(|ui| {
                        ui.heading(tr!(
                            l,
                            "Первая установка",
                            "First installation",
                            "Erstinstallation"
                        ));
                        ui.label(RichText::new("R64 BETA  /  RT-880  ·  UV-98 Plus").color(ACCENT));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add_enabled(
                                    !self.busy(),
                                    egui::Button::new(tr!(
                                        l,
                                        "Закрыть мастер",
                                        "Close wizard",
                                        "Assistent schließen"
                                    )),
                                )
                                .clicked()
                            {
                                exit = true;
                            }
                        });
                    });
                    ui.add_space(8.);
                    let labels = [
                        tr!(l, "Проверка", "Compatibility", "Kompatibilität"),
                        tr!(l, "Резервная копия", "Backup", "Sicherung"),
                        tr!(l, "Подготовка", "Prepare image", "Image erstellen"),
                        tr!(l, "Запись", "Write firmware", "Schreiben"),
                    ];
                    ui.columns(4, |cols| {
                        for (i, col) in cols.iter_mut().enumerate() {
                            let current = i == self.step as usize;
                            let fill = if current {
                                TEAL
                            } else {
                                Color32::from_rgb(33, 51, 61)
                            };
                            egui::Frame::new()
                                .fill(fill)
                                .corner_radius(6.)
                                .inner_margin(10)
                                .show(col, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.label(
                                        RichText::new(format!("0{}   {}", i + 1, labels[i]))
                                            .strong()
                                            .color(if current { Color32::WHITE } else { ACCENT }),
                                    );
                                });
                        }
                    });
                    ui.add_space(10.);
                    egui::Frame::new()
                        .fill(Color32::from_rgb(25, 40, 48))
                        .corner_radius(8.)
                        .inner_margin(18)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 11.;
                            match self.step {
                                Step::Check => self.check_ui(ui, l),
                                Step::Backup => self.backup_ui(ui, l),
                                Step::Prepare => self.prepare_ui(ui, l),
                                Step::Write => self.write_ui(ui, l),
                            }
                            if let Some(e) = &self.error {
                                ui.colored_label(ERROR, e.as_str(l));
                            }
                        });
                    if self.step != Step::Check
                        && !self.busy()
                        && !self.writer.finished
                        && !self
                            .writer
                            .progress
                            .as_ref()
                            .is_some_and(|p| p.final_ack_received)
                    {
                        ui.add_space(4.);
                        if ui.button(tr!(l, "Назад", "Back", "Zurück")).clicked() {
                            self.back();
                        }
                    }
                });
        });
        exit && !self.busy()
    }
    fn check_ui(&mut self, ui: &mut egui::Ui, l: Language) {
        ui.heading(tr!(
            l,
            "На рации заводская прошивка?",
            "Is the radio running stock firmware?",
            "Läuft noch die Werksfirmware?"
        ));
        ui.label(tr!(l,"Мастер только для первой установки R64 со стока. Если уже установлена Rust, закройте мастер: на вкладке «Прошивка» сохраните профиль и выберите шаблон нужного выпуска и языка.",
            "This wizard only installs R64 from stock. Already running Rust? Close it, save your profile on the Firmware tab and select the template for the release and language you want.",
            "Nur für die Erstinstallation von R64 ab Werksfirmware. Rust bereits installiert? Assistent schließen, unter Firmware das Profil sichern und die Vorlage der gewünschten Version und Sprache wählen."));
        ui.colored_label(WARNING,tr!(l,"Название модели не гарантирует совместимость. Сверьте ревизию платы с производителем. Если не уверены, остановитесь. Неверный образ может вывести рацию из строя.",
            "The model name alone is insufficient. Confirm the board revision with the manufacturer. If unsure, stop. An incompatible image can disable the radio.",
            "Die Modellbezeichnung allein reicht nicht. Platinenrevision beim Hersteller prüfen. Im Zweifel abbrechen. Ein falsches Image kann das Gerät unbrauchbar machen."));
        ui.checkbox(
            &mut self.board,
            tr!(
                l,
                "Подтверждаю совместимость платы AT32F423",
                "I confirmed that this AT32F423 board revision is compatible",
                "Ich habe die Kompatibilität dieser AT32F423-Platine geprüft"
            ),
        );
        ui.checkbox(
            &mut self.channels,
            tr!(
                l,
                "Каналы сохранены в штатной программе (.880dmf или .98pdmf)",
                "I saved my channels in the original software (.880dmf or .98pdmf)",
                "Kanäle in der Originalsoftware gesichert (.880dmf oder .98pdmf)"
            ),
        );
        ui.separator();
        ui.label(tr!(l,"Для возврата нужен заводской файл этой ревизии. Сохраните его на компьютере. CPS проверит контрольную сумму.",
            "For recovery, save the stock file for this board revision on your computer. CPS checks its checksum.",
            "Die passende Werksdatei für die Wiederherstellung auf dem PC speichern. CPS prüft die Prüfsumme."));
        ui.hyperlink_to(
            tr!(
                l,
                "Скачать заводской BIN 1.16",
                "Download stock BIN 1.16",
                "Werks-BIN 1.16 herunterladen"
            ),
            STOCK_URL,
        );
        let r = ui.button(tr!(
            l,
            "Проверить заводской BIN…",
            "Check stock BIN…",
            "Werks-BIN prüfen…"
        ));
        self.point(ui, &r);
        if r.clicked() {
            if let Some(path) = pick_bin() {
                self.stock = None;
                self.error = check_stock(&path).err();
                if self.error.is_none() {
                    self.stock = Some(path);
                }
            }
        }
        if let Some(p) = &self.stock {
            path_label(ui, p);
        }
        if action(ui, tr!(l, "Далее", "Next", "Weiter"), self.checked(), false).clicked() {
            self.error = self.stock_ok().err();
            if self.error.is_none() {
                self.step = Step::Backup;
            }
        }
    }
    fn backup_ui(&mut self, ui: &mut egui::Ui, l: Language) {
        ui.heading(tr!(
            l,
            "Сохраните данные с рации",
            "Save the radio’s data",
            "Daten des Funkgeräts sichern"
        ));
        ui.label(tr!(l,"Зарядите аккумулятор, подключите кабель, включите рацию обычным способом. На экране должны быть частоты или каналы. Закройте другие программы для рации.",
            "Charge the battery, connect the cable and switch on normally. Look for frequencies or channels on the screen. Close all other radio software.",
            "Akku laden, Kabel anschließen und normal einschalten. Frequenzen oder Kanäle müssen sichtbar sein. Andere Funkprogramme schließen."));
        ui.label(tr!(l,"Не знаете порт? Сравните список с кабелем и без него до начала чтения. Выберите появившийся порт.",
            "Unsure which port? Before reading, compare the list with and without the cable. Select the port that appears.",
            "Port unbekannt? Vor dem Lesen die Liste mit und ohne Kabel vergleichen. Den neu erschienenen Port wählen."));
        ui.add_enabled_ui(!self.reader.busy(), |ui|{
            ui.horizontal_wrapped(|ui|{
                if ui.button(tr!(l,"Найти порты","Find ports","Ports suchen")).clicked(){
                    self.port.clear();self.ports.clear();self.normal=false;
                    self.error=None;
                    match uv98_radio_read::list_ports(){
                        Ok(ports) if ports.is_empty()=>self.error=Some(msg!("Кабель не найден. Проверьте USB и драйвер.","No port found. Check USB and the cable driver.","Kein Port gefunden. USB und Treiber prüfen.")),
                        Ok(ports)=>self.ports=ports,
                        Err(e)=>self.error=Some(crate::radio::localize_port_list_error(&e)),
                    }
                }
                egui::ComboBox::from_id_salt("setup-port").width(150.).selected_text(
                    if self.port.is_empty(){tr!(l,"Выберите порт","Select port","Port wählen")}else{&self.port})
                    .show_ui(ui,|ui|{for p in &self.ports{
                        if ui.selectable_value(&mut self.port,p.clone(),p).changed(){self.normal=false;}
                    }});
            });
            if ui.button(tr!(l,"Папка для копии…","Backup folder…","Sicherungsordner…")).clicked(){
                if let Some(p)=rfd::FileDialog::new().pick_folder(){ self.folder=Some(p); }
            }
            if let Some(p)=&self.folder{path_label(ui,p);}
            ui.checkbox(&mut self.normal,tr!(l,"Рация включена без PTT, штатная программа закрыта","Radio switched on without PTT, stock software closed","Ohne PTT eingeschaltet, Originalsoftware geschlossen"));
            ui.label(tr!(l,"CPS дважды прочитает 4 МиБ памяти и сравнит копии. Не нажимайте кнопки и не отсоединяйте кабель.",
                "CPS reads 4 MiB twice and compares both copies. Leave the keys and cable alone.",
                "CPS liest 4 MiB zweimal und vergleicht beide Kopien. Keine Taste drücken und Kabel angeschlossen lassen."));
            let r=action(ui,tr!(l,"Считать и сверить","Read and verify","Lesen und prüfen"),self.normal && !self.port.is_empty() && self.folder.is_some(),false);
            self.point(ui,&r);
            if r.clicked(){self.error=self.read(ui.ctx()).err();}
        });
        if let Some(path) = self
            .reader
            .setup_directory()
            .filter(|_| self.reader.busy() || self.error.is_some())
        {
            path_label(ui, path);
        }
        if self.reader.busy() {
            if let Some(p) = self.reader.setup_progress() {
                let ratio = p.completed_blocks as f32 / p.total_blocks.max(1) as f32;
                ui.add(egui::ProgressBar::new(ratio).text(trf!(
                    l,
                    "Чтение {}/2 · {} из {}",
                    "Reading {}/2 · {} of {}",
                    "Lesen {}/2 · {} von {}",
                    p.pass,
                    p.completed_blocks,
                    p.total_blocks
                )));
            } else {
                ui.spinner();
            }
            if ui
                .button(tr!(
                    l,
                    "Отменить чтение",
                    "Cancel reading",
                    "Lesen abbrechen"
                ))
                .clicked()
            {
                self.reader.cancel();
            }
        }
    }

    fn prepare_ui(&mut self, ui: &mut egui::Ui, l: Language) {
        ui.heading(tr!(
            l,
            "Подготовьте файл для этой рации",
            "Prepare a file for this radio",
            "Datei für dieses Funkgerät erstellen"
        ));
        ui.colored_label(
            ACCENT,
            tr!(
                l,
                "Два чтения совпали. Снимок сохранён. Порт закрыт.",
                "The two reads match. Backup saved. Port closed.",
                "Beide Kopien stimmen überein. Sicherung gespeichert. Port geschlossen."
            ),
        );
        if let Some(b) = &self.backup {
            path_label(ui, b.manifest.parent().unwrap_or(&b.manifest));
        }
        ui.label(tr!(l,"Скопируйте всю указанную папку и заводской BIN на другой носитель. Снимок содержит настройки и калибровки. Не публикуйте его.",
            "Copy the entire folder above and the stock BIN to a second drive. The backup contains settings and calibration. Keep it private.",
            "Den gesamten Ordner und die Werks-BIN auf einen zweiten Datenträger kopieren. Die Sicherung enthält Einstellungen und Kalibrierdaten. Nicht veröffentlichen."));
        ui.checkbox(
            &mut self.duplicate,
            tr!(
                l,
                "Я сохранил вторую копию снимка и заводского BIN",
                "I saved a second copy of the backup and stock BIN",
                "Zweite Kopie der Sicherung und der Werks-BIN gespeichert"
            ),
        );
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.strong(tr!(
                l,
                "Язык рации",
                "Radio language",
                "Sprache am Funkgerät"
            ));
            for option in Language::ALL {
                if ui
                    .selectable_value(&mut self.firmware_lang, option, option.autonym())
                    .changed()
                {
                    self.source = bundled(option);
                    self.error = None;
                }
            }
        });
        let shown = self.source.clone();
        #[cfg(test)]
        let shown = if self.annotate {
            PathBuf::from(format!(
                "R64/firmware/UV98-r64-{}.bin",
                self.firmware_lang.code()
            ))
        } else {
            shown
        };
        path_label(ui, &shown);
        if !self.source.is_file() {
            ui.colored_label(WARNING,tr!(l,"Нет файла. Распакуйте полный комплект R64 или выберите исходный BIN выбранного языка.",
                "File missing. Extract the full R64 package or choose the original BIN for this language.",
                "Datei fehlt. R64-Komplettpaket entpacken oder die Original-BIN dieser Sprache wählen."));
        }
        if ui
            .button(tr!(l, "Выбрать BIN…", "Select BIN…", "BIN wählen…"))
            .clicked()
        {
            if let Some(path) = pick_bin() {
                self.source = path;
                self.error = None;
            }
        }
        ui.label(tr!(l,"CPS сама возьмёт данные из снимка и создаст рядом отдельную папку. На этом шаге запись в рацию не выполняется.",
            "CPS uses the backup automatically and creates a separate folder beside it. This step only creates files on the PC.",
            "CPS verwendet die Sicherung automatisch und legt daneben einen eigenen Ordner an. Dieser Schritt erstellt nur Dateien auf dem PC."));
        let r = action(
            ui,
            tr!(l, "Подготовить образ", "Prepare image", "Image erstellen"),
            self.duplicate && self.source.is_file(),
            false,
        );
        self.point(ui, &r);
        if r.clicked() {
            self.error = self.prepare().err();
        }
    }
    fn write_ui(&mut self, ui: &mut egui::Ui, l: Language) {
        let w = &mut self.writer;
        if w.finished {
            ui.heading(tr!(
                l,
                "Запись завершена",
                "Writing complete",
                "Schreiben abgeschlossen"
            ));
            ui.colored_label(ACCENT, w.message.as_str(l));
            ui.label(tr!(l,"Дождитесь запуска. Если экран остался тёмным, выключите рацию на 3 секунды и включите без PTT. Проверьте R64 в меню и свои каналы. Сохраните обе копии.",
                "Wait for startup. If the screen stays dark, switch off for 3 seconds and turn on without PTT. Check R64 in the menu and verify your channels. Keep both backups.",
                "Start abwarten. Bleibt das Display dunkel, für 3 Sekunden ausschalten und ohne PTT einschalten. R64 im Menü und Kanäle prüfen. Beide Sicherungen behalten."));
        } else if w.busy() {
            ui.heading(tr!(
                l,
                "Идёт запись. Не отключайте питание и кабель.",
                "Writing. Keep power and cable connected.",
                "Schreibvorgang läuft. Strom und Kabel nicht trennen."
            ));
            ui.label(w.message.as_str(l));
            if let Some(p) = &w.progress {
                ui.add(
                    egui::ProgressBar::new(
                        p.completed_blocks as f32 / p.total_blocks.max(1) as f32,
                    )
                    .text(format!(
                        "{}   {} / {}",
                        p.phase.as_str(l),
                        p.completed_blocks,
                        p.total_blocks
                    )),
                );
            } else {
                ui.spinner();
            }
        } else if w.progress.as_ref().is_some_and(|p| p.final_ack_received) {
            ui.heading(tr!(
                l,
                "Проверьте запуск рации",
                "Check radio startup",
                "Gerätestart prüfen"
            ));
            ui.colored_label(WARNING, w.message.as_str(l));
            ui.label(tr!(l,
                        "Загрузчик подтвердил всю передачу. Ошибка при закрытии порта или сохранении журнала. Проверьте запуск, не повторяйте запись вслепую.",
                        "The bootloader confirmed the transfer. Closing the port or saving the log failed. Check startup before any retry.",
                        "Der Bootloader hat die Übertragung bestätigt. Fehler beim Schließen des Ports oder Speichern des Protokolls. Vor erneutem Schreiben den Start prüfen."));
        } else {
            ui.heading(tr!(
                l,
                "Переключите эту же рацию в загрузчик",
                "Start the bootloader on this same radio",
                "Bootloader am selben Gerät starten"
            ));
            ui.label(format!(
                "{}   /   R64   /   {}",
                w.port,
                self.firmware_lang.autonym()
            ));
            if let Some(image) = &w.image {
                path_label(ui, &image.path);
            }
            if w.error {
                ui.colored_label(ERROR, w.message.as_str(l));
                let detail=match w.progress.as_ref(){
                    Some(p) if p.destructive_started =>tr!(l,
                        "Стирание могло начаться. Передача не подтверждена. Проверьте журнал и соединение. Автоповтора нет.",
                        "Erasure may have started. Transfer unconfirmed. Check the log and cable. No automatic retry.",
                        "Löschen möglicherweise begonnen. Übertragung unbestätigt. Protokoll und Kabel prüfen. Keine automatische Wiederholung."),
                    _=>tr!(l,"Проверьте причину выше. Автоматического повтора нет.","Check the error above. No automatic retry.","Fehler oben prüfen. Keine automatische Wiederholung."),
                };
                ui.label(detail);
            }
            ui.label(tr!(
                l,
                "1. Выключите рацию, оставьте кабель подключённым.",
                "1. Switch off the radio and leave the cable connected.",
                "1. Gerät ausschalten und Kabel angeschlossen lassen."
            ));
            ui.label(tr!(
                l,
                "2. Зажмите верхнюю PTT и включите рацию. Через 2–3 секунды отпустите PTT.",
                "2. Hold the upper PTT and power on. Release PTT after 2–3 seconds.",
                "2. Obere PTT gedrückt halten und einschalten. PTT nach 2–3 Sekunden loslassen."
            ));
            ui.label(tr!(l,"3. Экран тёмный, зелёный индикатор горит. Если видны частоты, не начинайте запись.",
                "3. Confirm a dark screen and a green LED. If you see frequencies, do not write.",
                "3. Display dunkel, grüne LED an. Bei sichtbaren Frequenzen nicht schreiben."));
            ui.colored_label(WARNING,tr!(l,"Первой командой загрузчик стирает приложение и журнал настроек. CPS не может определить, заменили ли рацию на том же кабеле. Дождитесь подтверждения всех 246 блоков и конца передачи.",
                "The first command erases the application and settings journal. CPS cannot detect a different radio on the same cable. Wait for all 246 blocks and final confirmation.",
                "Der erste Befehl löscht Anwendung und Einstellungsjournal. CPS erkennt einen Gerätewechsel am selben Kabel nicht. Alle 246 Blöcke und die Abschlussbestätigung abwarten."));
            ui.checkbox(&mut w.armed,tr!(l,"Та же рация в загрузчике. Я готов стереть старую прошивку","The same radio is in bootloader mode. I am ready to erase the old firmware","Dasselbe Gerät ist im Bootloader. Ich bin bereit, die alte Firmware zu löschen"));
            let r = action(
                ui,
                tr!(
                    l,
                    "Записать прошивку",
                    "Write firmware",
                    "Firmware schreiben"
                ),
                w.armed,
                true,
            );
            self.point(ui, &r);
            if r.clicked() {
                self.error = self.write(ui.ctx()).err();
            }
        }
        if let Some(dir) = &self.writer.session_dir {
            path_label(ui, dir);
        }
    }
}

#[cfg(test)]
mod tests;
