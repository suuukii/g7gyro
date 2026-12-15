use crate::{
    report::{Report, Status},
    rig::{Got, Keyboard, Rig, Stop, say},
};
use dsu::{Server, client::Client, protocol::Reply};
use g7_proto::{Button, Buttons, Identity};
use imu::{Calibration, RestMeter, TurnMeter};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    fmt::Write as _,
    fs,
    path::Path,
    thread,
    time::{Duration, Instant},
};
use win_device::{
    Device, Live, LiveError, ctrl_c_pressed, has_focus, list_devices, nexus_running, process_usage,
    watch_ctrl_c, xinput_buttons,
};

const Q_BUTTONS: &str = "2.4 Os botões continuam chegando ao Windows durante a sessão?";
const Q_PROCESSED: &str = "2.3 A telemetria traz os valores do perfil onboard ou os brutos?";
const Q_AXES: &str = "2.2 Eixos e sinais do gyro/acelerômetro";
const Q_SCALE: &str = "2.2 Escala do gyro";
const Q_BACKGROUND: &str = "O movimento continua com outra janela em primeiro plano?";
const Q_NEXUS: &str = "2.3 O Nexus consegue usar o controle quando o g7gyro sai da frente?";

/// Returns whether every check passed. The report is written even on failure.
pub fn run(folder: &Path, phase: u32) -> Result<bool, Box<dyn std::error::Error>> {
    watch_ctrl_c()?;
    fs::create_dir_all(folder.join("captures"))?;
    let (keyboard, window) = Keyboard::new();
    let mut report = Report::new();
    if let Err(e) = window {
        report.check("window", "Janela de testes", Status::Fail, e, Value::Null);
    }
    if let Err(stop) = tests(folder, phase, &keyboard, &mut report) {
        let detail = format!("{stop}. {}", win_device::ChannelStatus::current());
        report.check("aborted", "Testes interrompidos", Status::Fail, detail, Value::Null);
    }
    fs::write(folder.join("hardware.json"), serde_json::to_string_pretty(&report)?)?;
    fs::write(folder.join("hardware.md"), report.markdown())?;
    Ok(report.passed())
}

fn tests(folder: &Path, phase: u32, keyboard: &Keyboard, report: &mut Report) -> Result<(), Stop> {
    while nexus_running() {
        keyboard.ask("O GameSir Nexus está aberto. Feche-o (também na bandeja) e tecle Enter")?;
    }
    for round in 1.. {
        if devices(folder, round, report)? || watch_modes(report)? {
            connection(folder, round, phase, keyboard, report)?;
        }
        report.set_link("geral");
        let again = "Repetir com a outra conexão (cabo/dongle)? Troque agora e responda";
        if !keyboard.yes(again)? {
            break;
        }
    }
    Ok(())
}

/// Returns whether a controller in the right mode is present.
fn devices(folder: &Path, round: u32, report: &mut Report) -> Result<bool, Stop> {
    let devices = list_devices();
    let mut text = String::new();
    for d in &devices {
        let _ = writeln!(text, "{d:#?}");
    }
    fs::write(folder.join(format!("device-{round}.txt")), &text)?;
    let usable = devices.iter().any(|d| d.started && d.identity().may_have_session());
    let products = products(&devices);
    let mut detail = format!("PIDs presentes: {}", products.join(", "));
    if devices.iter().any(|d| !d.identity().is_known()) {
        detail.push_str(" (há um PID desconhecido, que será testado)");
    }
    if !usable {
        let without_imu = [Identity::XInputComposite, Identity::HidGame];
        let advice = if devices.iter().any(|d| without_imu.contains(&d.identity())) {
            "o controle está num modo sem giroscópio. A causa provável é o perfil ativo usar \
             teclas de teclado/mouse ou 1000 Hz"
        } else if devices.iter().any(|d| d.identity() == Identity::Native) {
            "controle no modo nativo (1022). SHARE+MENU troca o modo, mas ATENÇÃO: isso apaga \
             os remapeamentos de teclado/mouse do perfil ativo. Faça backup no Nexus antes"
        } else {
            "nenhum G7 Pro ZZZ (105D/105E) encontrado"
        };
        let _ = write!(detail, " — {advice}");
    }
    let data = json!({ "products": products });
    // Not final: the profile may still be switched in `watch_modes`.
    let status = if usable { Status::Pass } else { Status::Info };
    report.check("devices", "Controle detectado", status, detail, data);
    Ok(usable)
}

