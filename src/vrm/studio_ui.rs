use egui::{Color32, CornerRadius, Margin, RichText, Stroke, Vec2};
use serde::{Deserialize, Serialize};

use crate::vrm::lipsync::LipsyncConfig;
use crate::vrm::webcam_tracker::{
    list_webcams, WebcamInfo, WebcamTracker, WebcamTrackingConfig, WebcamTrackingState,
};

const VTUBER_PREFS_FILE: &str = "vtuber_prefs.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct VtuberHotkeys {
    pub toggle_ui: String,
    pub recenter: String,
    pub toggle_webcam: String,
    pub toggle_hands: String,
    pub expr_neutral: String,
    pub expr_happy: String,
    pub expr_surprised: String,
    pub expr_angry: String,
    pub expr_sad: String,
    pub expr_wink: String,
}

impl Default for VtuberHotkeys {
    fn default() -> Self {
        Self {
            toggle_ui: "H".to_string(),
            recenter: "R".to_string(),
            toggle_webcam: "W".to_string(),
            toggle_hands: "M".to_string(),
            expr_neutral: "1".to_string(),
            expr_happy: "2".to_string(),
            expr_surprised: "3".to_string(),
            expr_angry: "4".to_string(),
            expr_sad: "5".to_string(),
            expr_wink: "6".to_string(),
        }
    }
}

pub fn egui_key_to_str(key: egui::Key) -> Option<&'static str> {
    use egui::Key::*;
    Some(match key {
        A => "A", B => "B", C => "C", D => "D", E => "E", F => "F", G => "G",
        H => "H", I => "I", J => "J", K => "K", L => "L", M => "M", N => "N",
        O => "O", P => "P", Q => "Q", R => "R", S => "S", T => "T", U => "U",
        V => "V", W => "W", X => "X", Y => "Y", Z => "Z",
        Num0 => "0", Num1 => "1", Num2 => "2", Num3 => "3", Num4 => "4",
        Num5 => "5", Num6 => "6", Num7 => "7", Num8 => "8", Num9 => "9",
        F1 => "F1", F2 => "F2", F3 => "F3", F4 => "F4", F5 => "F5", F6 => "F6",
        F7 => "F7", F8 => "F8", F9 => "F9", F10 => "F10", F11 => "F11", F12 => "F12",
        Space => "Space",
        Tab => "Tab",
        _ => return None,
    })
}

