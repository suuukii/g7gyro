//! The window: choose a mode, change settings and try the controller.

use crate::{modes, service, tray};
use config::Mode;
use control::{Calibration, Input, Link, PadStatus, Request, Settings, Status};
use eframe::egui::{
    self, Color32, ComboBox, Context, CornerRadius, Frame, Margin, ProgressBar, RichText,
    ScrollArea, Sense, Slider, Stroke, Ui, Vec2, ViewportBuilder, vec2,
};
use g7_proto::Button;
use std::{
    error::Error,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};
use win_device::{close_tray, controller_connected, focus_window, starts_with_windows};

pub const TITLE: &str = "g7gyro";
const ACCENT: Color32 = Color32::from_rgb(0x2D, 0xD4, 0xBF);
const WARNING: Color32 = Color32::from_rgb(0xF5, 0x9E, 0x0B);
const PANEL: Color32 = Color32::from_rgb(0x1E, 0x24, 0x2C);
const SELECTED: Color32 = Color32::from_rgb(0x17, 0x3B, 0x3A);

/// While the test page is showing.
const FAST: Duration = Duration::from_millis(33);
const SLOW: Duration = Duration::from_millis(700);
const SETTLE: Duration = Duration::from_millis(300);
const RESTART: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Mode,
    Settings,
    Test,
}

/// What the background thread last saw.
struct View {
    status: Option<Status>,
    summary: String,
    /// Changes once the service accepted them.
    settings: Settings,
    error: Option<String>,
}

struct Shared {
    view: Mutex<View>,
    fast: AtomicBool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn run() -> Result<(), Box<dyn Error>> {
    if focus_window(TITLE) {
        return Ok(());
    }
    let icon =
        egui::IconData { rgba: modes::icon(), width: modes::ICON_SIDE, height: modes::ICON_SIDE };
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title(TITLE)
            .with_icon(icon)
            .with_inner_size([720.0, 600.0])
            .with_min_inner_size([560.0, 420.0]),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(TITLE, options, Box::new(|cc| Ok(Box::new(Window::new(&cc.egui_ctx)?))))?;
    Ok(())
}

struct Window {
    shared: Arc<Shared>,
    requests: Sender<Request>,
    page: Page,
    /// The slider's value and when it last moved, until it is sent.
    sensitivity: Option<(f32, Instant)>,
    starts_with_windows: bool,
}

impl Window {
    fn new(context: &Context) -> std::io::Result<Self> {
        style(context);
        let view = View {
            status: None,
            summary: "Procurando o controle...".into(),
            settings: service::saved(),
            error: None,
        };
        let shared = Arc::new(Shared { view: Mutex::new(view), fast: AtomicBool::new(false) });
        let (requests, receiver) = channel();
        thread::Builder::new().name("service".into()).spawn({
            let (shared, context) = (shared.clone(), context.clone());
            move || follow(&shared, &receiver, &context)
        })?;
        Ok(Self {
            shared,
            requests,
            page: Page::Mode,
            sensitivity: None,
            starts_with_windows: starts_with_windows(),
        })
    }