fn products(devices: &[Device]) -> Vec<String> {
    let mut products: Vec<_> = devices.iter().map(|d| format!("{:04X}", d.product)).collect();
    products.sort();
    products.dedup();
    products
}

/// Records every USB identity the controller takes while the user switches the
/// onboard profile. Returns whether it reached one with motion data.
fn watch_modes(report: &mut Report) -> Result<bool, Stop> {
    const LIMIT: Duration = Duration::from_secs(90);
    /// Some firmware shows the right identity only for an instant.
    const STABLE: Duration = Duration::from_secs(3);
    say!("\nO controle não está no modo com giroscópio. Vamos trocar o perfil onboard:");
    say!("   segure M e aperte Y; espere uns 10 s. Depois M+B, M+A e M+X, do mesmo jeito.");
    say!("   NÃO use SHARE+MENU, que pode apagar remapeamentos. Acompanho por 90 s.");
    let start = Instant::now();
    let mut timeline: Vec<(f64, String)> = Vec::new();
    let mut usable_since: Option<Instant> = None;
    while start.elapsed() < LIMIT {
        if ctrl_c_pressed() {
            return Err(Stop::Aborted);
        }
        let devices = list_devices();
        let current = products(&devices).join("+");
        if timeline.last().is_none_or(|(_, last)| *last != current) {
            say!("   {:>4.1} s: {current}", start.elapsed().as_secs_f64());
            timeline.push((start.elapsed().as_secs_f64(), current));
        }
        if devices.iter().any(|d| d.started && d.identity().may_have_session()) {
            if usable_since.get_or_insert_with(Instant::now).elapsed() >= STABLE {
                break;
            }
        } else {
            usable_since = None;
        }
        thread::sleep(Duration::from_millis(50));
    }
    let found = usable_since.is_some_and(|t| t.elapsed() >= STABLE);
    let steps: Vec<_> = timeline.iter().map(|(at, ids)| format!("{at:.1} s: {ids}")).collect();
    let verdict = if found { "modo certo encontrado" } else { "nunca ficou em 105D/105E" };
    let detail = format!("{verdict}. {}", steps.join(" → "));
    let data = json!({ "timeline": timeline });
    report.check("modes", "Troca de perfil", Status::from_ok(found), detail, data);
    Ok(found)
}

fn connection(
    folder: &Path,
    round: u32,
    phase: u32,
    keyboard: &Keyboard,
    report: &mut Report,
) -> Result<(), Stop> {
    let focused = keyboard.wait_focus(Duration::from_secs(60))?;
    say!("\nAbrindo a sessão com o controle. Mantenha esta janela em primeiro plano...");
    let live = match Live::open(Duration::from_secs(10)) {
        Ok(live) => live,
        Err(e) => {
            let detail = format!("{e}. {}", win_device::ChannelStatus::current());
            report.check("open", "Abrir o canal GIP", Status::Fail, detail, Value::Null);
            return Ok(());
        }
    };
    let (link, file) = match live.identity() {
        Identity::ZzzWired => ("cabo", "cable"),
        Identity::ZzzDongle => ("dongle", "dongle"),
        _ => ("PID novo", "new-id"),
    };
    report.set_link(link);
    let capture = folder.join("captures").join(format!("{file}-{round}.bin"));
    let mut rig = Rig::new(live, &capture, keyboard)?;
    let result = session(&mut rig, phase, report);
    if let Err(Stop::Device(e)) = &result {
        let detail = format!(
            "{e}. janela em foco: no início={focused}, agora={}, perdeu o foco={}; {}",
            has_focus(),
            rig.lost_focus,
            rig.live.status()
        );
        report.check("session", "Sessão estável", Status::Fail, detail, Value::Null);
    }
    rig.finish()?;
    match result {
        Err(Stop::Device(_)) | Ok(()) => {}
        Err(stop) => return Err(stop),
    }
    if wants(phase, 1) {
        after_release(keyboard, report)?;
    }
    Ok(())
}