pub fn str_to_egui_key(name: &str) -> Option<egui::Key> {
    use egui::Key::*;
    Some(match name.trim().to_ascii_uppercase().as_str() {
        "A" => A, "B" => B, "C" => C, "D" => D, "E" => E, "F" => F, "G" => G,
        "H" => H, "I" => I, "J" => J, "K" => K, "L" => L, "M" => M, "N" => N,
        "O" => O, "P" => P, "Q" => Q, "R" => R, "S" => S, "T" => T, "U" => U,
        "V" => V, "W" => W, "X" => X, "Y" => Y, "Z" => Z,
        "0" => Num0, "1" => Num1, "2" => Num2, "3" => Num3, "4" => Num4,
        "5" => Num5, "6" => Num6, "7" => Num7, "8" => Num8, "9" => Num9,
        "F1" => F1, "F2" => F2, "F3" => F3, "F4" => F4, "F5" => F5, "F6" => F6,
        "F7" => F7, "F8" => F8, "F9" => F9, "F10" => F10, "F11" => F11, "F12" => F12,
        "SPACE" => Space,
        "TAB" => Tab,
        _ => return None,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct VtuberPrefs {
    pub avatar_path: Option<String>,
    pub camera_name: Option<String>,
    pub webcam_enabled: bool,
    pub mirror_horizontal: bool,
    pub head_sensitivity: f32,
    pub blink_threshold: f32,
    pub smoothing_cutoff: f32,
    pub drive_mouth_from_webcam: bool,
    pub hand_tracking_enabled: bool,
    pub show_cam_preview: bool,
    pub mic_name: Option<String>,
    pub lipsync_enabled: bool,
    pub lipsync_gain: f32,
    pub lipsync_noise_gate: f32,
    pub perf_preset: String,
    pub target_fps: u32,
    pub shadows_enabled: bool,
    pub outlines_enabled: bool,
    pub spring_half_rate: bool,
    pub tracking_fps: u32,
    pub bg_preset: String,
    pub custom_bg_color: [f32; 3],
    pub camera_eye: [f32; 3],
    pub camera_target: [f32; 3],
    pub camera_distance: f32,
    pub camera_height: f32,
    pub hotkeys: VtuberHotkeys,
}

impl Default for VtuberPrefs {
    fn default() -> Self {
        Self {
            avatar_path: None,
            camera_name: None,
            webcam_enabled: false,
            mirror_horizontal: true,
            head_sensitivity: 1.0,
            blink_threshold: 0.21,
            smoothing_cutoff: 1.3,
            drive_mouth_from_webcam: false,
            hand_tracking_enabled: false,
            show_cam_preview: true,
            mic_name: None,
            lipsync_enabled: true,
            lipsync_gain: 2.5,
            lipsync_noise_gate: 0.015,
            perf_preset: "Equilibrado".to_string(),
            target_fps: 60,
            shadows_enabled: false,
            outlines_enabled: true,
            spring_half_rate: false,
            tracking_fps: 24,
            bg_preset: "EstudioOscuro".to_string(),
            custom_bg_color: [0.09, 0.10, 0.14],
            camera_eye: [0.0, 1.38, 1.45],
            camera_target: [0.0, 1.25, 0.0],
            camera_distance: 1.45,
            camera_height: 1.25,
            hotkeys: VtuberHotkeys::default(),
        }
    }
}

pub fn load_vtuber_prefs() -> Option<VtuberPrefs> {
    let text = std::fs::read_to_string(VTUBER_PREFS_FILE).ok()?;
    serde_json::from_str::<VtuberPrefs>(&text).ok()
}

pub fn save_vtuber_prefs(state: &VtuberStudioState, cam_eye: [f32; 3], cam_target: [f32; 3]) {
    let camera_name = state
        .webcams
        .iter()
        .find(|w| w.index == state.webcam_config.camera_index)
        .map(|w| w.name.clone());
    let mic_name = state.mic_devices.get(state.selected_mic_index).cloned();
    let perf_preset = match state.perf_preset {
        PerfPreset::UltraBajo => "UltraBajo",
        PerfPreset::Equilibrado => "Equilibrado",
        PerfPreset::AltaCalidad => "AltaCalidad",
        PerfPreset::Personalizado => "Personalizado",
    }
    .to_string();
    let bg_preset = match state.bg_preset {
        BgPreset::EstudioOscuro => "EstudioOscuro",
        BgPreset::ChromaVerde => "ChromaVerde",
        BgPreset::ChromaAzul => "ChromaAzul",
        BgPreset::ChromaMagenta => "ChromaMagenta",
        BgPreset::Personalizado => "Personalizado",
        BgPreset::GradienteNoche => "GradienteNoche",
    }
    .to_string();

    let prefs = VtuberPrefs {
        avatar_path: state.current_avatar_path.clone(),
        camera_name,
        webcam_enabled: state.webcam_config.enabled,
        mirror_horizontal: state.webcam_config.mirror_horizontal,
        head_sensitivity: state.webcam_config.head_sensitivity,
        blink_threshold: state.webcam_config.blink_threshold,
        smoothing_cutoff: state.webcam_config.smoothing_cutoff,
        drive_mouth_from_webcam: state.webcam_config.drive_mouth_from_webcam,
        hand_tracking_enabled: state.webcam_config.hand_tracking_enabled,
        show_cam_preview: state.show_cam_preview,
        mic_name,
        lipsync_enabled: state.lipsync_config.enabled,
        lipsync_gain: state.lipsync_config.gain,
        lipsync_noise_gate: state.lipsync_config.noise_gate,
        perf_preset,
        target_fps: state.target_fps,
        shadows_enabled: state.shadows_enabled,
        outlines_enabled: state.outlines_enabled,
        spring_half_rate: state.spring_half_rate,
        tracking_fps: state.webcam_config.target_fps,
        bg_preset,
        custom_bg_color: state.custom_bg_color,
        camera_eye: cam_eye,
        camera_target: cam_target,
        camera_distance: state.camera_distance,
        camera_height: state.camera_height,
        hotkeys: state.hotkeys.clone(),
    };

    if let Ok(json) = serde_json::to_string_pretty(&prefs) {
        let _ = std::fs::write(VTUBER_PREFS_FILE, json);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StudioTab {
    Tracking,
    Avatar,
    Escena,
    Rendimiento,
    Atajos,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PerfPreset {
    UltraBajo,
    Equilibrado,
    AltaCalidad,
    Personalizado,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraPreset {
    Busto,
    Retrato,
    CuerpoCompleto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BgPreset {
    EstudioOscuro,
    ChromaVerde,
    ChromaAzul,
    ChromaMagenta,
    Personalizado,
    GradienteNoche,
}

pub enum StudioAction {
    LoadVrmPath(std::path::PathBuf),
    ResetSprings,
    SetExpression(String, f32),
    SetWind(f32, f32, f32),
    SetCameraPreset(CameraPreset),
    SetCameraDistance(f32),
    SetCameraHeight(f32),
    SetBgPreset(BgPreset, [f32; 3]),
    ToggleWebcam(bool),
    RecenterWebcam,
    UpdateWebcamConfig,
    ToggleLipsync(bool),
    UpdateLipsyncConfig,
    SelectMic(usize),
    RefreshMics,
    ToggleVmc(bool, u16),
    ApplyPerfPreset(PerfPreset),
}

pub struct VtuberStudioState {
    pub enabled: bool,
    pub ui_visible: bool,
    pub active_tab: StudioTab,
    pub perf_preset: PerfPreset,
    pub target_fps: u32,
    pub shadows_enabled: bool,
    pub outlines_enabled: bool,
    pub spring_half_rate: bool,
    pub spring_tick_parity: bool,

    pub webcams: Vec<WebcamInfo>,
    pub webcam_config: WebcamTrackingConfig,
    pub webcam_error: Option<String>,
    pub show_cam_preview: bool,
    pub cam_preview_tex: Option<egui::TextureHandle>,

    pub lipsync_config: LipsyncConfig,
    pub mic_devices: Vec<String>,
    pub selected_mic_index: usize,
    pub vmc_enabled: bool,
    pub vmc_port_str: String,

    pub active_expression: Option<String>,
    pub wind_enabled: bool,
    pub wind_strength: f32,
    pub bg_preset: BgPreset,
    pub custom_bg_color: [f32; 3],
    pub current_avatar_name: String,
    pub current_avatar_path: Option<String>,
    pub prefs_dirty: bool,
    pub frame_fps_ema: f32,
    pub camera_distance: f32,
    pub camera_height: f32,
    pub hotkeys: VtuberHotkeys,
    pub listening_hotkey: Option<usize>,
}

impl Default for VtuberStudioState {
    fn default() -> Self {
        Self {
            enabled: false,
            ui_visible: true,
            active_tab: StudioTab::Tracking,
            perf_preset: PerfPreset::Equilibrado,
            target_fps: 60,
            shadows_enabled: false,
            outlines_enabled: true,
            spring_half_rate: false,
            spring_tick_parity: false,

            webcams: Vec::new(),
            webcam_config: WebcamTrackingConfig::default(),
            webcam_error: None,
            show_cam_preview: true,
            cam_preview_tex: None,

            lipsync_config: LipsyncConfig::default(),
            mic_devices: Vec::new(),
            selected_mic_index: 0,
            vmc_enabled: false,
            vmc_port_str: "39539".to_string(),

            active_expression: None,
            wind_enabled: false,
            wind_strength: 0.35,
            bg_preset: BgPreset::EstudioOscuro,
            custom_bg_color: [0.09, 0.10, 0.14],
            current_avatar_name: "test_avatar.vrm".to_string(),
            current_avatar_path: None,
            prefs_dirty: false,
            frame_fps_ema: 60.0,
            camera_distance: 1.45,
            camera_height: 1.25,
            hotkeys: VtuberHotkeys::default(),
            listening_hotkey: None,
        }
    }
}

impl VtuberStudioState {
    pub fn refresh_webcams(&mut self) {
        self.webcams = list_webcams();
        // Prefer a real physical camera over virtual cameras on startup
        if let Some(real) = self.webcams.iter().find(|w| {
            let n = w.name.to_ascii_lowercase();
            !n.contains("virtual") && !n.contains("animaze") && !n.contains("obs") && !n.contains("camo")
        }) {
            self.webcam_config.camera_index = real.index;
        }
    }

    pub fn apply_perf_preset(&mut self, preset: PerfPreset) {
        self.perf_preset = preset;
        match preset {
            PerfPreset::UltraBajo => {
                self.target_fps = 30;
                self.shadows_enabled = false;
                self.outlines_enabled = false;
                self.spring_half_rate = true;
                self.webcam_config.target_fps = 15;
            }
            PerfPreset::Equilibrado => {
                self.target_fps = 60;
                self.shadows_enabled = false;
                self.outlines_enabled = true;
                self.spring_half_rate = false;
                self.webcam_config.target_fps = 24;
            }
            PerfPreset::AltaCalidad => {
                self.target_fps = 0;
                self.shadows_enabled = true;
                self.outlines_enabled = true;
                self.spring_half_rate = false;
                self.webcam_config.target_fps = 30;
            }
            PerfPreset::Personalizado => {}
        }
    }
}

pub fn render_vtuber_studio_ui(
    ctx: &egui::Context,
    state: &mut VtuberStudioState,
    tracker: Option<&WebcamTracker>,
    mic_rms: f32,
    vmc_connected: bool,
) -> Vec<StudioAction> {
    let mut actions = Vec::new();

    // Accent palette (Modern VTuber Studio Dark Glass)
    let bg_glass = Color32::from_rgba_unmultiplied(18, 20, 28, 228);
    let card_bg = Color32::from_rgba_unmultiplied(28, 31, 44, 235);
    let accent = Color32::from_rgb(108, 99, 255);
    let accent_mint = Color32::from_rgb(56, 217, 169);
    let text_primary = Color32::from_rgb(240, 242, 250);
    let text_muted = Color32::from_rgb(155, 162, 184);
    let border_col = Color32::from_rgba_unmultiplied(255, 255, 255, 22);

    let track_state: WebcamTrackingState = tracker.map(|t| t.state()).unwrap_or_default();
    if let Some(tr) = tracker {
        tr.set_preview_enabled(state.ui_visible && state.show_cam_preview && state.active_tab == StudioTab::Tracking);
        if state.ui_visible && state.show_cam_preview && state.active_tab == StudioTab::Tracking {
            if let Some((pw, ph, rgba)) = tr.take_preview_rgba() {
                let img = egui::ColorImage::from_rgba_unmultiplied([pw, ph], &rgba);
                match &mut state.cam_preview_tex {
                    Some(tex) => tex.set(img, egui::TextureOptions::LINEAR),
                    None => {
                        state.cam_preview_tex = Some(ctx.load_texture(
                            "vtuber_cam_preview",
                            img,
                            egui::TextureOptions::LINEAR,
                        ));
                    }
                }
            }
        }
    }

    // Top-right compact status + hide/show pill (always accessible)
    egui::Area::new(egui::Id::new("vtuber_top_pill"))
        .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-14.0, 12.0))
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(bg_glass)
                .stroke(Stroke::new(1.0, border_col))
                .corner_radius(CornerRadius::same(18))
                .inner_margin(Margin::symmetric(12, 6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let dot_col = if state.webcam_config.enabled && track_state.face_detected {
                            accent_mint
                        } else if state.webcam_config.enabled {
                            Color32::from_rgb(255, 190, 70)
                        } else {
                            text_muted
                        };
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(8.0), egui::Sense::hover());
                        ui.painter().circle_filled(r.center(), 4.0, dot_col);

                        ui.label(
                            RichText::new(format!("{:.0} FPS", state.frame_fps_ema))
                                .size(12.0)
                                .strong()
                                .color(text_primary),
                        );

                        ui.separator();

                        let toggle_lbl = if state.ui_visible {
                            format!("Ocultar UI ({})", state.hotkeys.toggle_ui)
                        } else {
                            format!("Mostrar UI ({})", state.hotkeys.toggle_ui)
                        };
                        if ui
                            .button(RichText::new(toggle_lbl).size(12.0).color(accent_mint))
                            .clicked()
                        {
                            state.ui_visible = !state.ui_visible;
                        }
                    });
                });
        });

    if !state.ui_visible {
        return actions;
    }

    // Left Floating Studio Drawer
    egui::Area::new(egui::Id::new("vtuber_studio_drawer"))
        .anchor(egui::Align2::LEFT_TOP, egui::vec2(14.0, 14.0))
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(bg_glass)
                .stroke(Stroke::new(1.0, border_col))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(Margin::same(14))
                .show(ui, |ui| {
                    ui.set_width(310.0);

                    // Header
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("VtuberDif Studio")
                                .size(17.0)
                                .strong()
                                .color(text_primary),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new("Motor-dif")
                                    .size(11.0)
                                    .color(accent_mint),
                            );
                        });
                    });
                    ui.label(
                        RichText::new(&state.current_avatar_name)
                            .size(11.5)
                            .color(text_muted),
                    );
                    ui.add_space(8.0);

                    // Modern Pill Tabs
                    ui.horizontal(|ui| {
                        let tabs = [
                            (StudioTab::Tracking, "Tracking"),
                            (StudioTab::Avatar, "Avatar"),
                            (StudioTab::Escena, "Escena"),
                            (StudioTab::Rendimiento, "PC"),
                            (StudioTab::Atajos, "Atajos"),
                        ];
                        for (tab, label) in tabs {
                            let selected = state.active_tab == tab;
                            let fill = if selected { accent } else { card_bg };
                            let txt = if selected { text_primary } else { text_muted };
                            let btn = egui::Button::new(RichText::new(label).size(12.0).color(txt))
                                .fill(fill)
                                .corner_radius(CornerRadius::same(8));
                            if ui.add(btn).clicked() {
                                state.active_tab = tab;
                            }
                        }
                    });

                    ui.add_space(10.0);

                    egui::ScrollArea::vertical()
                        .max_height(520.0)
                        .show(ui, |ui| match state.active_tab {
                            StudioTab::Tracking => {
                                render_tracking_tab(
                                    ui,
                                    state,
                                    &track_state,
                                    mic_rms,
                                    vmc_connected,
                                    card_bg,
                                    accent,
                                    accent_mint,
                                    text_primary,
                                    text_muted,
                                    &mut actions,
                                );
                            }
                            StudioTab::Avatar => {
                                render_avatar_tab(
                                    ui,
                                    state,
                                    card_bg,
                                    accent,
                                    text_primary,
                                    text_muted,
                                    &mut actions,
                                );
                            }
                            StudioTab::Escena => {
                                render_escena_tab(
                                    ui,
                                    state,
                                    card_bg,
                                    accent,
                                    text_primary,
                                    text_muted,
                                    &mut actions,
                                );
                            }
                            StudioTab::Rendimiento => {
                                render_perf_tab(
                                    ui,
                                    state,
                                    card_bg,
                                    accent,
                                    accent_mint,
                                    text_primary,
                                    text_muted,
                                    &mut actions,
                                );
                            }
                            StudioTab::Atajos => {
                                render_hotkeys_tab(
                                    ui,
                                    state,
                                    card_bg,
                                    accent,
                                    accent_mint,
                                    text_primary,
                                    text_muted,
                                );
                            }
                        });
                });
        });

    actions
}

