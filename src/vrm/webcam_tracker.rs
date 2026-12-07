use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

static ORT_ENV: OnceLock<Result<ort::environment::Environment, String>> = OnceLock::new();

fn get_ort_env() -> Result<&'static ort::environment::Environment, String> {
    match ORT_ENV.get_or_init(|| {
        ort::init()
            .build()
            .map_err(|e| format!("ORT init error: {e}"))
    }) {
        Ok(env) => Ok(env),
        Err(e) => Err(e.clone()),
    }
}

use glam::{EulerRot, Quat};
use hecs::World;
use nokhwa::pixel_format::RgbFormat;
use nokhwa::utils::{
    ApiBackend, CameraFormat, CameraIndex, FrameFormat, RequestedFormat, RequestedFormatType,
    Resolution,
};
use nokhwa::Camera;
use ort::session::Session;
use ort::value::Tensor;

use crate::ecs::Transform;
use crate::vrm::loader::{HumanoidBone, VrmAvatar};
use crate::vrm::spring_bone::{quat_from_transform, set_transform_quat};

#[derive(Debug, Clone)]
pub struct WebcamInfo {
    pub index: u32,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct WebcamTrackingConfig {
    pub enabled: bool,
    pub camera_index: u32,
    pub target_fps: u32,
    pub head_sensitivity: f32,
    pub blink_threshold: f32,
    pub mouth_gain: f32,
    pub mirror_horizontal: bool,
    pub drive_mouth_from_webcam: bool,
    pub hand_tracking_enabled: bool,
    pub smoothing_cutoff: f32,
}

impl Default for WebcamTrackingConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            camera_index: 0,
            target_fps: 24,
            head_sensitivity: 1.0,
            blink_threshold: 0.21,
            mouth_gain: 1.0,
            mirror_horizontal: true,
            drive_mouth_from_webcam: false,
            hand_tracking_enabled: false,
            smoothing_cutoff: 1.3,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct HandTrackState {
    pub detected: bool,
    pub rel_x: f32,    // relative to face center (-1..1)
    pub rel_y: f32,    // relative to face center (-1..1, negative = up)
    pub depth: f32,    // 0.0 (far/side) .. 1.0 (close/in front of camera)
    pub pitch_deg: f32,
    pub yaw_deg: f32,
    pub roll_deg: f32,
    /// Individual finger curl [thumb, index, middle, ring, little] in 0.0 (open) .. 1.0 (closed)
    pub finger_curl: [f32; 5],
}

#[derive(Debug, Clone, Default)]
pub struct WebcamTrackingState {
    pub face_detected: bool,
    pub tracking_fps: f32,
    pub inference_ms: f32,
    pub head_pitch_deg: f32,
    pub head_yaw_deg: f32,
    pub head_roll_deg: f32,
    pub eye_yaw_deg: f32,
    pub eye_pitch_deg: f32,
    pub blink_left: f32,
    pub blink_right: f32,
    pub mouth_open: f32,
    pub smile: f32,
    pub left_hand: HandTrackState,
    pub right_hand: HandTrackState,
    pub last_error: Option<String>,
}

/// Low-latency adaptive One-Euro filter for jitter-free VTuber tracking.
#[derive(Debug, Clone)]
struct OneEuroFilter {
    min_cutoff: f32,
    beta: f32,
    d_cutoff: f32,
    x_prev: f32,
    dx_prev: f32,
    initialized: bool,
}

impl OneEuroFilter {
    fn new(min_cutoff: f32, beta: f32) -> Self {
        Self {
            min_cutoff,
            beta,
            d_cutoff: 1.0,
            x_prev: 0.0,
            dx_prev: 0.0,
            initialized: false,
        }
    }

    fn alpha(cutoff: f32, dt: f32) -> f32 {
        let tau = 1.0 / (2.0 * std::f32::consts::PI * cutoff.max(0.01));
        1.0 / (1.0 + tau / dt.max(0.001))
    }

    fn filter(&mut self, x: f32, dt: f32) -> f32 {
        if !self.initialized {
            self.initialized = true;
            self.x_prev = x;
            self.dx_prev = 0.0;
            return x;
        }
        let dt = dt.max(0.001);
        let dx = (x - self.x_prev) / dt;
        let a_d = Self::alpha(self.d_cutoff, dt);
        let dx_hat = a_d * dx + (1.0 - a_d) * self.dx_prev;
        let cutoff = self.min_cutoff + self.beta * dx_hat.abs();
        let a = Self::alpha(cutoff, dt);
        let x_hat = a * x + (1.0 - a) * self.x_prev;
        self.x_prev = x_hat;
        self.dx_prev = dx_hat;
        x_hat
    }
}

#[derive(Debug, Clone, Copy)]
struct FaceBox {
    x1: f32, // normalized 0..1
    y1: f32,
    x2: f32,
    y2: f32,
}

pub fn list_webcams() -> Vec<WebcamInfo> {
    // Run MediaFoundation enumeration on a fresh worker thread to avoid COM STA conflicts with winit.
    std::thread::spawn(|| {
        let mut out = Vec::new();
        if let Ok(devs) = nokhwa::query(ApiBackend::Auto) {
            for (i, d) in devs.into_iter().enumerate() {
                let idx = match d.index() {
                    CameraIndex::Index(n) => *n,
                    CameraIndex::String(_) => i as u32,
                };
                out.push(WebcamInfo {
                    index: idx,
                    name: d.human_name(),
                });
            }
        }
        out
    })
    .join()
    .unwrap_or_default()
}

pub fn resolve_tracking_models_dir() -> Option<PathBuf> {
    let candidates = [
        PathBuf::from("assets/models/tracking"),
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("assets/models/tracking")))
            .unwrap_or_default(),
    ];
    for c in candidates {
        if c.join("face_detector.onnx").exists() && c.join("face_landmarks.onnx").exists() {
            return Some(c);
        }
    }
    None
}