fn wants(phase: u32, test: u32) -> bool {
    phase == 0 || phase == test
}

fn session(rig: &mut Rig, phase: u32, report: &mut Report) -> Result<(), Stop> {
    let first = rig.pump(Duration::from_secs(10), |got| match got {
        Got::Sample(sample) => Some(sample.telemetry),
        Got::Pad(_) => None,
    })?;
    let Some(first) = first else {
        return Err(Stop::Device(LiveError::Silent));
    };
    let battery = first.battery_percent.map_or("desconhecida".into(), |b| format!("{b}%"));
    let detail = format!("sim; bateria {battery}, carregando: {}", first.charging);
    report.check("telemetry", "Telemetria 0x10 recebida", Status::Pass, detail, Value::Null);

    let bias = rest(rig, report)?;
    if wants(phase, 2) {
        axes(rig, report)?;
        turns(rig, bias, report)?;
    }
    if wants(phase, 1) {
        buttons(rig, report)?;
    }
    if wants(phase, 3) {
        dsu_output(rig, report)?;
    }
    stream(rig, report);
    background(rig, report)
}

fn rest(rig: &mut Rig, report: &mut Report) -> Result<[f64; 3], Stop> {
    for _ in 0..3 {
        rig.wait_enter("Deixe o controle parado numa mesa, sem tocar nele, e tecle")?;
        rig.pump(Duration::from_secs(1), |_| None::<()>)?;
        let mut meter = RestMeter::default();
        rig.pump(Duration::from_secs(3), |got| {
            if let Got::Sample(s) = got {
                meter.push(s.telemetry.gyro, s.telemetry.accel);
            }
            None::<()>
        })?;
        let Some(rest) = meter.finish() else { continue };
        if !rest.still {
            say!("   O controle se mexeu; vamos tentar de novo.");
            continue;
        }
        let norm = rest.accel_mean.iter().map(|v| v * v).sum::<f64>().sqrt();
        let detail = format!(
            "bias {:.1?} contagens, ruído {:.1?}, aceleração média {:.0?} (|a| = {norm:.0}; \
             8192 = 1 g)",
            rest.gyro_bias, rest.gyro_noise, rest.accel_mean
        );
        let gravity_ok = (7300.0..9000.0).contains(&norm);
        let data = json!({
            "bias": rest.gyro_bias, "noise": rest.gyro_noise, "accel": rest.accel_mean,
            "samples": rest.samples,
        });
        report.check("rest", "Repouso", Status::from_ok(gravity_ok), detail, data);
        return Ok(rest.gyro_bias);
    }
    let detail = "não consegui medir: o controle se mexeu nas três tentativas";
    report.check("rest", "Repouso", Status::Fail, detail, Value::Null);
    Ok([0.0; 3])
}

/// Expected direction: index into X, Y, Z and sign.
type Direction = (usize, f32);