fn section_card(ui: &mut egui::Ui, card_bg: Color32, add_contents: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::NONE
        .fill(card_bg)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(10))
        .show(ui, add_contents);
    ui.add_space(8.0);
}

#[allow(clippy::too_many_arguments)]
fn render_tracking_tab(
    ui: &mut egui::Ui,
    state: &mut VtuberStudioState,
    ts: &WebcamTrackingState,
    mic_rms: f32,
    vmc_connected: bool,
    card_bg: Color32,
    accent: Color32,
    accent_mint: Color32,
    text_primary: Color32,
    text_muted: Color32,
    actions: &mut Vec<StudioAction>,
) {
    section_card(ui, card_bg, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Webcam Facial").strong().color(text_primary));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .checkbox(&mut state.webcam_config.enabled, "Activar")
                    .changed()
                {
                    actions.push(StudioAction::ToggleWebcam(state.webcam_config.enabled));
                }
            });
        });

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let selected_name = state
                .webcams
                .iter()
                .find(|w| w.index == state.webcam_config.camera_index)
                .map(|w| w.name.clone())
                .unwrap_or_else(|| format!("Cámara {}", state.webcam_config.camera_index));

            egui::ComboBox::from_id_salt("vtuber_cam_select")
                .width(200.0)
                .selected_text(selected_name)
                .show_ui(ui, |ui| {
                    for cam in &state.webcams {
                        if ui
                            .selectable_value(
                                &mut state.webcam_config.camera_index,
                                cam.index,
                                &cam.name,
                            )
                            .changed()
                        {
                            actions.push(StudioAction::UpdateWebcamConfig);
                        }
                    }
                });
            if ui.button("↻").on_hover_text("Refrescar cámaras").clicked() {
                state.refresh_webcams();
            }
        });

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let rec_lbl = format!("Centrar Cabeza ({})", state.hotkeys.recenter);
            let rec_btn = egui::Button::new(RichText::new(rec_lbl).size(12.0))
                .fill(accent)
                .corner_radius(CornerRadius::same(6));
            if ui.add(rec_btn).clicked() {
                actions.push(StudioAction::RecenterWebcam);
            }
            if ui
                .checkbox(&mut state.webcam_config.mirror_horizontal, "Espejo")
                .changed()
            {
                actions.push(StudioAction::UpdateWebcamConfig);
            }
            if ui.checkbox(&mut state.show_cam_preview, "Ver cámara").changed() {
                state.prefs_dirty = true;
            }
        });

        if state.webcam_config.enabled && state.show_cam_preview {
            if let Some(tex) = &state.cam_preview_tex {
                ui.add_space(6.0);
                ui.add(
                    egui::Image::new((tex.id(), Vec2::new(260.0, 195.0)))
                        .corner_radius(CornerRadius::same(8)),
                );
            }
        }

        if state.webcam_config.enabled {
            ui.add_space(6.0);
            if let Some(err) = ts.last_error.as_ref().or(state.webcam_error.as_ref()) {
                ui.colored_label(Color32::from_rgb(255, 110, 110), err);
            } else if ts.face_detected {
                ui.label(
                    RichText::new(format!(
                        "Rostro OK • {:.0} FPS • {:.1} ms",
                        ts.tracking_fps, ts.inference_ms
                    ))
                    .size(11.5)
                    .color(accent_mint),
                );
            } else {
                ui.label(
                    RichText::new("Buscando rostro...")
                        .size(11.5)
                        .color(Color32::from_rgb(255, 195, 80)),
                );
            }
        }

        ui.add_space(4.0);
        if ui
            .add(
                egui::Slider::new(&mut state.webcam_config.head_sensitivity, 0.3..=2.0)
                    .text("Sensibilidad"),
            )
            .changed()
        {
            actions.push(StudioAction::UpdateWebcamConfig);
        }
        if ui
            .add(
                egui::Slider::new(&mut state.webcam_config.blink_threshold, 0.12..=0.30)
                    .text("Parpadeo"),
            )
            .changed()
        {
            actions.push(StudioAction::UpdateWebcamConfig);
        }
        if ui
            .add(
                egui::Slider::new(&mut state.webcam_config.smoothing_cutoff, 0.4..=4.0)
                    .text("Respuesta"),
            )
            .changed()
        {
            actions.push(StudioAction::UpdateWebcamConfig);
        }
        if ui
            .checkbox(
                &mut state.webcam_config.drive_mouth_from_webcam,
                "Boca por Webcam (sin micrófono)",
            )
            .changed()
        {
            actions.push(StudioAction::UpdateWebcamConfig);
        }
        if ui
            .checkbox(
                &mut state.webcam_config.hand_tracking_enabled,
                "Tracking de Manos (Experimental)",
            )
            .changed()
        {
            actions.push(StudioAction::UpdateWebcamConfig);
        }
        if state.webcam_config.enabled && state.webcam_config.hand_tracking_enabled {
            let l_txt = if ts.left_hand.detected { "Izq ✓" } else { "Izq —" };
            let r_txt = if ts.right_hand.detected { "Der ✓" } else { "Der —" };
            ui.label(
                RichText::new(format!("Manos: {}  |  {}", l_txt, r_txt))
                    .size(11.0)
                    .color(accent_mint),
            );
        }
    });

    section_card(ui, card_bg, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Lipsync Micrófono").strong().color(text_primary));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .checkbox(&mut state.lipsync_config.enabled, "Activar")
                    .changed()
                {
                    actions.push(StudioAction::ToggleLipsync(state.lipsync_config.enabled));
                }
            });
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let selected_mic = state
                .mic_devices
                .get(state.selected_mic_index)
                .cloned()
                .unwrap_or_else(|| "Micrófono predeterminado".to_string());
            egui::ComboBox::from_id_salt("vtuber_mic_select")
                .width(200.0)
                .selected_text(selected_mic)
                .show_ui(ui, |ui| {
                    for (i, name) in state.mic_devices.iter().enumerate() {
                        if ui
                            .selectable_value(&mut state.selected_mic_index, i, name)
                            .changed()
                        {
                            actions.push(StudioAction::SelectMic(i));
                        }
                    }
                });
            if ui.button("↻").on_hover_text("Refrescar micrófonos").clicked() {
                actions.push(StudioAction::RefreshMics);
            }
        });
        ui.add_space(4.0);
        let level = (mic_rms * 8.0).clamp(0.0, 1.0);
        ui.add(
            egui::ProgressBar::new(level)
                .desired_height(6.0)
                .fill(accent_mint),
        );
        if ui
            .add(egui::Slider::new(&mut state.lipsync_config.gain, 0.5..=6.0).text("Ganancia"))
            .changed()
        {
            actions.push(StudioAction::UpdateLipsyncConfig);
        }
        if ui
            .add(
                egui::Slider::new(&mut state.lipsync_config.noise_gate, 0.002..=0.10)
                    .text("Noise Gate"),
            )
            .changed()
        {
            actions.push(StudioAction::UpdateLipsyncConfig);
        }
    });

    section_card(ui, card_bg, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("VMC Externo (UDP)").strong().color(text_primary));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.checkbox(&mut state.vmc_enabled, "Activar").changed() {
                    let port = state.vmc_port_str.trim().parse::<u16>().unwrap_or(39539);
                    actions.push(StudioAction::ToggleVmc(state.vmc_enabled, port));
                }
            });
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new("Puerto:").color(text_muted));
            ui.add(egui::TextEdit::singleline(&mut state.vmc_port_str).desired_width(60.0));
            if vmc_connected {
                ui.label(RichText::new("Conectado").color(accent_mint).size(11.5));
            }
        });
    });
}