    fn send(&self, request: Request) {
        // The thread only ends together with the window.
        let _ = self.requests.send(request);
    }
}

/// Asks the service about its state, so that the window never waits for it.
fn follow(shared: &Shared, requests: &Receiver<Request>, context: &Context) {
    let mut started: Option<Instant> = None;
    loop {
        let wait = if shared.fast.load(Ordering::Relaxed) { FAST } else { SLOW };
        let mut error = None;
        match requests.recv_timeout(wait) {
            Ok(request) => {
                error = Some(service::send(&request).err());
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let status = service::status();
        let settings = status.as_ref().map_or_else(service::saved, |s| s.settings.clone());
        // Windows starts the service when the controller connects. This covers a
        // service that was stopped by hand or failed meanwhile.
        if status.is_none()
            && started.is_none_or(|at| at.elapsed() >= RESTART)
            && controller_connected()
        {
            started = Some(Instant::now());
            error = error.or_else(|| service::start().err().map(Some));
        }
        let summary = tray::summary(status.as_ref());
        {
            let mut view = lock(&shared.view);
            (view.status, view.settings, view.summary) = (status, settings, summary);
            if let Some(error) = error {
                view.error = error;
            }
        }
        context.request_repaint();
    }
}

impl eframe::App for Window {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let shared = self.shared.clone();
        let view = lock(&shared.view);
        egui::CentralPanel::default().show(ui, |ui| {
            header(ui, &view);
            ui.horizontal(|ui| {
                for (page, name) in
                    [(Page::Mode, "Modo"), (Page::Settings, "Configurar"), (Page::Test, "Testar")]
                {
                    ui.selectable_value(&mut self.page, page, RichText::new(name).size(16.0));
                }
            });
            ui.separator();
            if let Some(error) = &view.error {
                ui.colored_label(WARNING, error);
            }
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| match self.page {
                Page::Mode => self.mode_page(ui, &view),
                Page::Settings => self.settings_page(ui, &view),
                Page::Test => {
                    if test_page(ui, &view) {
                        self.send(Request::Vibrate);
                    }
                }
            });
        });
        let visible = ui.input(|input| !input.viewport().minimized.unwrap_or(false));
        shared.fast.store(self.page == Page::Test && visible, Ordering::Relaxed);
    }
}

impl Window {
    fn mode_page(&self, ui: &mut Ui, view: &View) {
        for mode in Mode::ALL {
            let selected = view.settings.mode == mode;
            let (fill, stroke) = if selected {
                (SELECTED, Stroke::new(1.5, ACCENT))
            } else {
                (PANEL, Stroke::new(1.5, PANEL))
            };
            let card = Frame::new()
                .fill(fill)
                .stroke(stroke)
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(12));
            let response = card
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(
                        egui::Label::new(RichText::new(modes::name(mode)).size(17.0).strong())
                            .selectable(false),
                    );
                    ui.add(egui::Label::new(modes::description(mode)).selectable(false));
                })
                .response
                .interact(Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            response.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::Role::RadioButton,
                    true,
                    selected,
                    modes::name(mode),
                )
            });
            if response.clicked() && !selected {
                self.send(Request::Apply(Settings { mode, ..view.settings.clone() }));
            }
            ui.add_space(2.0);
        }
        ui.add_space(6.0);
        ui.weak("Nos modos com controle virtual, o G7 comum fica escondido dos jogos. Se ele aparecer em dobro, desligue e ligue o controle.");
        ui.weak(
            "Fechar esta janela não desliga nada: o g7gyro continua no ícone perto do relógio.",
        );
        if ui.button("Fechar e desligar o g7gyro").clicked() {
            // The icon's process turns everything off and closes this window.
            if !close_tray() {
                let _ = service::set_open(false);
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        ui.weak("Para trocar sem abrir esta janela: botão direito no ícone perto do relógio > Switch mode.");
    }

    fn settings_page(&mut self, ui: &mut Ui, view: &View) {
        ui.heading("Giroscópio");
        let mut value = self.sensitivity.map_or(view.settings.gyro_sensitivity, |(value, _)| value);
        let slider = Slider::new(&mut value, 0.1..=10.0)
            .logarithmic(true)
            .fixed_decimals(2)
            .suffix("×")
            .text("sensibilidade");
        let response = ui.add(slider);
        if response.changed() {
            self.sensitivity = Some((value, Instant::now()));
        }
        if let Some((gyro_sensitivity, moved)) = self.sensitivity {
            // One request per change, not one per pixel of the drag.
            if !response.dragged() && moved.elapsed() >= SETTLE {
                self.sensitivity = None;
                self.send(Request::Apply(Settings { gyro_sensitivity, ..view.settings.clone() }));
            } else {
                ui.request_repaint_after(SETTLE);
            }
        }
        ui.weak("1× é o movimento real. Se o jogo tiver ajuste próprio, prefira o dele.");
        ui.add_space(8.0);
        self.calibration(ui, view);

        ui.add_space(14.0);
        ui.heading("Botões traseiros");
        if view.settings.mode == Mode::Steam {
            ui.label("No modo Steam, L4, R4, L5 e R5 são configurados na própria Steam.");
        } else {
            ui.label("O que cada botão aperta:");
        }
        let mut paddles = view.settings.paddles.clone();
        ui.add_enabled_ui(view.settings.mode != Mode::Steam, |ui| {
            egui::Grid::new("paddles").num_columns(4).spacing([16.0, 8.0]).show(ui, |ui| {
                paddle(ui, "L4", &mut paddles.l4);
                paddle(ui, "R4", &mut paddles.r4);
                ui.end_row();
                paddle(ui, "L5", &mut paddles.l5);
                paddle(ui, "R5", &mut paddles.r5);
                ui.end_row();
            });
        });
        if paddles != view.settings.paddles {
            self.send(Request::Apply(Settings { paddles, ..view.settings.clone() }));
        }

        ui.add_space(14.0);
        ui.heading("Vibração");
        let mut trigger_vibration = view.settings.trigger_vibration;
        if ui.checkbox(&mut trigger_vibration, "Vibrar os gatilhos (LT e RT)").changed() {
            self.send(Request::Apply(Settings { trigger_vibration, ..view.settings.clone() }));
        }
        ui.weak("Só o modo DualSense usa os gatilhos. A vibração comum do controle não muda.");

        ui.add_space(14.0);
        ui.heading("Windows");
        if ui
            .checkbox(&mut self.starts_with_windows, "Mostrar o ícone ao iniciar o Windows")
            .changed()
        {
            // Shows what really happened, also when it failed.
            let _ = tray::toggle_autostart();
            self.starts_with_windows = starts_with_windows();
        }
        ui.weak("A leitura do controle liga e desliga sozinha quando ele sai da dock ou volta.");
    }

    fn calibration(&self, ui: &mut Ui, view: &View) {
        let state = view.status.as_ref().map(|s| (s.link == Link::Connected, s.calibration));
        let (connected, calibration) = state.unwrap_or_default();
        let running = calibration == Calibration::Running;
        ui.horizontal(|ui| {
            let button = egui::Button::new("Calibrar repouso");
            if ui.add_enabled(connected && !running, button).clicked() {
                self.send(Request::Calibrate);
            }
            match calibration {
                _ if !connected => ui.weak("Conecte o controle para calibrar."),
                Calibration::Idle => ui.weak("Deixe o controle parado numa mesa antes."),
                Calibration::Running => ui.label("Medindo, não mexa no controle..."),
                Calibration::Done => ui.colored_label(ACCENT, "Calibrado."),
                Calibration::Moved => {
                    ui.colored_label(WARNING, "O controle se mexeu. Tente de novo na mesa.")
                }
            };
        });
    }
}