fn axes(rig: &mut Rig, report: &mut Report) -> Result<(), Stop> {
    const MOVES: [(&str, &str, Direction, Option<Direction>); 3] = [
        ("pitch", "LEVANTE A FRENTE (gatilhos para cima) uns 45°", (0, 1.0), Some((2, -1.0))),
        (
            "roll",
            "INCLINE PARA A ESQUERDA (lado esquerdo para baixo) uns 45°",
            (2, 1.0),
            Some((0, 1.0)),
        ),
        ("yaw", "GIRE PARA A ESQUERDA, mantendo-o na horizontal, uns 45°", (1, 1.0), None),
    ];
    say!("\nAgora os eixos. Segure o controle como se fosse jogar.");
    let mut all_ok = true;
    let mut opposite = 0;
    let mut answer = String::new();
    for (name, instruction, gyro_expected, accel_expected) in MOVES {
        rig.wait_enter("Segure o controle na horizontal, parado, e tecle")?;
        say!("   {instruction} e segure nessa posição.");
        let mut angle = [0.0f32; 3];
        let mut last = None;
        let reached = rig.pump(Duration::from_secs(10), |got| {
            let Got::Sample(s) = got else { return None };
            let now = s.pad.timestamp_us;
            let dt = last.replace(now).map_or(0.0, |t| now.saturating_sub(t) as f32 / 1e6);
            for (sum, rate) in angle.iter_mut().zip(s.motion.gyro_dps) {
                *sum += rate * dt;
            }
            angle.iter().any(|a| a.abs() >= 30.0).then_some(())
        })?;
        if reached.is_none() {
            let detail = format!("nenhuma rotação de 30° em 10 s (medido {angle:.0?}°)");
            report.check("axes", format!("Eixo {name}"), Status::Fail, detail, Value::Null);
            all_ok = false;
            continue;
        }
        // Let the hand settle before reading gravity.
        rig.pump(Duration::from_millis(700), |_| None::<()>)?;
        let mut accel = [0.0f32; 3];
        rig.pump(Duration::from_millis(300), |got| {
            if let Got::Sample(s) = got {
                accel = s.motion.accel_g;
            }
            None::<()>
        })?;
        let gyro_found = dominant(angle);
        // Moving the wrong way is fine: gravity must then tilt the other way too.
        let gyro_ok = gyro_found.0 == gyro_expected.0;
        let way = gyro_found.1 * gyro_expected.1;
        let accel_ok = accel_expected.is_none_or(|(axis, sign)| accel[axis] * sign * way > 0.3);
        opposite += u32::from(gyro_ok && way < 0.0);
        all_ok &= gyro_ok && accel_ok;
        let detail = format!(
            "gyro {angle:.0?}° (esperado {}, veio {}); acelerômetro {accel:.2?} g{}{}",
            label(gyro_expected),
            label(gyro_found),
            accel_expected.map_or(String::new(), |d| format!(" (esperado {})", label(d))),
            if gyro_ok && way < 0.0 { "; movimento para o lado contrário, aceito" } else { "" },
        );
        let _ = write!(answer, "{name}: {} / {accel:.2?} g; ", label(gyro_found));
        let data = json!({ "angle": angle, "accel": accel });
        let title = format!("Eixo {name}");
        report.check("axes", title, Status::from_ok(gyro_ok && accel_ok), detail, data);
    }
    let verdict = match (all_ok, opposite) {
        (false, _) => "DIVERGEM do padrão",
        (true, 3) => "coerentes, mas os três vieram ao contrário: repita para confirmar os sinais",
        (true, _) => "confirmados (X, Y, Z sem trocas)",
    };
    report.answer(Q_AXES, format!("{verdict}. {answer}"));
    Ok(())
}

fn dominant(v: [f32; 3]) -> Direction {
    let axis = (0..3).fold(0, |best, i| if v[i].abs() > v[best].abs() { i } else { best });
    (axis, v[axis].signum())
}

fn label((axis, sign): Direction) -> String {
    format!("{}{}", if sign < 0.0 { '-' } else { '+' }, ['X', 'Y', 'Z'][axis])
}