fn render_avatar_tab(
    ui: &mut egui::Ui,
    state: &mut VtuberStudioState,
    card_bg: Color32,
    accent: Color32,
    text_primary: Color32,
    text_muted: Color32,
    actions: &mut Vec<StudioAction>,
) {
    section_card(ui, card_bg, |ui| {
        ui.label(RichText::new("Modelo VRM").strong().color(text_primary));
        ui.add_space(4.0);
        let load_btn = egui::Button::new(RichText::new("Cargar Avatar (.vrm)").size(13.0).strong())
            .fill(accent)
            .min_size(Vec2::new(260.0, 32.0))
            .corner_radius(CornerRadius::same(8));
        if ui.add(load_btn).clicked() {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("VRM Avatar", &["vrm"])
                .pick_file()
            {
                if let Some(fname) = path.file_name().and_then(|s| s.to_str()) {
                    state.current_avatar_name = fname.to_string();
                }
                actions.push(StudioAction::LoadVrmPath(path));
            }
        }
        ui.add_space(4.0);
        ui.label(
            RichText::new("Soporta VRM 0.x y VRM 1.0 con MToon y SpringBones.")
                .size(11.0)
                .color(text_muted),
        );
    });

    section_card(ui, card_bg, |ui| {
        ui.label(RichText::new("Expresiones Rápidas").strong().color(text_primary));
        ui.add_space(6.0);
        let exprs = [
            ("Neutral", ""),
            ("Feliz", "happy"),
            ("Sorprendido", "surprised"),
            ("Enojado", "angry"),
            ("Triste", "sad"),
            ("Guiño", "blinkLeft"),
        ];
        ui.horizontal_wrapped(|ui| {
            for (label, key) in exprs {
                let is_active = state.active_expression.as_deref() == Some(key)
                    || (key.is_empty() && state.active_expression.is_none());
                let fill = if is_active {
                    accent
                } else {
                    Color32::from_rgb(42, 46, 64)
                };
                if ui
                    .add(
                        egui::Button::new(RichText::new(label).size(12.0))
                            .fill(fill)
                            .corner_radius(CornerRadius::same(6)),
                    )
                    .clicked()
                {
                    // Clear previous
                    if let Some(prev) = state.active_expression.take() {
                        if !prev.is_empty() {
                            actions.push(StudioAction::SetExpression(prev, 0.0));
                        }
                    }
                    if !key.is_empty() {
                        state.active_expression = Some(key.to_string());
                        actions.push(StudioAction::SetExpression(key.to_string(), 1.0));
                    }
                }
            }
        });
    });

    section_card(ui, card_bg, |ui| {
        ui.label(RichText::new("Físicas (Cabello / Ropa)").strong().color(text_primary));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.checkbox(&mut state.wind_enabled, "Viento suave").changed() {
                let w = if state.wind_enabled {
                    state.wind_strength
                } else {
                    0.0
                };
                actions.push(StudioAction::SetWind(w, 0.0, w * 0.4));
            }
            if ui.button("Resetear Físicas").clicked() {
                actions.push(StudioAction::ResetSprings);
            }
        });
        if state.wind_enabled
            && ui
                .add(egui::Slider::new(&mut state.wind_strength, 0.0..=1.5).text("Fuerza"))
                .changed()
        {
            actions.push(StudioAction::SetWind(
                state.wind_strength,
                0.0,
                state.wind_strength * 0.4,
            ));
        }
    });
}