pub struct WebcamTracker {
    pub config: WebcamTrackingConfig,
    shared_config: Arc<Mutex<WebcamTrackingConfig>>,
    shared_state: Arc<Mutex<WebcamTrackingState>>,
    preview_enabled: Arc<AtomicBool>,
    preview_frame: Arc<Mutex<Option<(usize, usize, Vec<u8>)>>>,
    recenter_flag: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl WebcamTracker {
    pub fn start(config: WebcamTrackingConfig, models_dir: &Path) -> Result<Self, String> {
        let det_path = models_dir.join("face_detector.onnx");
        let lm_path = models_dir.join("face_landmarks.onnx");
        if !det_path.exists() || !lm_path.exists() {
            return Err(format!(
                "No se encontraron los modelos ONNX de tracking en {:?}",
                models_dir
            ));
        }

        let shared_config = Arc::new(Mutex::new(config.clone()));
        let shared_state = Arc::new(Mutex::new(WebcamTrackingState::default()));
        let preview_enabled = Arc::new(AtomicBool::new(true));
        let preview_frame = Arc::new(Mutex::new(None));
        let recenter_flag = Arc::new(AtomicBool::new(false));
        let running = Arc::new(AtomicBool::new(true));

        let sc = Arc::clone(&shared_config);
        let ss = Arc::clone(&shared_state);
        let pe = Arc::clone(&preview_enabled);
        let pf = Arc::clone(&preview_frame);
        let rf = Arc::clone(&recenter_flag);
        let rn = Arc::clone(&running);

        let worker = thread::Builder::new()
            .name("vtuber-webcam-tracker".to_string())
            .spawn(move || {
                tracker_worker_loop(det_path, lm_path, sc, ss, pe, pf, rf, rn);
            })
            .map_err(|e| format!("Error iniciando hilo de webcam: {e}"))?;

        Ok(Self {
            config,
            shared_config,
            shared_state,
            preview_enabled,
            preview_frame,
            recenter_flag,
            running,
            worker: Some(worker),
        })
    }

    pub fn set_preview_enabled(&self, enabled: bool) {
        self.preview_enabled.store(enabled, Ordering::Relaxed);
    }

    pub fn take_preview_rgba(&self) -> Option<(usize, usize, Vec<u8>)> {
        self.preview_frame.lock().ok().and_then(|mut g| g.take())
    }

    pub fn update_config(&mut self, config: WebcamTrackingConfig) {
        self.config = config.clone();
        if let Ok(mut c) = self.shared_config.lock() {
            *c = config;
        }
    }

    pub fn recenter(&self) {
        self.recenter_flag.store(true, Ordering::Relaxed);
    }

    pub fn state(&self) -> WebcamTrackingState {
        self.shared_state
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default()
    }

    pub fn stop(&mut self) {
        self.running.store(false, Ordering::Relaxed);
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
    }
}

impl Drop for WebcamTracker {
    fn drop(&mut self) {
        self.stop();
    }
}

fn open_camera_low_res(camera_index: u32) -> Result<Camera, String> {
    let idx = CameraIndex::Index(camera_index);
    let req = RequestedFormat::new::<RgbFormat>(RequestedFormatType::Closest(CameraFormat::new(
        Resolution::new(640, 480),
        FrameFormat::MJPEG,
        30,
    )));
    let mut cam = Camera::new(idx, req)
        .map_err(|e| format!("Error inicializando cámara {camera_index}: {e}"))?;

    if let Ok(formats) = cam.compatible_camera_formats() {
        let mut best = None;
        let mut best_score = i64::MAX;
        for fmt in formats {
            let w = fmt.resolution().width_x as i64;
            let h = fmt.resolution().height_y as i64;
            let fps = fmt.frame_rate() as i64;
            if fps < 15 || w < 320 || h < 240 || w > 640 {
                continue;
            }
            let area_penalty = (w * h - 320 * 240).abs();
            let fps_penalty = if (24..=30).contains(&fps) { 0 } else { 50_000 };
            let mjpg_bonus = if fmt.format() == FrameFormat::MJPEG { 0 } else { 20_000 };
            let score = area_penalty + fps_penalty + mjpg_bonus;
            if score < best_score {
                best_score = score;
                best = Some(fmt);
            }
        }
        if let Some(best_fmt) = best {
            let _ = cam.set_camera_requset(RequestedFormat::new::<RgbFormat>(
                RequestedFormatType::Exact(best_fmt),
            ));
        }
    }

    cam.open_stream()
        .map_err(|e| format!("Error abriendo stream de cámara: {e}"))?;
    Ok(cam)
}

#[allow(clippy::too_many_arguments)]
fn tracker_worker_loop(
    det_path: PathBuf,
    lm_path: PathBuf,
    shared_config: Arc<Mutex<WebcamTrackingConfig>>,
    shared_state: Arc<Mutex<WebcamTrackingState>>,
    preview_enabled: Arc<AtomicBool>,
    preview_frame: Arc<Mutex<Option<(usize, usize, Vec<u8>)>>>,
    recenter_flag: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
) {
    let env = match get_ort_env() {
        Ok(e) => e,
        Err(e) => {
            if let Ok(mut s) = shared_state.lock() {
                s.last_error = Some(e);
            }
            return;
        }
    };

    let mut det_session = match Session::builder(env)
        .and_then(|b| Ok(b.with_intra_threads(2)?))
        .and_then(|mut b| b.commit_from_file(&det_path))
    {
        Ok(s) => s,
        Err(e) => {
            if let Ok(mut s) = shared_state.lock() {
                s.last_error = Some(format!("Error cargando detector facial: {e}"));
            }
            return;
        }
    };

    let mut lm_session = match Session::builder(env)
        .and_then(|b| Ok(b.with_intra_threads(2)?))
        .and_then(|mut b| b.commit_from_file(&lm_path))
    {
        Ok(s) => s,
        Err(e) => {
            if let Ok(mut s) = shared_state.lock() {
                s.last_error = Some(format!("Error cargando landmarks faciales: {e}"));
            }
            return;
        }
    };

    let initial_cam_idx = shared_config
        .lock()
        .map(|c| c.camera_index)
        .unwrap_or(0);
    let mut active_cam_idx = initial_cam_idx;
    let mut cam: Option<Camera> = match open_camera_low_res(active_cam_idx) {
        Ok(c) => Some(c),
        Err(e) => {
            if let Ok(mut s) = shared_state.lock() {
                s.last_error = Some(e);
            }
            None
        }
    };

    let mut cached_box: Option<FaceBox> = None;
    let mut frame_counter: u32 = 0;

    // One-Euro Filters for smooth tracking
    let mut f_pitch = OneEuroFilter::new(1.3, 0.08);
    let mut f_yaw = OneEuroFilter::new(1.3, 0.08);
    let mut f_roll = OneEuroFilter::new(1.3, 0.08);
    let mut f_eye_yaw = OneEuroFilter::new(1.8, 0.10);
    let mut f_eye_pitch = OneEuroFilter::new(1.8, 0.10);
    let mut f_blink_l = OneEuroFilter::new(2.5, 0.15);
    let mut f_blink_r = OneEuroFilter::new(2.5, 0.15);
    let mut f_mouth = OneEuroFilter::new(2.2, 0.12);
    let mut f_smile = OneEuroFilter::new(1.5, 0.05);

    let mut neutral_pitch = 0.0f32;
    let mut neutral_yaw = 0.0f32;
    let mut neutral_roll = 0.0f32;
    let mut neutral_ear_l = 0.28f32;
    let mut neutral_ear_r = 0.28f32;
    let mut neutral_eye_yaw = 0.0f32;
    let mut neutral_eye_pitch = 0.0f32;
    let mut last_eye_yaw = 0.0f32;
    let mut last_eye_pitch = 0.0f32;

    let mut last_tick = Instant::now();
    let mut fps_timer = Instant::now();
    let mut fps_frames = 0u32;
    let mut current_fps = 0.0f32;

    // Pre-allocated input buffers (zero per-frame heap churn)
    let mut det_buf = vec![0.0f32; 3 * 240 * 320];
    let mut lm_buf = vec![0.0f32; 256 * 256 * 3];

    // Lazy-loaded hand tracking sessions (zero CPU/RAM when disabled)
    let models_dir = det_path.parent().map(|p| p.to_path_buf());
    let mut hand_det_session: Option<Session> = None;
    let mut hand_lm_session: Option<Session> = None;
    let mut hand_det_buf = vec![0.0f32; 192 * 192 * 3];
    let mut hand_lm_buf = vec![0.0f32; 224 * 224 * 3];
    let palm_anchors = generate_palm_anchors();
    let mut f_lh_x = OneEuroFilter::new(1.6, 0.12);
    let mut f_lh_y = OneEuroFilter::new(1.6, 0.12);
    let mut f_lh_z = OneEuroFilter::new(1.4, 0.08);
    let mut f_lh_p = OneEuroFilter::new(1.6, 0.10);
    let mut f_lh_yw = OneEuroFilter::new(1.6, 0.10);
    let mut f_lh_r = OneEuroFilter::new(1.6, 0.10);
    let mut f_rh_x = OneEuroFilter::new(1.6, 0.12);
    let mut f_rh_y = OneEuroFilter::new(1.6, 0.12);
    let mut f_rh_z = OneEuroFilter::new(1.4, 0.08);
    let mut f_rh_p = OneEuroFilter::new(1.6, 0.10);
    let mut f_rh_yw = OneEuroFilter::new(1.6, 0.10);
    let mut f_rh_r = OneEuroFilter::new(1.6, 0.10);
    let mut f_lh_fingers: [OneEuroFilter; 5] =
        std::array::from_fn(|_| OneEuroFilter::new(2.2, 0.15));
    let mut f_rh_fingers: [OneEuroFilter; 5] =
        std::array::from_fn(|_| OneEuroFilter::new(2.2, 0.15));
    let mut lh_miss_frames = 0u32;
    let mut rh_miss_frames = 0u32;
    let mut prev_lh_pos: Option<(f32, f32)> = None;
    let mut prev_rh_pos: Option<(f32, f32)> = None;
    let mut last_face_cx = 0.5f32;
    let mut last_face_cy = 0.45f32;
    let mut last_face_sz = 0.22f32;

    while running.load(Ordering::Relaxed) {
        let cfg = shared_config
            .lock()
            .map(|c| c.clone())
            .unwrap_or_default();

        if cfg.camera_index != active_cam_idx || cam.is_none() {
            if let Some(mut old_cam) = cam.take() {
                let _ = old_cam.stop_stream();
                std::mem::forget(old_cam);
            }
            active_cam_idx = cfg.camera_index;
            match open_camera_low_res(active_cam_idx) {
                Ok(c) => {
                    cam = Some(c);
                    cached_box = None;
                    if let Ok(mut s) = shared_state.lock() {
                        s.last_error = None;
                    }
                }
                Err(e) => {
                    if let Ok(mut s) = shared_state.lock() {
                        s.last_error = Some(e);
                    }
                    thread::sleep(Duration::from_millis(250));
                    continue;
                }
            }
        }

        let loop_start = Instant::now();
        let target_period = Duration::from_secs_f32(1.0 / (cfg.target_fps.max(5) as f32));

        let Some(active_cam) = cam.as_mut() else {
            thread::sleep(Duration::from_millis(100));
            continue;
        };

        let frame = match active_cam.frame() {
            Ok(f) => f,
            Err(e) => {
                if let Ok(mut s) = shared_state.lock() {
                    s.last_error = Some(format!("Frame error: {e}"));
                }
                thread::sleep(Duration::from_millis(30));
                continue;
            }
        };

        let rgb = match frame.decode_image::<RgbFormat>() {
            Ok(img) => img,
            Err(_) => continue,
        };
        let img_w = rgb.width() as usize;
        let img_h = rgb.height() as usize;
        let raw_pixels = rgb.as_raw();
        if img_w == 0 || img_h == 0 {
            continue;
        }

        let inf_start = Instant::now();
        frame_counter = frame_counter.wrapping_add(1);

        // Run UltraFace detector when face is lost, or every 30 frames to re-center
        if cached_box.is_none() || frame_counter % 30 == 0 {
            if let Some(b) = run_face_detector(&mut det_session, raw_pixels, img_w, img_h, &mut det_buf) {
                cached_box = Some(b);
            }
        }

        let now = Instant::now();
        let dt = now.duration_since(last_tick).as_secs_f32().clamp(0.005, 0.2);
        last_tick = now;

        if let Some(fbox) = cached_box {
            if let Some((landmarks, presence)) =
                run_face_landmarks(&mut lm_session, raw_pixels, img_w, img_h, fbox, &mut lm_buf)
            {
                if presence > 0.35 {
                    let (raw_pitch, raw_yaw, raw_roll, ear_l, ear_r, mar, smile_raw, raw_eye_yaw, raw_eye_pitch) =
                        extract_face_metrics(&landmarks, cfg.mirror_horizontal);

                    if recenter_flag.swap(false, Ordering::Relaxed) {
                        neutral_pitch = raw_pitch;
                        neutral_yaw = raw_yaw;
                        neutral_roll = raw_roll;
                        neutral_eye_yaw = raw_eye_yaw;
                        neutral_eye_pitch = raw_eye_pitch;
                        if ear_l > 0.16 && ear_r > 0.16 {
                            neutral_ear_l = ear_l;
                            neutral_ear_r = ear_r;
                        }
                    }

                    let pitch = (raw_pitch - neutral_pitch) * cfg.head_sensitivity;
                    let yaw = (raw_yaw - neutral_yaw) * cfg.head_sensitivity;
                    let roll = (raw_roll - neutral_roll) * cfg.head_sensitivity;

                    f_pitch.min_cutoff = cfg.smoothing_cutoff;
                    f_yaw.min_cutoff = cfg.smoothing_cutoff;
                    f_roll.min_cutoff = cfg.smoothing_cutoff;

                    let s_pitch = f_pitch.filter(pitch.clamp(-40.0, 40.0), dt);
                    let s_yaw = f_yaw.filter(yaw.clamp(-50.0, 50.0), dt);
                    let s_roll = f_roll.filter(roll.clamp(-40.0, 40.0), dt);

                    // Map EAR to blink [0..1] relative to calibrated open-eye baseline
                    let sens_offset = (cfg.blink_threshold - 0.21) * 0.8;
                    let open_l = (neutral_ear_l * 0.82 + sens_offset).clamp(0.14, 0.36);
                    let closed_l = (neutral_ear_l * 0.45 + sens_offset).clamp(0.06, 0.22);
                    let open_r = (neutral_ear_r * 0.82 + sens_offset).clamp(0.14, 0.36);
                    let closed_r = (neutral_ear_r * 0.45 + sens_offset).clamp(0.06, 0.22);
                    let raw_bl = ((open_l - ear_l) / (open_l - closed_l).max(0.04)).clamp(0.0, 1.0);
                    let raw_br = ((open_r - ear_r) / (open_r - closed_r).max(0.04)).clamp(0.0, 1.0);
                    let (bl, br) = if cfg.mirror_horizontal {
                        (f_blink_r.filter(raw_br, dt), f_blink_l.filter(raw_bl, dt))
                    } else {
                        (f_blink_l.filter(raw_bl, dt), f_blink_r.filter(raw_br, dt))
                    };

                    // Update eye gaze only when eyes are open (prevents blink eyelid motion from pulling gaze down)
                    if raw_bl < 0.35 && raw_br < 0.35 {
                        last_eye_yaw = f_eye_yaw.filter(
                            (raw_eye_yaw - neutral_eye_yaw).clamp(-18.0, 18.0),
                            dt,
                        );
                        last_eye_pitch = f_eye_pitch.filter(
                            (raw_eye_pitch - neutral_eye_pitch).clamp(-14.0, 14.0),
                            dt,
                        );
                    }

                    let raw_mouth = ((mar - 0.05) * 2.4 * cfg.mouth_gain).clamp(0.0, 1.0);
                    let s_mouth = f_mouth.filter(raw_mouth, dt);
                    let s_smile = f_smile.filter(smile_raw.clamp(0.0, 1.0), dt);

                    // Update cached bounding box tightly from landmarks for next frame
                    cached_box = Some(bbox_from_landmarks(&landmarks, fbox));

                    let inf_ms = inf_start.elapsed().as_secs_f32() * 1000.0;
                    fps_frames += 1;
                    let fps_el = fps_timer.elapsed().as_secs_f32();
                    if fps_el >= 0.5 {
                        current_fps = fps_frames as f32 / fps_el;
                        fps_frames = 0;
                        fps_timer = Instant::now();
                    }

                    if let Ok(mut st) = shared_state.lock() {
                        st.face_detected = true;
                        st.tracking_fps = current_fps;
                        st.inference_ms = inf_ms;
                        st.head_pitch_deg = s_pitch;
                        st.head_yaw_deg = s_yaw;
                        st.head_roll_deg = s_roll;
                        st.eye_yaw_deg = last_eye_yaw;
                        st.eye_pitch_deg = last_eye_pitch;
                        st.blink_left = bl;
                        st.blink_right = br;
                        st.mouth_open = s_mouth;
                        st.smile = s_smile;
                        st.last_error = None;
                    }
                } else {
                    cached_box = None;
                    if let Ok(mut st) = shared_state.lock() {
                        st.face_detected = false;
                    }
                }
            }
        } else if let Ok(mut st) = shared_state.lock() {
            st.face_detected = false;
        }

        // Optional Hand Tracking (runs every 2nd frame to stay light on low-resource PCs)
        if cfg.hand_tracking_enabled {
            if hand_det_session.is_none() {
                if let Some(dir) = &models_dir {
                    let hd_p = dir.join("hand_detector.onnx");
                    let hl_p = dir.join("hand_landmarks.onnx");
                    if hd_p.exists() && hl_p.exists() {
                        hand_det_session = Session::builder(env)
                            .and_then(|b| Ok(b.with_intra_threads(2)?))
                            .and_then(|mut b| b.commit_from_file(&hd_p))
                            .ok();
                        hand_lm_session = Session::builder(env)
                            .and_then(|b| Ok(b.with_intra_threads(2)?))
                            .and_then(|mut b| b.commit_from_file(&hl_p))
                            .ok();
                    }
                }
            }

            if frame_counter % 2 == 0 {
                if let (Some(hd), Some(hl)) = (&mut hand_det_session, &mut hand_lm_session) {
                    let face_cx = if let Some(b) = cached_box {
                        last_face_cx = (b.x1 + b.x2) * 0.5;
                        last_face_cx
                    } else {
                        last_face_cx
                    };
                    let face_cy = if let Some(b) = cached_box {
                        last_face_cy = (b.y1 + b.y2) * 0.5;
                        last_face_cy
                    } else {
                        last_face_cy
                    };
                    let face_sz = if let Some(b) = cached_box {
                        last_face_sz = (b.x2 - b.x1).max(b.y2 - b.y1).max(0.10);
                        last_face_sz
                    } else {
                        last_face_sz
                    };
                    let hands = detect_and_track_hands(
                        hd,
                        hl,
                        raw_pixels,
                        img_w,
                        img_h,
                        &palm_anchors,
                        &mut hand_det_buf,
                        &mut hand_lm_buf,
                        face_cx,
                        face_cy,
                        face_sz,
                        cfg.mirror_horizontal,
                        prev_lh_pos,
                        prev_rh_pos,
                    );
                    if let Some(lh) = hands.0 {
                        lh_miss_frames = 0;
                        prev_lh_pos = Some((lh.rel_x, lh.rel_y));
                        let sx = f_lh_x.filter(lh.rel_x, dt);
                        let sy = f_lh_y.filter(lh.rel_y, dt);
                        let sz = f_lh_z.filter(lh.depth, dt);
                        let sp = f_lh_p.filter(lh.pitch_deg, dt);
                        let syw = f_lh_yw.filter(lh.yaw_deg, dt);
                        let sr = f_lh_r.filter(lh.roll_deg, dt);
                        let mut sf = [0.0f32; 5];
                        for fi in 0..5 {
                            sf[fi] = f_lh_fingers[fi].filter(lh.finger_curl[fi], dt);
                        }
                        if let Ok(mut st) = shared_state.lock() {
                            st.left_hand = HandTrackState {
                                detected: true,
                                rel_x: sx,
                                rel_y: sy,
                                depth: sz,
                                pitch_deg: sp,
                                yaw_deg: syw,
                                roll_deg: sr,
                                finger_curl: sf,
                            };
                        }
                    } else {
                        lh_miss_frames += 1;
                        if lh_miss_frames > 6 {
                            prev_lh_pos = None;
                            if let Ok(mut st) = shared_state.lock() {
                                st.left_hand.detected = false;
                            }
                        }
                    }
                    if let Some(rh) = hands.1 {
                        rh_miss_frames = 0;
                        prev_rh_pos = Some((rh.rel_x, rh.rel_y));
                        let sx = f_rh_x.filter(rh.rel_x, dt);
                        let sy = f_rh_y.filter(rh.rel_y, dt);
                        let sz = f_rh_z.filter(rh.depth, dt);
                        let sp = f_rh_p.filter(rh.pitch_deg, dt);
                        let syw = f_rh_yw.filter(rh.yaw_deg, dt);
                        let sr = f_rh_r.filter(rh.roll_deg, dt);
                        let mut sf = [0.0f32; 5];
                        for fi in 0..5 {
                            sf[fi] = f_rh_fingers[fi].filter(rh.finger_curl[fi], dt);
                        }
                        if let Ok(mut st) = shared_state.lock() {
                            st.right_hand = HandTrackState {
                                detected: true,
                                rel_x: sx,
                                rel_y: sy,
                                depth: sz,
                                pitch_deg: sp,
                                yaw_deg: syw,
                                roll_deg: sr,
                                finger_curl: sf,
                            };
                        }
                    } else {
                        rh_miss_frames += 1;
                        if rh_miss_frames > 6 {
                            prev_rh_pos = None;
                            if let Ok(mut st) = shared_state.lock() {
                                st.right_hand.detected = false;
                            }
                        }
                    }
                }
            }
        } else if let Ok(mut st) = shared_state.lock() {
            st.left_hand.detected = false;
            st.right_hand.detected = false;
        }

        // Optional lightweight 160x120 preview for camera framing (zero cost when hidden/off)
        if preview_enabled.load(Ordering::Relaxed) {
            const PW: usize = 160;
            const PH: usize = 120;
            let mut rgba = vec![255u8; PW * PH * 4];
            for y in 0..PH {
                let sy = (y * img_h) / PH;
                for x in 0..PW {
                    let sx_raw = (x * img_w) / PW;
                    let sx = if cfg.mirror_horizontal {
                        img_w - 1 - sx_raw
                    } else {
                        sx_raw
                    };
                    let idx = (sy * img_w + sx) * 3;
                    let o = (y * PW + x) * 4;
                    rgba[o] = raw_pixels[idx];
                    rgba[o + 1] = raw_pixels[idx + 1];
                    rgba[o + 2] = raw_pixels[idx + 2];
                }
            }
            // Draw face bounding box overlay
            if let Some(fb) = cached_box {
                let (x1, x2) = if cfg.mirror_horizontal {
                    (((1.0 - fb.x2) * PW as f32) as usize, ((1.0 - fb.x1) * PW as f32) as usize)
                } else {
                    ((fb.x1 * PW as f32) as usize, (fb.x2 * PW as f32) as usize)
                };
                let y1 = ((fb.y1 * PH as f32) as usize).min(PH - 1);
                let y2 = ((fb.y2 * PH as f32) as usize).min(PH - 1);
                let x1 = x1.min(PW - 1);
                let x2 = x2.min(PW - 1);
                for x in x1..=x2 {
                    for &yy in &[y1, y2] {
                        let o = (yy * PW + x) * 4;
                        rgba[o] = 56;
                        rgba[o + 1] = 217;
                        rgba[o + 2] = 169;
                    }
                }
                for y in y1..=y2 {
                    for &xx in &[x1, x2] {
                        let o = (y * PW + xx) * 4;
                        rgba[o] = 56;
                        rgba[o + 1] = 217;
                        rgba[o + 2] = 169;
                    }
                }
            }
            if let Ok(mut pf) = preview_frame.lock() {
                *pf = Some((PW, PH, rgba));
            }
        }

        let elapsed = loop_start.elapsed();
        if elapsed < target_period {
            thread::sleep(target_period - elapsed);
        }
    }
    if let Some(mut old_cam) = cam.take() {
        let _ = old_cam.stop_stream();
        std::mem::forget(old_cam);
    }
}

fn run_face_detector(
    session: &mut Session,
    rgb: &[u8],
    w: usize,
    h: usize,
    buf: &mut [f32],
) -> Option<FaceBox> {
    const DW: usize = 320;
    const DH: usize = 240;
    let plane = DW * DH;
    for y in 0..DH {
        let sy = (y * h) / DH;
        for x in 0..DW {
            let sx = (x * w) / DW;
            let idx = (sy * w + sx) * 3;
            let r = (rgb[idx] as f32 - 127.0) / 128.0;
            let g = (rgb[idx + 1] as f32 - 127.0) / 128.0;
            let b = (rgb[idx + 2] as f32 - 127.0) / 128.0;
            let o = y * DW + x;
            buf[o] = r;
            buf[plane + o] = g;
            buf[2 * plane + o] = b;
        }
    }

    let input = Tensor::from_array(([1usize, 3, DH, DW], buf.to_vec())).ok()?;
    let outputs = session.run(ort::inputs!["input" => input]).ok()?;
    let (_, scores) = outputs["scores"].try_extract_tensor::<f32>().ok()?;
    let (_, boxes) = outputs["boxes"].try_extract_tensor::<f32>().ok()?;

    let mut best_score = 0.30f32;
    let mut best_idx = None;
    let num_boxes = scores.len() / 2;
    for i in 0..num_boxes {
        let s = scores[i * 2 + 1];
        if s > best_score {
            best_score = s;
            best_idx = Some(i);
        }
    }

    let i = best_idx?;
    let x1 = boxes[i * 4].clamp(0.0, 1.0);
    let y1 = boxes[i * 4 + 1].clamp(0.0, 1.0);
    let x2 = boxes[i * 4 + 2].clamp(0.0, 1.0);
    let y2 = boxes[i * 4 + 3].clamp(0.0, 1.0);
    if x2 <= x1 || y2 <= y1 {
        return None;
    }

    // Expand box slightly into a square crop for FaceMesh
    let cx = (x1 + x2) * 0.5;
    let cy = (y1 + y2) * 0.5;
    let half = ((x2 - x1).max(y2 - y1) * 0.68).max(0.12);
    Some(FaceBox {
        x1: (cx - half).clamp(0.0, 1.0),
        y1: (cy - half).clamp(0.0, 1.0),
        x2: (cx + half).clamp(0.0, 1.0),
        y2: (cy + half).clamp(0.0, 1.0),
    })
}

fn run_face_landmarks(
    session: &mut Session,
    rgb: &[u8],
    w: usize,
    h: usize,
    fbox: FaceBox,
    buf: &mut [f32],
) -> Option<([f32; 1434], f32)> {
    const LW: usize = 256;
    const LH: usize = 256;
    let bx1 = fbox.x1 * w as f32;
    let by1 = fbox.y1 * h as f32;
    let bw = ((fbox.x2 - fbox.x1) * w as f32).max(8.0);
    let bh = ((fbox.y2 - fbox.y1) * h as f32).max(8.0);

    for y in 0..LH {
        let sy = ((by1 + (y as f32 + 0.5) / LH as f32 * bh) as usize).min(h - 1);
        for x in 0..LW {
            let sx = ((bx1 + (x as f32 + 0.5) / LW as f32 * bw) as usize).min(w - 1);
            let idx = (sy * w + sx) * 3;
            let o = (y * LW + x) * 3;
            buf[o] = rgb[idx] as f32 / 255.0;
            buf[o + 1] = rgb[idx + 1] as f32 / 255.0;
            buf[o + 2] = rgb[idx + 2] as f32 / 255.0;
        }
    }

    let input = Tensor::from_array(([1usize, LH, LW, 3], buf.to_vec())).ok()?;
    let outputs = session.run(ort::inputs!["input_12" => input]).ok()?;
    let (_, lm_slice) = outputs["Identity"].try_extract_tensor::<f32>().ok()?;
    let (_, flag_slice) = outputs["Identity_1"].try_extract_tensor::<f32>().ok()?;

    if lm_slice.len() < 1434 || flag_slice.is_empty() {
        return None;
    }

    let mut landmarks = [0.0f32; 1434];
    landmarks.copy_from_slice(&lm_slice[..1434]);
    let raw_flag = flag_slice[0];
    let presence = 1.0 / (1.0 + (-raw_flag).exp());
    Some((landmarks, presence))
}

fn bbox_from_landmarks(lm: &[f32; 1434], prev: FaceBox) -> FaceBox {
    let mut min_x = 256.0f32;
    let mut max_x = 0.0f32;
    let mut min_y = 256.0f32;
    let mut max_y = 0.0f32;
    for i in 0..468 {
        let x = lm[i * 3];
        let y = lm[i * 3 + 1];
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        min_y = min_y.min(y);
        max_y = max_y.max(y);
    }
    let pw = prev.x2 - prev.x1;
    let ph = prev.y2 - prev.y1;
    let nx1 = prev.x1 + (min_x / 256.0) * pw;
    let nx2 = prev.x1 + (max_x / 256.0) * pw;
    let ny1 = prev.y1 + (min_y / 256.0) * ph;
    let ny2 = prev.y1 + (max_y / 256.0) * ph;
    let cx = (nx1 + nx2) * 0.5;
    let cy = (ny1 + ny2) * 0.5;
    let half = ((nx2 - nx1).max(ny2 - ny1) * 0.72).max(0.12);
    FaceBox {
        x1: (cx - half).clamp(0.0, 1.0),
        y1: (cy - half).clamp(0.0, 1.0),
        x2: (cx + half).clamp(0.0, 1.0),
        y2: (cy + half).clamp(0.0, 1.0),
    }
}

#[inline]
fn lm_pt(lm: &[f32; 1434], idx: usize) -> (f32, f32, f32) {
    let o = idx * 3;
    (lm[o], lm[o + 1], lm[o + 2])
}

#[inline]
fn dist2d(a: (f32, f32, f32), b: (f32, f32, f32)) -> f32 {
    let dx = a.0 - b.0;
    let dy = a.1 - b.1;
    (dx * dx + dy * dy).sqrt().max(1e-4)
}

fn extract_face_metrics(lm: &[f32; 1434], mirror: bool) -> (f32, f32, f32, f32, f32, f32, f32, f32, f32) {
    let nose = lm_pt(lm, 1);
    let forehead = lm_pt(lm, 10);
    let chin = lm_pt(lm, 152);
    let left_cheek = lm_pt(lm, 234);
    let right_cheek = lm_pt(lm, 454);

    let l_eye_out = lm_pt(lm, 33);
    let l_eye_in = lm_pt(lm, 133);
    let l_eye_top = lm_pt(lm, 159);
    let l_eye_bot = lm_pt(lm, 145);
    let l_iris = lm_pt(lm, 468);

    let r_eye_out = lm_pt(lm, 263);
    let r_eye_in = lm_pt(lm, 362);
    let r_eye_top = lm_pt(lm, 386);
    let r_eye_bot = lm_pt(lm, 374);
    let r_iris = lm_pt(lm, 473);

    // Roll from eye line
    let eye_dx = r_eye_out.0 - l_eye_out.0;
    let eye_dy = r_eye_out.1 - l_eye_out.1;
    let mut roll = eye_dy.atan2(eye_dx).to_degrees();

    // Yaw from nose offset relative to cheeks
    let face_w = dist2d(left_cheek, right_cheek);
    let cheek_mid_x = (left_cheek.0 + right_cheek.0) * 0.5;
    let mut yaw = ((nose.0 - cheek_mid_x) / face_w) * 95.0;

    // Pitch from nose vertical position between forehead & chin
    let face_h = dist2d(forehead, chin);
    let mid_y = forehead.1 + face_h * 0.52;
    let pitch = -((nose.1 - mid_y) / face_h) * 85.0;

    // Eye gaze from iris centers (468, 473) inside eye sockets
    let l_w = dist2d(l_eye_out, l_eye_in);
    let r_w = dist2d(r_eye_out, r_eye_in);
    let l_mid_x = (l_eye_out.0 + l_eye_in.0) * 0.5;
    let r_mid_x = (r_eye_out.0 + r_eye_in.0) * 0.5;
    let l_mid_y = (l_eye_top.1 + l_eye_bot.1) * 0.5;
    let r_mid_y = (r_eye_top.1 + r_eye_bot.1) * 0.5;
    let l_h = dist2d(l_eye_top, l_eye_bot).max(l_w * 0.25);
    let r_h = dist2d(r_eye_top, r_eye_bot).max(r_w * 0.25);

    let gx_l = (l_iris.0 - l_mid_x) / l_w;
    let gx_r = (r_iris.0 - r_mid_x) / r_w;
    let mut eye_yaw = ((gx_l + gx_r) * 0.5) * 45.0;

    let gy_l = -(l_iris.1 - l_mid_y) / l_h;
    let gy_r = -(r_iris.1 - r_mid_y) / r_h;
    let eye_pitch = ((gy_l + gy_r) * 0.5) * 28.0;

    if mirror {
        yaw = -yaw;
        roll = -roll;
        eye_yaw = -eye_yaw;
    }

    let ear_l = dist2d(l_eye_top, l_eye_bot) / l_w;
    let ear_r = dist2d(r_eye_top, r_eye_bot) / r_w;

    let lip_top = lm_pt(lm, 13);
    let lip_bot = lm_pt(lm, 14);
    let mouth_l = lm_pt(lm, 61);
    let mouth_r = lm_pt(lm, 291);
    let mouth_w = dist2d(mouth_l, mouth_r);
    let mar = dist2d(lip_top, lip_bot) / mouth_w;

    let lip_mid_y = (lip_top.1 + lip_bot.1) * 0.5;
    let corner_mid_y = (mouth_l.1 + mouth_r.1) * 0.5;
    let smile = (((lip_mid_y - corner_mid_y) / mouth_w) * 6.0).clamp(0.0, 1.0);

    (pitch, yaw, roll, ear_l, ear_r, mar, smile, eye_yaw, eye_pitch)
}

/// Applies smoothed webcam tracking pose and expressions to all VRM avatars in the world.
pub fn update_webcam_tracking_system(world: &mut World, tracker: &WebcamTracker, dt: f32) {
    if !tracker.config.enabled {
        return;
    }
    let st = tracker.state();
    if !st.face_detected && !st.left_hand.detected && !st.right_hand.detected {
        return;
    }

    let smooth = (18.0 * dt).clamp(0.05, 1.0);
    let head_q = Quat::from_euler(
        EulerRot::YXZ,
        (st.head_yaw_deg * 0.72).to_radians(),
        (st.head_pitch_deg * 0.72).to_radians(),
        (st.head_roll_deg * 0.72).to_radians(),
    );
    let neck_q = Quat::from_euler(
        EulerRot::YXZ,
        (st.head_yaw_deg * 0.28).to_radians(),
        (st.head_pitch_deg * 0.28).to_radians(),
        (st.head_roll_deg * 0.28).to_radians(),
    );
    let spine_q = Quat::from_euler(
        EulerRot::YXZ,
        (st.head_yaw_deg * 0.10).to_radians(),
        (st.head_pitch_deg * 0.08).to_radians(),
        (st.head_roll_deg * 0.08).to_radians(),
    );

    let mut avatar_entities = Vec::new();
    for er in world.iter() {
        if er.get::<&VrmAvatar>().is_some() {
            avatar_entities.push(er.entity());
        }
    }

    for av_ent in avatar_entities {
        let mut head_ent = None;
        let mut neck_ent = None;
        let mut spine_ent = None;
        let mut l_eye_ent = None;
        let mut r_eye_ent = None;

        if let Ok(mut av) = world.get::<&mut VrmAvatar>(av_ent) {
            head_ent = av.humanoid_bones.get(&HumanoidBone::Head).copied();
            neck_ent = av.humanoid_bones.get(&HumanoidBone::Neck).copied();
            spine_ent = av
                .humanoid_bones
                .get(&HumanoidBone::UpperChest)
                .or_else(|| av.humanoid_bones.get(&HumanoidBone::Chest))
                .or_else(|| av.humanoid_bones.get(&HumanoidBone::Spine))
                .copied();
            l_eye_ent = av.humanoid_bones.get(&HumanoidBone::LeftEye).copied();
            r_eye_ent = av.humanoid_bones.get(&HumanoidBone::RightEye).copied();

            // Apply blink & smile expressions only when face is actively tracked
            if st.face_detected {
                if av.expressions.contains_key("blinkLeft") && av.expressions.contains_key("blinkRight")
                {
                    av.expression_weights
                        .insert("blinkLeft".to_string(), st.blink_left);
                    av.expression_weights
                        .insert("blinkRight".to_string(), st.blink_right);
                    av.weights_dirty = true;
                } else {
                    let avg_blink = (st.blink_left + st.blink_right) * 0.5;
                    av.expression_weights.insert("blink".to_string(), avg_blink);
                    av.weights_dirty = true;
                }

                if tracker.config.drive_mouth_from_webcam {
                    av.expression_weights.insert("aa".to_string(), st.mouth_open);
                    av.weights_dirty = true;
                }
                if st.smile > 0.15 {
                    av.expression_weights
                        .insert("happy".to_string(), (st.smile * 0.8).clamp(0.0, 1.0));
                    av.weights_dirty = true;
                }
            }
        }

        if st.face_detected {
            if let Some(e) = head_ent {
                if let Ok(mut tr) = world.get::<&mut Transform>(e) {
                    let cur = quat_from_transform(&tr);
                    set_transform_quat(&mut tr, cur.slerp(head_q, smooth));
                }
            }
            if let Some(e) = neck_ent {
                if let Ok(mut tr) = world.get::<&mut Transform>(e) {
                    let cur = quat_from_transform(&tr);
                    set_transform_quat(&mut tr, cur.slerp(neck_q, smooth));
                }
            }
            if let Some(e) = spine_ent {
                if let Ok(mut tr) = world.get::<&mut Transform>(e) {
                    let cur = quat_from_transform(&tr);
                    set_transform_quat(&mut tr, cur.slerp(spine_q, smooth));
                }
            }
            let eye_q = Quat::from_euler(
                EulerRot::YXZ,
                st.eye_yaw_deg.to_radians(),
                st.eye_pitch_deg.to_radians(),
                0.0,
            );
            let eye_smooth = (22.0 * dt).clamp(0.1, 1.0);
            for eye_e in [l_eye_ent, r_eye_ent].into_iter().flatten() {
                if let Ok(mut tr) = world.get::<&mut Transform>(eye_e) {
                    let cur = quat_from_transform(&tr);
                    set_transform_quat(&mut tr, cur.slerp(eye_q, eye_smooth));
                }
            }
        }

        // Arms & Hands: 2-Bone Analytical IK + 3D Wrist Rotation (or relaxed rest pose)
        let arm_smooth = (14.0 * dt).clamp(0.05, 1.0);
        let is_vrm_0x = world
            .get::<&VrmAvatar>(av_ent)
            .map(|a| a.is_vrm_0x)
            .unwrap_or(true);

        // In VRM 0.x local space, avatar faces -Z and Left arm rest is -X.
        // In VRM 1.0 local space, avatar faces +Z and Left arm rest is +X.
        let fwd_sign = if is_vrm_0x { -1.0f32 } else { 1.0f32 };
        let left_sign = if is_vrm_0x { -1.0f32 } else { 1.0f32 };

        let (l_upper_q, l_lower_q, l_hand_q) = if st.left_hand.detected {
            solve_arm_ik_3d(
                &st.left_hand,
                glam::Vec3::new(left_sign, 0.0, 0.0),
                left_sign,
                fwd_sign,
                true,
            )
        } else {
            (
                Quat::from_rotation_z(68.0f32.to_radians()),
                Quat::from_rotation_z(10.0f32.to_radians()),
                Quat::IDENTITY,
            )
        };

        let (r_upper_q, r_lower_q, r_hand_q) = if st.right_hand.detected {
            solve_arm_ik_3d(
                &st.right_hand,
                glam::Vec3::new(-left_sign, 0.0, 0.0),
                left_sign,
                fwd_sign,
                false,
            )
        } else {
            (
                Quat::from_rotation_z(-68.0f32.to_radians()),
                Quat::from_rotation_z(-10.0f32.to_radians()),
                Quat::IDENTITY,
            )
        };

        if let Ok(av) = world.get::<&VrmAvatar>(av_ent) {
            let mut arm_poses: Vec<(HumanoidBone, Quat)> = vec![
                (HumanoidBone::LeftUpperArm, l_upper_q),
                (HumanoidBone::RightUpperArm, r_upper_q),
                (HumanoidBone::LeftLowerArm, l_lower_q),
                (HumanoidBone::RightLowerArm, r_lower_q),
                (HumanoidBone::LeftHand, l_hand_q),
                (HumanoidBone::RightHand, r_hand_q),
            ];

            // Individual 5-finger curl (0 = open, 1 = closed)
            let l_curls = if st.left_hand.detected {
                st.left_hand.finger_curl
            } else {
                [0.12; 5]
            };
            let r_curls = if st.right_hand.detected {
                st.right_hand.finger_curl
            } else {
                [0.12; 5]
            };
            push_finger_poses(&mut arm_poses, &l_curls, true, left_sign);
            push_finger_poses(&mut arm_poses, &r_curls, false, left_sign);

            let bones_to_set: Vec<(hecs::Entity, Quat)> = arm_poses
                .iter()
                .filter_map(|(b, q)| av.humanoid_bones.get(b).map(|&ent| (ent, *q)))
                .collect();
            drop(av);
            for (b_ent, target_q) in bones_to_set {
                if let Ok(mut tr) = world.get::<&mut Transform>(b_ent) {
                    let cur = quat_from_transform(&tr);
                    set_transform_quat(&mut tr, cur.slerp(target_q, arm_smooth));
                }
            }
        }
    }
}

fn push_finger_poses(
    out: &mut Vec<(HumanoidBone, Quat)>,
    curls: &[f32; 5],
    is_left: bool,
    left_sign: f32,
) {
    // In VRM 0.x (left_sign = -1): Left fingers curl with +Z, Right fingers curl with -Z.
    let curl_sign = if is_left { -left_sign } else { left_sign };
    let fingers: [[HumanoidBone; 3]; 5] = if is_left {
        [
            [
                HumanoidBone::LeftThumbProximal,
                HumanoidBone::LeftThumbIntermediate,
                HumanoidBone::LeftThumbDistal,
            ],
            [
                HumanoidBone::LeftIndexProximal,
                HumanoidBone::LeftIndexIntermediate,
                HumanoidBone::LeftIndexDistal,
            ],
            [
                HumanoidBone::LeftMiddleProximal,
                HumanoidBone::LeftMiddleIntermediate,
                HumanoidBone::LeftMiddleDistal,
            ],
            [
                HumanoidBone::LeftRingProximal,
                HumanoidBone::LeftRingIntermediate,
                HumanoidBone::LeftRingDistal,
            ],
            [
                HumanoidBone::LeftLittleProximal,
                HumanoidBone::LeftLittleIntermediate,
                HumanoidBone::LeftLittleDistal,
            ],
        ]
    } else {
        [
            [
                HumanoidBone::RightThumbProximal,
                HumanoidBone::RightThumbIntermediate,
                HumanoidBone::RightThumbDistal,
            ],
            [
                HumanoidBone::RightIndexProximal,
                HumanoidBone::RightIndexIntermediate,
                HumanoidBone::RightIndexDistal,
            ],
            [
                HumanoidBone::RightMiddleProximal,
                HumanoidBone::RightMiddleIntermediate,
                HumanoidBone::RightMiddleDistal,
            ],
            [
                HumanoidBone::RightRingProximal,
                HumanoidBone::RightRingIntermediate,
                HumanoidBone::RightRingDistal,
            ],
            [
                HumanoidBone::RightLittleProximal,
                HumanoidBone::RightLittleIntermediate,
                HumanoidBone::RightLittleDistal,
            ],
        ]
    };

    for (fi, bones) in fingers.iter().enumerate() {
        let c = curls[fi].clamp(0.0, 1.0);
        if fi == 0 {
            // Thumb curls inward across the palm (Y + Z)
            let y_ang = curl_sign * (-c * 42.0f32).to_radians();
            let z_ang = curl_sign * (c * 28.0f32).to_radians();
            let q_prox = Quat::from_euler(EulerRot::YXZ, y_ang * 0.6, 0.0, z_ang * 0.5);
            let q_dist = Quat::from_euler(EulerRot::YXZ, y_ang * 0.8, 0.0, z_ang * 0.9);
            out.push((bones[0], q_prox));
            out.push((bones[1], q_dist));
            out.push((bones[2], q_dist));
        } else {
            // Index..Little curl around Z toward palm
            let ang_prox = curl_sign * (c * 72.0f32).to_radians();
            let ang_mid = curl_sign * (c * 85.0f32).to_radians();
            let ang_dist = curl_sign * (c * 60.0f32).to_radians();
            out.push((bones[0], Quat::from_rotation_z(ang_prox)));
            out.push((bones[1], Quat::from_rotation_z(ang_mid)));
            out.push((bones[2], Quat::from_rotation_z(ang_dist)));
        }
    }
}

fn generate_palm_anchors() -> Vec<(f32, f32)> {
    let mut anchors = Vec::with_capacity(2016);
    // Stride 8: 24x24 grid, 2 anchors per cell
    for y in 0..24 {
        for x in 0..24 {
            let ax = (x as f32 + 0.5) / 24.0;
            let ay = (y as f32 + 0.5) / 24.0;
            anchors.push((ax, ay));
            anchors.push((ax, ay));
        }
    }
    // Stride 16: 12x12 grid, 6 anchors per cell
    for y in 0..12 {
        for x in 0..12 {
            let ax = (x as f32 + 0.5) / 12.0;
            let ay = (y as f32 + 0.5) / 12.0;
            for _ in 0..6 {
                anchors.push((ax, ay));
            }
        }
    }
    anchors
}

#[allow(clippy::too_many_arguments)]
fn detect_and_track_hands(
    det_session: &mut Session,
    lm_session: &mut Session,
    rgb: &[u8],
    w: usize,
    h: usize,
    anchors: &[(f32, f32)],
    det_buf: &mut [f32],
    lm_buf: &mut [f32],
    face_cx: f32,
    face_cy: f32,
    face_sz: f32,
    mirror: bool,
    prev_lh: Option<(f32, f32)>,
    prev_rh: Option<(f32, f32)>,
) -> (Option<HandTrackState>, Option<HandTrackState>) {
    const DW: usize = 192;
    const DH: usize = 192;
    for y in 0..DH {
        let sy = (y * h) / DH;
        for x in 0..DW {
            let sx = (x * w) / DW;
            let idx = (sy * w + sx) * 3;
            let o = (y * DW + x) * 3;
            det_buf[o] = rgb[idx] as f32 / 255.0;
            det_buf[o + 1] = rgb[idx + 1] as f32 / 255.0;
            det_buf[o + 2] = rgb[idx + 2] as f32 / 255.0;
        }
    }

    let Ok(input) = Tensor::from_array(([1usize, DH, DW, 3], det_buf.to_vec())) else {
        return (None, None);
    };
    let Ok(outputs) = det_session.run(ort::inputs!["input_1" => input]) else {
        return (None, None);
    };
    let Ok((_, boxes)) = outputs["Identity"].try_extract_tensor::<f32>() else {
        return (None, None);
    };
    let Ok((_, scores)) = outputs["Identity_1"].try_extract_tensor::<f32>() else {
        return (None, None);
    };

    // Collect candidate palm boxes with score > 0.55
    let mut cands: Vec<(f32, f32, f32, f32, f32)> = Vec::new();
    for (i, &(ax, ay)) in anchors.iter().enumerate() {
        if i >= scores.len() || i * 18 + 3 >= boxes.len() {
            break;
        }
        let s = 1.0 / (1.0 + (-scores[i].clamp(-20.0, 20.0)).exp());
        if s > 0.42 {
            let cx = ax + boxes[i * 18] / 192.0;
            let cy = ay + boxes[i * 18 + 1] / 192.0;
            let bw = (boxes[i * 18 + 2] / 192.0).abs().max(0.05);
            let bh = (boxes[i * 18 + 3] / 192.0).abs().max(0.05);
            cands.push((s, cx, cy, bw, bh));
        }
    }
    cands.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));

    // Tighter NMS so two hands close together or touching near the center are both kept
    let mut picked: Vec<(f32, f32, f32, f32)> = Vec::new();
    for &(_s, cx, cy, bw, bh) in &cands {
        let overlaps = picked.iter().any(|&(px, py, pw, ph)| {
            (cx - px).abs() < (bw + pw) * 0.18 && (cy - py).abs() < (bh + ph) * 0.18
        });
        if !overlaps {
            picked.push((cx, cy, bw, bh));
            if picked.len() >= 2 {
                break;
            }
        }
    }

    let mut detected_list: Vec<(HandTrackState, f32, glam::Vec3)> = Vec::with_capacity(2);

    const LW: usize = 224;
    const LH: usize = 224;
    for (cx, cy, bw, bh) in picked {
        let half = (bw.max(bh) * 1.35).clamp(0.10, 0.45);
        let x1 = (cx - half).clamp(0.0, 1.0);
        let y1 = (cy - half).clamp(0.0, 1.0);
        let x2 = (cx + half).clamp(0.0, 1.0);
        let y2 = (cy + half).clamp(0.0, 1.0);
        let bx1 = x1 * w as f32;
        let by1 = y1 * h as f32;
        let crop_w = ((x2 - x1) * w as f32).max(8.0);
        let crop_h = ((y2 - y1) * h as f32).max(8.0);

        for y in 0..LH {
            let sy = ((by1 + (y as f32 + 0.5) / LH as f32 * crop_h) as usize).min(h - 1);
            for x in 0..LW {
                let sx = ((bx1 + (x as f32 + 0.5) / LW as f32 * crop_w) as usize).min(w - 1);
                let idx = (sy * w + sx) * 3;
                let o = (y * LW + x) * 3;
                lm_buf[o] = rgb[idx] as f32 / 255.0;
                lm_buf[o + 1] = rgb[idx + 1] as f32 / 255.0;
                lm_buf[o + 2] = rgb[idx + 2] as f32 / 255.0;
            }
        }

        let Ok(lm_in) = Tensor::from_array(([1usize, LH, LW, 3], lm_buf.to_vec())) else {
            continue;
        };
        let Ok(lm_out) = lm_session.run(ort::inputs!["input_1" => lm_in]) else {
            continue;
        };
        let Ok((_, lms)) = lm_out["Identity"].try_extract_tensor::<f32>() else {
            continue;
        };
        let Ok((_, pres)) = lm_out["Identity_1"].try_extract_tensor::<f32>() else {
            continue;
        };
        if lms.len() < 63 || pres.is_empty() || pres[0] < 0.35 {
            continue;
        }

        // Wrist (0), Index MCP (5), Middle MCP (9), Pinky MCP (17)
        let wx = x1 + (lms[0] / 224.0) * (x2 - x1);
        let wy = y1 + (lms[1] / 224.0) * (y2 - y1);
        let wz = lms[2] / 224.0;

        let ix = x1 + (lms[5 * 3] / 224.0) * (x2 - x1);
        let iy = y1 + (lms[5 * 3 + 1] / 224.0) * (y2 - y1);
        let iz = lms[5 * 3 + 2] / 224.0;

        let mx = x1 + (lms[9 * 3] / 224.0) * (x2 - x1);
        let my = y1 + (lms[9 * 3 + 1] / 224.0) * (y2 - y1);
        let mz = lms[9 * 3 + 2] / 224.0;

        let px = x1 + (lms[17 * 3] / 224.0) * (x2 - x1);
        let py = y1 + (lms[17 * 3 + 1] / 224.0) * (y2 - y1);
        let pz = lms[17 * 3 + 2] / 224.0;

        // Scale-normalized depth & position relative to face size
        let palm_len = ((mx - wx).powi(2) + (my - wy).powi(2)).sqrt();
        let depth = (((palm_len / face_sz) - 0.28) / 0.55).clamp(0.0, 1.0);

        // 3D palm basis for pitch/yaw/roll
        let up_v = glam::Vec3::new(mx - wx, -(my - wy), -(mz - wz)).normalize_or_zero();
        let across_v = glam::Vec3::new(ix - px, -(iy - py), -(iz - pz)).normalize_or_zero();
        let palm_n = across_v.cross(up_v).normalize_or_zero();

        let mut rel_x = (wx - face_cx) / (face_sz * 2.2);
        let rel_y = (wy - face_cy) / (face_sz * 2.2);
        let mut roll_deg = up_v.x.atan2(up_v.y).to_degrees();
        let pitch_deg = up_v.z.asin().to_degrees();

        if mirror {
            rel_x = -rel_x;
            roll_deg = -roll_deg;
        }

        let handedness = lm_out["Identity_2"]
            .try_extract_tensor::<f32>()
            .ok()
            .and_then(|(_, s)| s.first().copied())
            .unwrap_or(0.5);

        let finger_curl = compute_finger_curls(lms);

        let state = HandTrackState {
            detected: true,
            rel_x,
            rel_y,
            depth,
            pitch_deg,
            yaw_deg: 0.0,
            roll_deg,
            finger_curl,
        };
        detected_list.push((state, handedness, palm_n));
    }

    let finalize_yaw = |mut st: HandTrackState, pn: glam::Vec3, is_left_hand: bool| -> HandTrackState {
        // Left and Right hands have opposite Index->Pinky across vectors, so flip normal for Left
        let n = if is_left_hand { -pn } else { pn };
        let mut y = n.x.atan2(-n.z).to_degrees();
        if mirror {
            y = -y;
        }
        st.yaw_deg = y;
        st
    };

    let mut left_res: Option<HandTrackState> = None;
    let mut right_res: Option<HandTrackState> = None;

    match detected_list.len() {
        1 => {
            let (st, handedness, pn) = detected_list[0];
            // Prefer temporal continuity if only one hand was previously tracked nearby
            let assign_left = match (prev_lh, prev_rh) {
                (Some(pl), Some(pr)) => {
                    let dl = (st.rel_x - pl.0).powi(2) + (st.rel_y - pl.1).powi(2);
                    let dr = (st.rel_x - pr.0).powi(2) + (st.rel_y - pr.1).powi(2);
                    dl <= dr
                }
                (Some(pl), None) if ((st.rel_x - pl.0).powi(2) + (st.rel_y - pl.1).powi(2)) < 0.08 => true,
                (None, Some(pr)) if ((st.rel_x - pr.0).powi(2) + (st.rel_y - pr.1).powi(2)) < 0.08 => false,
                _ => {
                    if (handedness - 0.5).abs() > 0.15 {
                        if mirror { handedness >= 0.5 } else { handedness < 0.5 }
                    } else {
                        st.rel_x >= 0.0
                    }
                }
            };
            if assign_left {
                left_res = Some(finalize_yaw(st, pn, true));
            } else {
                right_res = Some(finalize_yaw(st, pn, false));
            }
        }
        2 => {
            let (a, ha, pna) = detected_list[0];
            let (b, hb, pnb) = detected_list[1];
            // Match against previous frame positions to prevent hand-swapping when crossing midline
            let a_is_left = match (prev_lh, prev_rh) {
                (Some(pl), Some(pr)) => {
                    let cost_ab = (a.rel_x - pl.0).powi(2) + (a.rel_y - pl.1).powi(2)
                        + (b.rel_x - pr.0).powi(2) + (b.rel_y - pr.1).powi(2);
                    let cost_ba = (b.rel_x - pl.0).powi(2) + (b.rel_y - pl.1).powi(2)
                        + (a.rel_x - pr.0).powi(2) + (a.rel_y - pr.1).powi(2);
                    cost_ab <= cost_ba
                }
                _ => {
                    if (ha - hb).abs() > 0.2 {
                        if mirror { ha > hb } else { ha < hb }
                    } else {
                        a.rel_x >= b.rel_x
                    }
                }
            };
            if a_is_left {
                left_res = Some(finalize_yaw(a, pna, true));
                right_res = Some(finalize_yaw(b, pnb, false));
            } else {
                left_res = Some(finalize_yaw(b, pnb, true));
                right_res = Some(finalize_yaw(a, pna, false));
            }
        }
        _ => {}
    }

    (left_res, right_res)
}