fn turns(rig: &mut Rig, bias: [f64; 3], report: &mut Report) -> Result<(), Stop> {
    say!(
        "\nEscala: dois giros completos com o controle APOIADO NA MESA, deslizando, sem levantar."
    );
    say!("   Marque a posição inicial (por exemplo, alinhe com a borda da mesa).");
    let mut results = Vec::new();
    for attempt in 1..=5 {
        if results.len() == 2 {
            break;
        }
        rig.wait_enter(&format!(
            "Tentativa {attempt} de 5: controle parado na posição inicial, tecle"
        ))?;
        say!(
            "   Gire 360° para a ESQUERDA (anti-horário, visto de cima), em uns 4 segundos, \
             e solte alinhado."
        );
        let mut meter = TurnMeter::new(bias);
        let turn = rig.pump(Duration::from_secs(30), |got| match got {
            Got::Sample(s) => meter.push(s.pad.timestamp_us as f64 / 1e6, s.telemetry.gyro),
            Got::Pad(_) => None,
        })?;
        match turn {
            Some(turn) if turn.flat => {
                say!(
                    "   {:.2} contagens/°/s, inclinação {:.1}°",
                    turn.counts_per_dps,
                    turn.tilt_deg
                );
                results.push(turn);
            }
            Some(_) => say!("   O giro não ficou na horizontal; descartado."),
            None => say!("   Giro não concluído a tempo; descartado."),
        }
    }
    let [a, b] = results.as_slice() else {
        let detail = "faltaram giros válidos";
        report.check("scale", "Escala (360°)", Status::Fail, detail, Value::Null);
        return Ok(());
    };
    let scale = (a.counts_per_dps + b.counts_per_dps) / 2.0;
    let tilt = (a.tilt_deg + b.tilt_deg) / 2.0;
    let spread = (a.counts_per_dps - b.counts_per_dps).abs() / scale * 100.0;
    let assumed = f64::from(Calibration::default().counts_per_dps);
    let error = (scale / assumed - 1.0) * 100.0;
    let ok = spread < 5.0 && error.abs() < 5.0;
    let detail = format!(
        "{scale:.2} contagens/°/s, inclinação {tilt:.1}°; diferença entre os giros {spread:.1}%; \
         {error:+.1}% em relação ao padrão atual ({assumed:.2})"
    );
    report.answer(Q_SCALE, detail.clone());
    let data = json!({
        "counts_per_dps": [a.counts_per_dps, b.counts_per_dps],
        "tilt_deg": [a.tilt_deg, b.tilt_deg],
        "integrals": [a.integral, b.integral],
    });
    report.check("scale", "Escala (360°)", Status::from_ok(ok), detail, data);
    Ok(())
}

/// Where one physical press showed up.
#[derive(Default)]
struct Press {
    processed: Buttons,
    pad: Buttons,
    xinput: Vec<Button>,
}