fn render_escena_tab(
    ui: &mut egui::Ui,
    state: &mut VtuberStudioState,
    card_bg: Color32,
    accent: Color32,
    text_primary: Color32,
    text_muted: Color32,
    actions: &mut Vec<StudioAction>,
) {
    section_card(ui, card_bg, |ui| {
        ui.label(RichText::new("Encuadre de Cámara").strong().color(text_primary));
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            for (lbl, preset) in [
                ("Retrato", CameraPreset::Retrato),
                ("Busto (OBS)", CameraPreset::Busto),
                ("Cuerpo", CameraPreset::CuerpoCompleto),
            ] {
                if ui
                    .add(
                        egui::Button::new(RichText::new(lbl).size(12.0))
                            .fill(accent)
                            .corner_radius(CornerRadius::same(6)),
                    )
                    .clicked()
                {
                    actions.push(StudioAction::SetCameraPreset(preset));
                }
            }
        });
        ui.add_space(6.0);
        if ui
            .add(egui::Slider::new(&mut state.camera_distance, 0.25..=3.50).text("Zoom (Dist)"))
            .changed()
        {
            actions.push(StudioAction::SetCameraDistance(state.camera_distance));
        }
        if ui
            .add(egui::Slider::new(&mut state.camera_height, 0.40..=1.80).text("Altura (Y)"))
            .changed()
        {
            actions.push(StudioAction::SetCameraHeight(state.camera_height));
        }
        ui.add_space(4.0);
        ui.label(
            RichText::new("Tip: Rueda = Zoom • Clic derecho = Rotar • Clic izq/medio = Mover.")
                .size(11.0)
                .color(text_muted),
        );
    });

    section_card(ui, card_bg, |ui| {
        ui.label(RichText::new("Fondo / Chroma Key OBS").strong().color(text_primary));
        ui.add_space(6.0);
        let bgs = [
            ("Estudio", BgPreset::EstudioOscuro),
            ("Chroma Verde", BgPreset::ChromaVerde),
            ("Chroma Azul", BgPreset::ChromaAzul),
            ("Chroma Magenta", BgPreset::ChromaMagenta),
            ("Noche", BgPreset::GradienteNoche),
            ("Personalizado", BgPreset::Personalizado),
        ];
        ui.horizontal_wrapped(|ui| {
            for (lbl, preset) in bgs {
                let sel = state.bg_preset == preset;
                let fill = if sel {
                    accent
                } else {
                    Color32::from_rgb(42, 46, 64)
                };
                if ui
                    .add(
                        egui::Button::new(RichText::new(lbl).size(12.0))
                            .fill(fill)
                            .corner_radius(CornerRadius::same(6)),
                    )
                    .clicked()
                {
                    state.bg_preset = preset;
                    actions.push(StudioAction::SetBgPreset(preset, state.custom_bg_color));
                }
            }
        });
        if state.bg_preset == BgPreset::Personalizado {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Color de fondo:").color(text_muted));
                if ui.color_edit_button_rgb(&mut state.custom_bg_color).changed() {
                    actions.push(StudioAction::SetBgPreset(
                        BgPreset::Personalizado,
                        state.custom_bg_color,
                    ));
                }
            });
        }
        ui.add_space(4.0);
        ui.label(
            RichText::new("Tip OBS: Usa Chroma Verde/Azul + tecla 'H' para ocultar la UI.")
                .size(11.0)
                .color(text_muted),
        );
    });
}