fn header(ui: &mut Ui, view: &View) {
    let connected = view.status.as_ref().is_some_and(|s| s.link == Link::Connected);
    ui.horizontal(|ui| {
        let (area, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
        let color = if connected { ACCENT } else { Color32::GRAY };
        ui.painter().circle_filled(area.center(), 5.0, color);
        ui.label(RichText::new(&view.summary).size(18.0).strong());
    });
    let Some(status) = &view.status else { return };
    if let Link::Waiting(reason) = &status.link {
        ui.weak(reason);
    }
    match &status.pad {
        PadStatus::Unplugged => {}
        PadStatus::Plugged => {
            let text =
                format!("Controle virtual ligado no modo {}.", modes::name(view.settings.mode));
            ui.weak(text);
        }
        PadStatus::Blocked => {
            ui.colored_label(
                WARNING,
                "Controle virtual desligado enquanto o jogo ou o cliente da Riot estiver aberto.",
            );
        }
        PadStatus::Failed(problem) => {
            ui.colored_label(WARNING, format!("Controle virtual indisponível: {problem}."));
        }
    }
    if let Some(problem) = &status.dsu_problem {
        ui.colored_label(WARNING, format!("Servidor dos emuladores parado: {problem}."));
    }
}

fn paddle(ui: &mut Ui, name: &str, target: &mut Option<Button>) {
    ui.strong(name);
    let label = target.map_or("nada", button_name);
    ComboBox::from_id_salt(name).selected_text(label).show_ui(ui, |ui| {
        ui.selectable_value(target, None, "nada");
        for button in Button::ALL.into_iter().filter(|b| !is_paddle(*b)) {
            ui.selectable_value(target, Some(button), button_name(button));
        }
    });
}

fn is_paddle(button: Button) -> bool {
    matches!(button, Button::L4 | Button::R4 | Button::L5 | Button::R5)
}

fn button_name(button: Button) -> &'static str {
    use Button::*;
    match button {
        A => "A",
        B => "B",
        X => "X",
        Y => "Y",
        Lb => "LB",
        Rb => "RB",
        Lt => "LT",
        Rt => "RT",
        View => "View",
        Menu => "Menu",
        L3 => "L3",
        R3 => "R3",
        Guide => "Xbox",
        Share => "Share",
        L4 => "L4",
        R4 => "R4",
        L5 => "L5",
        R5 => "R5",
        Up => "Cima",
        Down => "Baixo",
        Left => "Esquerda",
        Right => "Direita",
    }
}