fn buttons(rig: &mut Rig, report: &mut Report) -> Result<(), Stop> {
    say!("\nBotões: aperte cada um quando for pedido (8 s cada; os que faltarem voltam no fim).");
    say!("O botão Xbox fica de fora, porque segurá-lo desliga o controle.");
    let has_xinput = xinput_buttons().is_some();
    let (mut missed, mut not_windows, mut remapped) = (Vec::new(), Vec::new(), Vec::new());
    let (mut standard, mut in_xinput, mut in_pad) = (0, 0, 0);
    let mut rows = Vec::new();
    let mut queue: VecDeque<_> =
        Button::ALL.into_iter().filter(|b| *b != Button::Guide).map(|b| (b, false)).collect();
    while let Some((button, again)) = queue.pop_front() {
        let (note, limit) = if again { (" (de novo, 20 s)", 20) } else { ("", 8) };
        say!("   Aperte e segure um instante: {}{note}", name(button));
        let Some(press) = watch_press(rig, button, Duration::from_secs(limit))? else {
            if again {
                missed.push(name(button));
            } else {
                queue.push_back((button, true));
            }
            continue;
        };
        use Button::*;
        let paddle = matches!(button, L4 | R4 | L5 | R5);
        // Neither XInput nor the pad message carries Share or the paddles.
        if !paddle && button != Share {
            standard += 1;
            // After an onboard remap, Windows sees the remapped button.
            let expected = |b: Button| b == button || press.processed.contains(b);
            let xinput = press.xinput.iter().copied().any(expected);
            let pad = press.pad.iter().any(expected);
            in_xinput += u32::from(xinput);
            in_pad += u32::from(pad);
            if !xinput {
                not_windows.push(name(button));
            }
        }
        let processed: Vec<_> = press.processed.iter().collect();
        if processed != [button] && !(paddle && processed.is_empty()) {
            remapped.push(format!("{} → {processed:?}", name(button)));
        }
        rows.push(json!({
            "button": button, "processed": processed, "xinput": press.xinput,
            "gip_pad": press.pad.iter().collect::<Vec<_>>(),
        }));
    }
    let detail = if missed.is_empty() {
        "todos os botões físicos chegam na telemetria".into()
    } else {
        format!("não detectados: {}", missed.join(", "))
    };
    let data = json!({ "presses": rows });
    let status = Status::from_ok(missed.is_empty());
    report.check("buttons", "Botões na telemetria", status, detail, data);

    let mut detail = format!(
        "durante a sessão, {in_xinput}/{standard} botões no XInput e {in_pad}/{standard} na \
         mensagem GIP normal"
    );
    if !has_xinput {
        detail.push_str("; nenhum controle XInput presente");
    } else if !not_windows.is_empty() {
        let _ = write!(detail, "; ausentes no XInput: {}", not_windows.join(", "));
    }
    let verdict = match (standard, in_xinput) {
        (0, _) => "sem dados",
        (all, seen) if all == seen => "SIM",
        (_, 0) => "NÃO",
        _ => "EM PARTE",
    };
    report.answer(Q_BUTTONS, format!("{verdict}: {detail}"));
    report.check("xinput", "Botões no Windows (2.4)", Status::Info, detail, Value::Null);

    let answer = if remapped.is_empty() {
        "nenhuma diferença entre os dois grupos: ou o perfil ativo não tem remapeamento, ou eles \
         são iguais. Para confirmar, remapeie um botão no Nexus e repita"
            .into()
    } else {
        format!("os dois. O grupo processado reflete o perfil onboard: {}", remapped.join("; "))
    };
    report.answer(Q_PROCESSED, answer.clone());
    report.check("processed", "Perfil onboard (2.3)", Status::Info, answer, Value::Null);
    Ok(())
}

/// Follows one press from start to release (or at most 2 s).
fn watch_press(rig: &mut Rig, button: Button, limit: Duration) -> Result<Option<Press>, Stop> {
    let mut press = Press::default();
    let mut started: Option<Instant> = None;
    let deadline = Instant::now() + limit;
    loop {
        let got = rig.next(Duration::from_millis(5))?;
        if started.is_some() {
            let pressed = xinput_buttons().unwrap_or_default();
            for b in pressed {
                if !press.xinput.contains(&b) {
                    press.xinput.push(b);
                }
            }
        }
        match got {
            Some(Got::Sample(s)) => {
                let down = s.telemetry.raw_buttons.contains(button);
                match started {
                    None if down => started = Some(Instant::now()),
                    Some(t) if !down || t.elapsed() > Duration::from_secs(2) => {
                        return Ok(Some(press));
                    }
                    _ => {}
                }
                if down {
                    press.processed =
                        press.processed.iter().chain(s.telemetry.buttons.iter()).collect();
                }
            }
            Some(Got::Pad(buttons)) if started.is_some() => {
                press.pad = press.pad.iter().chain(buttons.iter()).collect();
            }
            _ => {}
        }
        if started.is_none() && Instant::now() >= deadline {
            return Ok(None);
        }
    }
}

fn name(button: Button) -> &'static str {
    use Button::*;
    match button {
        A => "A",
        B => "B",
        X => "X",
        Y => "Y",
        Lb => "LB",
        Rb => "RB",
        Lt => "LT (gatilho esquerdo)",
        Rt => "RT (gatilho direito)",
        View => "View (dois quadrados)",
        Menu => "Menu (três linhas)",
        L3 => "L3 (clique do analógico esquerdo)",
        R3 => "R3 (clique do analógico direito)",
        Guide => "Xbox",
        Share => "Share",
        L4 => "L4",
        R4 => "R4",
        L5 => "L5",
        R5 => "R5",
        Up => "direcional para cima",
        Down => "direcional para baixo",
        Left => "direcional para a esquerda",
        Right => "direcional para a direita",
    }
}

