//! How the modes are called, and the app's icon.

use config::Mode;

pub fn name(mode: Mode) -> &'static str {
    match mode {
        Mode::Steam => "Steam",
        Mode::Ports => "Ports nativos",
        Mode::Emulators => "Emuladores",
        Mode::Dualsense => "DualSense",
        Mode::Off => "Desligado",
    }
}

pub fn description(mode: Mode) -> &'static str {
    match mode {
        Mode::Steam => "Steam Controller virtual, com giroscópio e L4/R4/L5/R5 mapeáveis na Steam.",
        Mode::Ports => {
            "DualShock 4 virtual, para ports de PC que leem o giroscópio direto do controle."
        }
        Mode::Emulators => "Servidor DSU (cemuhook), para Ryujinx, Cemu, Dolphin e Eden.",
        Mode::Dualsense => "DualSense virtual, para jogos com suporte ao controle do PS5.",
        Mode::Off => "O G7 funciona como um controle de Xbox comum.",
    }
}

pub const ICON_SIDE: u32 = 32;

/// A ring with a dot that leans to one side, in RGBA.
pub fn icon() -> Vec<u8> {
    const COLOR: [u8; 3] = [0x2D, 0xD4, 0xBF];
    let centre = (ICON_SIDE as f32 - 1.0) / 2.0;
    let distance = |x: u32, y: u32, cx: f32, cy: f32| (x as f32 - cx).hypot(y as f32 - cy);
    let mut pixels = Vec::with_capacity((ICON_SIDE * ICON_SIDE * 4) as usize);
    for (y, x) in (0..ICON_SIDE).flat_map(|y| (0..ICON_SIDE).map(move |x| (y, x))) {
        let ring = 2.0 - (distance(x, y, centre, centre) - 13.0).abs();
        let dot = 5.5 - distance(x, y, centre + 3.5, centre - 3.5);
        let alpha = ring.max(dot).clamp(0.0, 1.0) * 255.0;
        pixels.extend_from_slice(&[COLOR[0], COLOR[1], COLOR[2], alpha as u8]);
    }
    pixels
}