/// Returns whether the vibration test was clicked.
fn test_page(ui: &mut Ui, view: &View) -> bool {
    let Some(input) = view.status.as_ref().and_then(|status| status.input.as_ref()) else {
        ui.add_space(20.0);
        ui.label("Ligue o controle para testar. Os valores aparecem aqui ao vivo.");
        return false;
    };
    let mut vibrate = false;
    ui.horizontal(|ui| {
        stick(ui, "Analógico esquerdo", [input.sticks[0], input.sticks[1]]);
        ui.add_space(12.0);
        stick(ui, "Analógico direito", [input.sticks[2], input.sticks[3]]);
        ui.add_space(12.0);
        ui.vertical(|ui| {
            for (name, value) in ["LT", "RT"].into_iter().zip(input.triggers) {
                ui.label(name);
                let bar = ProgressBar::new(f32::from(value) / 255.0).text(value.to_string());
                ui.add(bar.fill(ACCENT.gamma_multiply(0.6)));
            }
            vibrate = ui.button("Testar vibração").clicked();
        });
    });
    ui.add_space(8.0);
    buttons(ui, input);
    ui.add_space(8.0);
    ui.strong("Giroscópio");
    for (name, value) in
        ["Para cima/baixo", "Para os lados", "Inclinação"].into_iter().zip(input.gyro_dps)
    {
        centred_bar(ui, name, value, 360.0, "°/s");
    }
    ui.add_space(8.0);
    ui.strong("Acelerômetro");
    for (name, value) in ["X", "Y", "Z"].into_iter().zip(input.accel_g) {
        centred_bar(ui, name, value, 2.0, "g");
    }
    ui.add_space(8.0);
    let charging = if input.charging { ", carregando" } else { "" };
    ui.weak(format!("{:.1} leituras por segundo{charging}", input.rate_hz));
    vibrate
}

fn buttons(ui: &mut Ui, input: &Input) {
    ui.strong("Botões");
    ui.horizontal_wrapped(|ui| {
        for button in Button::ALL {
            let pressed = input.buttons.contains(&button);
            let (fill, text) =
                if pressed { (ACCENT, Color32::BLACK) } else { (PANEL, Color32::GRAY) };
            // A fixed size, so that the row wraps between the labels.
            let (area, _) = ui.allocate_exact_size(vec2(76.0, 26.0), Sense::hover());
            ui.painter().rect_filled(area, CornerRadius::same(5), fill);
            let font = egui::TextStyle::Button.resolve(ui.style());
            let align = egui::Align2::CENTER_CENTER;
            ui.painter().text(area.center(), align, button_name(button), font, text);
        }
    });
}

fn stick(ui: &mut Ui, name: &str, [x, y]: [u8; 2]) {
    ui.vertical(|ui| {
        ui.label(name);
        let (area, _) = ui.allocate_exact_size(Vec2::splat(110.0), Sense::hover());
        let (centre, radius) = (area.center(), area.width() / 2.0 - 8.0);
        let offset = |v: u8| (f32::from(v) - 128.0) / 128.0 * radius;
        ui.painter().circle_filled(centre, radius + 6.0, PANEL);
        ui.painter().circle_filled(centre + vec2(offset(x), offset(y)), 8.0, ACCENT);
    });
}

/// A bar that grows to either side of zero.
fn centred_bar(ui: &mut Ui, name: &str, value: f32, full: f32, unit: &str) {
    ui.horizontal(|ui| {
        ui.add_sized([120.0, 18.0], egui::Label::new(name));
        let width = (ui.available_width() - 110.0).max(60.0);
        let (area, _) = ui.allocate_exact_size(vec2(width, 14.0), Sense::hover());
        let round = CornerRadius::same(4);
        ui.painter().rect_filled(area, round, PANEL);
        let end = area.center() + vec2((value / full).clamp(-1.0, 1.0) * width / 2.0, 0.0);
        let filled = egui::Rect::from_two_pos(
            egui::pos2(area.center().x, area.top()),
            egui::pos2(end.x, area.bottom()),
        );
        ui.painter().rect_filled(filled, round, ACCENT);
        ui.monospace(format!("{value:>7.1} {unit}"));
    });
}

fn style(context: &Context) {
    context.set_theme(egui::Theme::Dark);
    context.all_styles_mut(|style| {
        style.visuals.override_text_color = Some(Color32::from_gray(225));
        style.visuals.weak_text_color = Some(Color32::from_gray(165));
        style.visuals.selection.bg_fill = Color32::from_rgb(0x0F, 0x76, 0x6E);
        style.spacing.item_spacing = vec2(8.0, 7.0);
        style.spacing.button_padding = vec2(10.0, 5.0);
        style.spacing.slider_width = 260.0;
        for font in style.text_styles.values_mut() {
            font.size *= 1.1;
        }
    });
}