fn compute_finger_curls(lms: &[f32]) -> [f32; 5] {
    let pt = |i: usize| glam::Vec3::new(lms[i * 3], lms[i * 3 + 1], lms[i * 3 + 2]);
    let wrist = pt(0);
    let palm_len = (pt(9) - wrist).length().max(1e-3);

    // Combine joint bend angle + tip-to-wrist distance ratio for crisp poses (even from side view)
    let finger_curl = |mcp: usize, pip: usize, tip: usize| -> f32 {
        let p_mcp = pt(mcp);
        let p_pip = pt(pip);
        let p_tip = pt(tip);
        let v1 = (p_pip - p_mcp).normalize_or_zero();
        let v2 = (p_tip - p_pip).normalize_or_zero();
        let angle_curl = ((0.92 - v1.dot(v2)) / 0.75).clamp(0.0, 1.0);
        let d_mcp = (p_mcp - wrist).length().max(1e-3);
        let d_tip = (p_tip - wrist).length();
        let ratio = d_tip / d_mcp;
        let dist_curl = ((1.65 - ratio) / 0.65).clamp(0.0, 1.0);
        angle_curl.max(dist_curl)
    };

    // Thumb: compare tip-to-pinky-base distance against palm length + joint bend
    let thumb_v1 = (pt(2) - pt(1)).normalize_or_zero();
    let thumb_v2 = (pt(4) - pt(2)).normalize_or_zero();
    let thumb_ang = ((0.88 - thumb_v1.dot(thumb_v2)) / 0.55).clamp(0.0, 1.0);
    let thumb_span = (pt(4) - pt(17)).length() / palm_len;
    let thumb_dist = ((1.05 - thumb_span) / 0.45).clamp(0.0, 1.0);
    let thumb_curl = thumb_ang.max(thumb_dist);

    [
        thumb_curl,
        finger_curl(5, 6, 8),    // Index
        finger_curl(9, 10, 12),  // Middle
        finger_curl(13, 14, 16), // Ring
        finger_curl(17, 18, 20), // Little
    ]
}