fn dsu_output(rig: &mut Rig, report: &mut Report) -> Result<(), Stop> {
    say!("\nTestando o servidor DSU por 5 segundos...");
    let server = match Server::start(dsu::DEFAULT_PORT) {
        Ok(server) => server,
        Err(e) => {
            let detail = format!("porta {} indisponível: {e}", dsu::DEFAULT_PORT);
            report.check("dsu", "Servidor DSU", Status::Fail, detail, Value::Null);
            return Ok(());
        }
    };
    let (address, epoch) = (server.address(), rig.epoch());
    let client = thread::spawn(move || -> std::io::Result<Vec<f64>> {
        let mut client = Client::connect(address)?;
        let end = Instant::now() + Duration::from_secs(5);
        let mut latencies = Vec::new();
        while Instant::now() < end {
            if let Some(Reply::Data { pad, .. }) = client.sample(Duration::from_millis(200))? {
                let now = epoch.elapsed().as_micros() as f64;
                latencies.push((now - pad.timestamp_us as f64) / 1000.0);
            }
        }
        Ok(latencies)
    });
    rig.pump(Duration::from_secs(5), |got| {
        if let Got::Sample(s) = got {
            server.publish(&s.pad);
        }
        None::<()>
    })?;
    let mut latencies = client.join().unwrap_or_else(|_| Ok(Vec::new()))?;
    latencies.sort_by(f64::total_cmp);
    let (Some(median), Some(p99)) =
        (latencies.get(latencies.len() / 2), latencies.get(latencies.len() * 99 / 100))
    else {
        let detail = "o cliente não recebeu nada";
        report.check("dsu", "Servidor DSU", Status::Fail, detail, Value::Null);
        return Ok(());
    };
    let detail = format!(
        "{} amostras em 5 s; latência até o cliente: mediana {median:.2} ms, p99 {p99:.2} ms \
         (meta < 2 ms)",
        latencies.len()
    );
    let ok = latencies.len() > 250 && *median < 2.0;
    let data = json!({ "samples": latencies.len(), "median_ms": median, "p99_ms": p99 });
    report.check("dsu", "Servidor DSU", Status::from_ok(ok), detail, data);
    Ok(())
}

fn stream(rig: &Rig, report: &mut Report) {
    let s = rig.engine.stats().summary();
    let detail = format!(
        "{:.1} Hz, jitter {:.1} ms, maior intervalo {:.0} ms, ~{} perdidas de {}, {} descartadas \
         pela fila",
        s.rate_hz,
        s.jitter_ms,
        s.longest_gap_ms,
        s.lost,
        s.samples,
        rig.live.dropped()
    );
    let lost_share = s.lost as f64 / (s.samples + s.lost).max(1) as f64;
    let ok = (58.0..67.0).contains(&s.rate_hz) && lost_share < 0.02;
    report.check("stream", "Taxa do IMU", Status::from_ok(ok), detail, json!(s));

    let status = rig.live.status().to_string();
    report.check("channel", "Canal GIP", Status::Info, status, Value::Null);
    if let Ok(usage) = process_usage() {
        let memory = usage.memory_bytes as f64 / 1_048_576.0;
        let detail = format!("{memory:.1} MB (o serviço é medido à parte)");
        report.check("memory", "Memória do diagnóstico", Status::Info, detail, Value::Null);
    }
}