fn render_perf_tab(
    ui: &mut egui::Ui,
    state: &mut VtuberStudioState,
    card_bg: Color32,
    accent: Color32,
    accent_mint: Color32,
    text_primary: Color32,
    text_muted: Color32,
    actions: &mut Vec<StudioAction>,
) {
    section_card(ui, card_bg, |ui| {
        ui.label(
            RichText::new("Perfil de Rendimiento (PC Bajos Recursos)")
                .strong()
                .color(text_primary),
        );
        ui.add_space(6.0);

        for (lbl, desc, preset) in [
            (
                "Ultra Bajo",
                "30 FPS • Sin sombras ni contornos • Tracking 15 FPS",
                PerfPreset::UltraBajo,
            ),
            (
                "Equilibrado",
                "60 FPS • Contornos MToon ON • Tracking 24 FPS",
                PerfPreset::Equilibrado,
            ),
            (
                "Alta Calidad",
                "FPS VSync • Sombras ON • Tracking 30 FPS",
                PerfPreset::AltaCalidad,
            ),
        ] {
            let sel = state.perf_preset == preset;
            let fill = if sel {
                accent
            } else {
                Color32::from_rgb(42, 46, 64)
            };
            if ui
                .add(
                    egui::Button::new(RichText::new(lbl).size(12.5).strong())
                        .fill(fill)
                        .min_size(Vec2::new(260.0, 28.0))
                        .corner_radius(CornerRadius::same(6)),
                )
                .clicked()
            {
                state.apply_perf_preset(preset);
                actions.push(StudioAction::ApplyPerfPreset(preset));
            }
            ui.label(RichText::new(desc).size(10.5).color(text_muted));
            ui.add_space(4.0);
        }
    });

    section_card(ui, card_bg, |ui| {
        ui.label(RichText::new("Ajustes Finos").strong().color(text_primary));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Límite FPS:").color(text_muted));
            for (lbl, fps) in [("30", 30u32), ("45", 45), ("60", 60), ("VSync", 0)] {
                if ui.selectable_label(state.target_fps == fps, lbl).clicked() {
                    state.target_fps = fps;
                    state.perf_preset = PerfPreset::Personalizado;
                    state.prefs_dirty = true;
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new("Tracking FPS:").color(text_muted));
            for fps in [15u32, 24, 30] {
                if ui
                    .selectable_label(state.webcam_config.target_fps == fps, format!("{fps}"))
                    .clicked()
                {
                    state.webcam_config.target_fps = fps;
                    state.perf_preset = PerfPreset::Personalizado;
                    actions.push(StudioAction::UpdateWebcamConfig);
                }
            }
        });
        if ui
            .checkbox(&mut state.outlines_enabled, "Contornos Anime (MToon)")
            .changed()
        {
            state.perf_preset = PerfPreset::Personalizado;
            state.prefs_dirty = true;
        }
        if ui
            .checkbox(&mut state.shadows_enabled, "Sombras 3D (2048px)")
            .changed()
        {
            state.perf_preset = PerfPreset::Personalizado;
            state.prefs_dirty = true;
        }
        if ui
            .checkbox(&mut state.spring_half_rate, "Físicas SpringBone 1/2 Hz")
            .changed()
        {
            state.perf_preset = PerfPreset::Personalizado;
            state.prefs_dirty = true;
        }

        ui.add_space(4.0);
        ui.label(
            RichText::new(format!("Render actual: {:.0} FPS", state.frame_fps_ema))
                .size(11.5)
                .color(accent_mint),
        );
    });
}