/// Solves 2-bone analytical arm IK in avatar local space and computes 3D wrist orientation.
fn solve_arm_ik_3d(
    hand: &HandTrackState,
    rest_dir: glam::Vec3,
    left_sign: f32,
    fwd_sign: f32,
    is_left: bool,
) -> (Quat, Quat, Quat) {
    // Upper arm + forearm lengths (normalized units)
    const L1: f32 = 0.28;
    const L2: f32 = 0.26;

    // Map camera relative hand coords (relative to face center) into 3D target relative to shoulder.
    // Shoulders sit at ~±0.32 in normalized face-scaled X, so rel_x=0 reaches inward to the face.
    let side_sign = if is_left { left_sign } else { -left_sign };
    let target_x = if is_left {
        (hand.rel_x - 0.30) * 0.72 * left_sign
    } else {
        (hand.rel_x + 0.30) * 0.72 * left_sign
    };
    let target_y = (-hand.rel_y + 0.12) * 0.70;
    // Depth pushes hand forward in front of the chest/face
    let target_z = (0.16 + hand.depth * 0.32) * fwd_sign;

    let mut target = glam::Vec3::new(target_x, target_y, target_z);
    let max_reach = (L1 + L2) * 0.96;
    let min_reach = 0.12;
    let d = target.length().clamp(min_reach, max_reach);
    target = target.normalize_or_zero() * d;

    // Law of cosines for elbow bend angle
    let cos_a = ((L1 * L1 + d * d - L2 * L2) / (2.0 * L1 * d)).clamp(-0.99, 0.99);
    let sin_a = (1.0 - cos_a * cos_a).max(0.0).sqrt();

    let dir = target / d;
    // Natural downward + outward elbow pole vector
    let pole = glam::Vec3::new(side_sign * 0.45, -0.85, -0.25 * fwd_sign).normalize();
    let ortho = (pole - dir * pole.dot(dir)).normalize_or_zero();
    let ortho = if ortho.length_squared() < 1e-4 {
        glam::Vec3::NEG_Y
    } else {
        ortho
    };

    let elbow = (dir * cos_a + ortho * sin_a) * L1;
    let upper_dir = elbow.normalize_or_zero();
    let lower_dir = (target - elbow).normalize_or_zero();

    let upper_q = Quat::from_rotation_arc(rest_dir, upper_dir);
    let lower_local_dir = upper_q.inverse() * lower_dir;
    let lower_q = Quat::from_rotation_arc(rest_dir, lower_local_dir);

    // Full 3D finger pointing direction (supports vertical, horizontal salute, forward/back tilt)
    let r_rad = hand.roll_deg.clamp(-135.0, 135.0).to_radians();
    let p_rad = hand.pitch_deg.clamp(-75.0, 75.0).to_radians();
    let finger_dir = glam::Vec3::new(
        r_rad.sin() * left_sign,
        r_rad.cos() * p_rad.cos(),
        p_rad.sin() * fwd_sign,
    )
    .normalize_or_zero();
    // Twist palm around the finger axis (X in rest T-pose) first, then aim fingers along finger_dir.
    let base_palm_twist = 90.0 * fwd_sign;
    let yaw_sign = if is_left { 1.0 } else { -1.0 };
    let total_twist = (base_palm_twist + (hand.yaw_deg * 1.15 * yaw_sign).clamp(-120.0, 120.0)).to_radians();
    let hand_world_q = Quat::from_rotation_arc(rest_dir, finger_dir) * Quat::from_rotation_x(total_twist);
    // Convert desired avatar-space hand orientation into local wrist rotation
    let wrist_q = (upper_q * lower_q).inverse() * hand_world_q;

    (upper_q, lower_q, wrist_q)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inspect_onnx_models() {
        let det_path = r"c:\Users\difer\Desktop\VtuberDif\assets\models\tracking\face_detector.onnx";
        let lm_path = r"c:\Users\difer\Desktop\VtuberDif\assets\models\tracking\face_landmarks.onnx";

        let env = ort::init().build().expect("ort env");
        let det = Session::builder(&env)
            .unwrap()
            .commit_from_file(det_path)
            .expect("load face_detector.onnx");
        println!("=== face_detector.onnx ===");
        for i in det.inputs() {
            println!("  input: {} -> {:?}", i.name(), i.dtype());
        }
        for o in det.outputs() {
            println!("  output: {} -> {:?}", o.name(), o.dtype());
        }

        let lm = Session::builder(&env)
            .unwrap()
            .commit_from_file(lm_path)
            .expect("load face_landmarks.onnx");
        println!("=== face_landmarks.onnx ===");
        for i in lm.inputs() {
            println!("  input: {} -> {:?}", i.name(), i.dtype());
        }
        for o in lm.outputs() {
            println!("  output: {} -> {:?}", o.name(), o.dtype());
        }

        let hd = Session::builder(&env)
            .unwrap()
            .commit_from_file(r"c:\Users\difer\Desktop\VtuberDif\assets\models\tracking\hand_detector.onnx")
            .expect("load hand_detector.onnx");
        println!("=== hand_detector.onnx ===");
        for i in hd.inputs() {
            println!("  input: {} -> {:?}", i.name(), i.dtype());
        }
        for o in hd.outputs() {
            println!("  output: {} -> {:?}", o.name(), o.dtype());
        }

        let hl = Session::builder(&env)
            .unwrap()
            .commit_from_file(r"c:\Users\difer\Desktop\VtuberDif\assets\models\tracking\hand_landmarks.onnx")
            .expect("load hand_landmarks.onnx");
        println!("=== hand_landmarks.onnx ===");
        for i in hl.inputs() {
            println!("  input: {} -> {:?}", i.name(), i.dtype());
        }
        for o in hl.outputs() {
            println!("  output: {} -> {:?}", o.name(), o.dtype());
        }
    }

    #[test]
    #[ignore]
    fn test_live_webcam_detection() {
        let cams = list_webcams();
        println!("Detected webcams: {:?}", cams);
        let target = cams.iter().find(|c| c.name.contains("Web Camera")).unwrap_or(&cams[0]);
        println!("Opening webcam index {} ({})", target.index, target.name);
        let mut cam = open_camera_low_res(target.index).expect("open cam");
        println!("Opened camera format: {:?}", cam.camera_format());
        let frame = cam.frame().expect("grab frame");
        println!("Grabbed raw frame len={}", frame.buffer().len());
        let rgb = frame.decode_image::<RgbFormat>().expect("decode rgb");
        println!("Decoded frame: {}x{}, len={}", rgb.width(), rgb.height(), rgb.as_raw().len());

        let env = ort::init().build().unwrap();
        let mut det = Session::builder(&env)
            .unwrap()
            .commit_from_file(r"c:\Users\difer\Desktop\VtuberDif\assets\models\tracking\face_detector.onnx")
            .unwrap();
        let mut det_buf = vec![0.0f32; 3 * 240 * 320];
        let w = rgb.width() as usize;
        let h = rgb.height() as usize;
        let raw = rgb.as_raw();
        let plane = 320 * 240;
        for y in 0..240 {
            let sy = (y * h) / 240;
            for x in 0..320 {
                let sx = (x * w) / 320;
                let idx = (sy * w + sx) * 3;
                let o = y * 320 + x;
                det_buf[o] = (raw[idx] as f32 - 127.0) / 128.0;
                det_buf[plane + o] = (raw[idx + 1] as f32 - 127.0) / 128.0;
                det_buf[2 * plane + o] = (raw[idx + 2] as f32 - 127.0) / 128.0;
            }
        }
        let input = Tensor::from_array(([1usize, 3, 240, 320], det_buf)).unwrap();
        let outputs = det.run(ort::inputs!["input" => input]).unwrap();
        let (_, scores) = outputs["scores"].try_extract_tensor::<f32>().unwrap();
        let (_, boxes) = outputs["boxes"].try_extract_tensor::<f32>().unwrap();
        let mut max_s = 0.0f32;
        let mut max_i = 0usize;
        for i in 0..(scores.len() / 2) {
            if scores[i * 2 + 1] > max_s {
                max_s = scores[i * 2 + 1];
                max_i = i;
            }
        }
        println!(
            "UltraFace max face score: {:.4} at box [{:.3}, {:.3}, {:.3}, {:.3}]",
            max_s,
            boxes[max_i * 4],
            boxes[max_i * 4 + 1],
            boxes[max_i * 4 + 2],
            boxes[max_i * 4 + 3]
        );
        let x1 = boxes[max_i * 4].clamp(0.0, 1.0);
        let y1 = boxes[max_i * 4 + 1].clamp(0.0, 1.0);
        let x2 = boxes[max_i * 4 + 2].clamp(0.0, 1.0);
        let y2 = boxes[max_i * 4 + 3].clamp(0.0, 1.0);
        let cx = (x1 + x2) * 0.5;
        let cy = (y1 + y2) * 0.5;
        let half = ((x2 - x1).max(y2 - y1) * 0.68).max(0.12);
        let fbox = FaceBox {
            x1: (cx - half).clamp(0.0, 1.0),
            y1: (cy - half).clamp(0.0, 1.0),
            x2: (cx + half).clamp(0.0, 1.0),
            y2: (cy + half).clamp(0.0, 1.0),
        };
        let mut lm = Session::builder(&env)
            .unwrap()
            .commit_from_file(r"c:\Users\difer\Desktop\VtuberDif\assets\models\tracking\face_landmarks.onnx")
            .unwrap();
        let mut lm_buf = vec![0.0f32; 256 * 256 * 3];
        let res = run_face_landmarks(&mut lm, raw, w, h, fbox, &mut lm_buf);
        if let Some((pts, pres)) = res {
            let metrics = extract_face_metrics(&pts, true);
            println!("FaceMesh presence={:.4}, metrics={:?}", pres, metrics);
        } else {
            println!("FaceMesh returned None!");
        }
        let _ = cam.stop_stream();
        std::mem::forget(cam);
    }
}