/// Counts motion samples while another program is in front, and after coming back.
fn background(rig: &mut Rig, report: &mut Report) -> Result<(), Stop> {
    const TITLE: &str = "Movimento em segundo plano";
    say!("\nÚltimo teste: clique em OUTRA janela (o terminal ou a área de trabalho) e espere.");
    rig.background = true;
    let end = Instant::now() + Duration::from_secs(30);
    while has_focus() {
        if Instant::now() >= end {
            report.check(
                "background",
                TITLE,
                Status::Skipped,
                "a janela não saiu de foco",
                Value::Null,
            );
            rig.background = false;
            return Ok(());
        }
        rig.next(Duration::from_millis(100))?;
    }
    say!("   Fique fora desta janela até eu avisar (uns 5 s)...");
    // Samples already queued must not count, nor any after an early return.
    count_samples(rig, Duration::from_millis(500))?;
    let mut behind = 0;
    let start = Instant::now();
    while !has_focus() && start.elapsed() < Duration::from_secs(4) {
        behind += count_samples(rig, Duration::from_millis(50))?;
    }
    let away = start.elapsed().as_secs_f64();
    say!("   Pronto. Agora clique de volta na janela \"g7gyro - testes\".");
    let end = Instant::now() + Duration::from_secs(30);
    while !has_focus() && Instant::now() < end {
        count_samples(rig, Duration::from_millis(100))?;
    }
    let back = count_samples(rig, Duration::from_secs(4))?;
    rig.background = false;
    let verdict = match behind {
        _ if away < 3.0 => "INCONCLUSIVO, a janela voltou ao foco antes da hora",
        n if f64::from(n) / away > 30.0 => "SIM",
        0 => "NÃO",
        _ => "EM PARTE",
    };
    let detail = format!(
        "{verdict}: {behind} amostras em {away:.1} s em segundo plano, {back} em 4 s de volta ao foco; \
         {} suspensões avisadas pelo Windows",
        rig.suspensions
    );
    report.answer(Q_BACKGROUND, detail.clone());
    let data = json!({ "background": behind, "background_seconds": away, "refocused": back });
    report.check("background", TITLE, Status::Info, detail, data);
    Ok(())
}

/// A session that went silent simply has no samples here.
fn count_samples(rig: &mut Rig, time: Duration) -> Result<u32, Stop> {
    let mut count = 0;
    let result = rig.pump(time, |got| {
        count += u32::from(matches!(got, Got::Sample(_)));
        None::<()>
    });
    match result {
        Err(Stop::Device(LiveError::Silent)) => {
            thread::sleep(Duration::from_millis(100));
            Ok(count)
        }
        Err(stop) => Err(stop),
        Ok(_) => Ok(count),
    }
}

/// The session has ended here: is the controller back to normal?
fn after_release(keyboard: &Keyboard, report: &mut Report) -> Result<(), Stop> {
    say!("\nSessão encerrada. Sem reconectar nada, aperte A (10 s).");
    let end = Instant::now() + Duration::from_secs(10);
    let mut pressed = false;
    while !pressed && Instant::now() < end {
        pressed = xinput_buttons().is_some_and(|b| !b.is_empty());
        thread::sleep(Duration::from_millis(10));
    }
    let detail = if pressed { "responde no XInput" } else { "nenhum botão visto no XInput" };
    let title = "Controle normal após a sessão";
    report.check("release", title, Status::from_ok(pressed), detail, Value::Null);

    if !keyboard.yes("Testar a convivência com o Nexus agora? (você vai abrir e fechar o Nexus)")?
    {
        let title = "Convivência com o Nexus";
        report.check("nexus", title, Status::Skipped, "pulado", Value::Null);
        return Ok(());
    }
    keyboard.ask("Abra o Nexus, espere ele reconhecer o controle e tecle Enter")?;
    let detected = nexus_running();
    let works = keyboard.yes("O Nexus reconheceu o controle normalmente?")?;
    let detail = format!("processo detectado: {detected}; reconheceu o controle: {works}");
    report.answer(Q_NEXUS, detail.clone());
    let status = Status::from_ok(detected && works);
    report.check("nexus", "Convivência com o Nexus", status, detail, Value::Null);
    while nexus_running() {
        keyboard.ask("Feche o Nexus (também na bandeja) e tecle Enter")?;
    }
    Ok(())
}