fn render_hotkeys_tab(
    ui: &mut egui::Ui,
    state: &mut VtuberStudioState,
    card_bg: Color32,
    accent: Color32,
    accent_mint: Color32,
    text_primary: Color32,
    text_muted: Color32,
) {
    // Capture next key press when remapping
    if let Some(slot) = state.listening_hotkey {
        let pressed = ui.ctx().input(|i| {
            if i.key_pressed(egui::Key::Escape) {
                return Some(None);
            }
            if i.key_pressed(egui::Key::Backspace) || i.key_pressed(egui::Key::Delete) {
                return Some(Some(String::new()));
            }
            for ev in &i.events {
                if let egui::Event::Key {
                    key, pressed: true, ..
                } = ev
                {
                    if let Some(name) = egui_key_to_str(*key) {
                        return Some(Some(name.to_string()));
                    }
                }
            }
            None
        });
        if let Some(res) = pressed {
            if let Some(new_key) = res {
                let target = match slot {
                    0 => &mut state.hotkeys.toggle_ui,
                    1 => &mut state.hotkeys.recenter,
                    2 => &mut state.hotkeys.toggle_webcam,
                    3 => &mut state.hotkeys.toggle_hands,
                    4 => &mut state.hotkeys.expr_neutral,
                    5 => &mut state.hotkeys.expr_happy,
                    6 => &mut state.hotkeys.expr_surprised,
                    7 => &mut state.hotkeys.expr_angry,
                    8 => &mut state.hotkeys.expr_sad,
                    _ => &mut state.hotkeys.expr_wink,
                };
                *target = new_key;
                state.prefs_dirty = true;
            }
            state.listening_hotkey = None;
        }
    }

    section_card(ui, card_bg, |ui| {
        ui.label(
            RichText::new("Atajos de Teclado (Clic para cambiar)")
                .strong()
                .color(text_primary),
        );
        ui.add_space(6.0);

        let rows: [(&str, usize, String); 10] = [
            ("Ocultar / Mostrar UI", 0, state.hotkeys.toggle_ui.clone()),
            ("Centrar Cabeza y Ojos", 1, state.hotkeys.recenter.clone()),
            ("Activar / Apagar Webcam", 2, state.hotkeys.toggle_webcam.clone()),
            ("Activar / Apagar Manos", 3, state.hotkeys.toggle_hands.clone()),
            ("Expresión: Neutral", 4, state.hotkeys.expr_neutral.clone()),
            ("Expresión: Feliz", 5, state.hotkeys.expr_happy.clone()),
            ("Expresión: Sorprendido", 6, state.hotkeys.expr_surprised.clone()),
            ("Expresión: Enojado", 7, state.hotkeys.expr_angry.clone()),
            ("Expresión: Triste", 8, state.hotkeys.expr_sad.clone()),
            ("Expresión: Guiño", 9, state.hotkeys.expr_wink.clone()),
        ];

        for (label, idx, cur_key) in rows {
            ui.horizontal(|ui| {
                ui.label(RichText::new(label).size(12.0).color(text_primary));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let is_listening = state.listening_hotkey == Some(idx);
                    let btn_txt = if is_listening {
                        "Pulsa tecla...".to_string()
                    } else if cur_key.is_empty() {
                        "—".to_string()
                    } else {
                        cur_key
                    };
                    let fill = if is_listening {
                        accent_mint
                    } else {
                        Color32::from_rgb(44, 48, 66)
                    };
                    let txt_col = if is_listening {
                        Color32::BLACK
                    } else {
                        text_primary
                    };
                    if ui
                        .add(
                            egui::Button::new(RichText::new(btn_txt).size(11.5).strong().color(txt_col))
                                .fill(fill)
                                .min_size(Vec2::new(82.0, 22.0))
                                .corner_radius(CornerRadius::same(6)),
                        )
                        .clicked()
                    {
                        state.listening_hotkey = if is_listening { None } else { Some(idx) };
                    }
                });
            });
            ui.add_space(2.0);
        }

        ui.add_space(6.0);
        ui.label(
            RichText::new("Esc = cancelar • Supr/Backspace = quitar tecla.")
                .size(10.5)
                .color(text_muted),
        );
        ui.add_space(4.0);
        if ui
            .add(
                egui::Button::new(RichText::new("Restaurar Atajos por Defecto").size(12.0))
                    .fill(accent)
                    .min_size(Vec2::new(260.0, 26.0))
                    .corner_radius(CornerRadius::same(6)),
            )
            .clicked()
        {
            state.hotkeys = VtuberHotkeys::default();
            state.listening_hotkey = None;
            state.prefs_dirty = true;
        }
    });
}
