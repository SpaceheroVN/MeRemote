//! Trạng thái máy chủ: cấu hình, TOTP 30 giây, ghép nối, chờ duyệt, phiên và giới hạn thử sai.

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use hmac::{Hmac, Mac};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha1::Sha1;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::net::UdpSocket;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc;

pub const LOCAL_PAIR_TTL: u64 = 120;
pub const REMOTE_PAIR_TTL: u64 = 300;
pub const TOTP_STEP: u64 = 30;
pub const MAX_FAILURES: u32 = 5;
pub const BLOCK_SECONDS: f64 = 300.0;

pub fn now_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

pub fn random_slug(bytes_len: usize) -> String {
    let mut buf = vec![0u8; bytes_len];
    rand::thread_rng().fill_bytes(&mut buf);
    URL_SAFE_NO_PAD.encode(buf)
}

pub fn make_device_code() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut rnd = [0u8; 4];
    rand::thread_rng().fill_bytes(&mut rnd);
    let mut out = String::from("MR-");
    for b in rnd {
        out.push(ALPHABET[(b as usize) % ALPHABET.len()] as char);
    }
    out
}

pub fn generate_totp_at_step(secret: &[u8], counter: u64) -> String {
    let mut mac = Hmac::<Sha1>::new_from_slice(secret).expect("HMAC key");
    mac.update(&counter.to_be_bytes());
    let digest = mac.finalize().into_bytes();
    let offset = (digest[19] & 0x0f) as usize;
    let bin = ((digest[offset] as u32 & 0x7f) << 24)
        | ((digest[offset + 1] as u32) << 16)
        | ((digest[offset + 2] as u32) << 8)
        | (digest[offset + 3] as u32);
    format!("{:06}", bin % 1_000_000)
}

pub fn generate_totp_relative(secret: &[u8], created_at: f64, now: f64) -> (String, u64) {
    let elapsed = (now - created_at).max(0.0) as u64;
    let step = elapsed / TOTP_STEP;
    let remain = TOTP_STEP - (elapsed % TOTP_STEP);
    (generate_totp_at_step(secret, step), remain)
}

pub fn verify_totp_relative(secret: &[u8], created_at: f64, code: &str) -> bool {
    let cleaned = code.trim();
    if cleaned.len() != 6 || !cleaned.chars().all(|c| c.is_ascii_digit()) {
        return false;
    }
    let now = now_secs();
    let elapsed = (now - created_at).max(0.0) as u64;
    let step = elapsed / TOTP_STEP;
    let in_step = elapsed % TOTP_STEP;
    let curr = generate_totp_at_step(secret, step);
    if const_eq(curr.as_bytes(), cleaned.as_bytes()) {
        return true;
    }
    // Cho phép trễ tối đa 3 giây ngay sau khi mã vừa đổi.
    if step > 0 && in_step < 3 {
        let prev = generate_totp_at_step(secret, step - 1);
        if const_eq(prev.as_bytes(), cleaned.as_bytes()) {
            return true;
        }
    }
    false
}

pub fn const_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn detect_lan_ip() -> String {
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("8.8.8.8:80").is_ok() {
            if let Ok(addr) = sock.local_addr() {
                let ip = addr.ip().to_string();
                if !ip.starts_with("127.") && !ip.starts_with("169.254.") {
                    return ip;
                }
            }
        }
    }
    "127.0.0.1".to_string()
}

pub fn origin_allowed(origin: Option<&str>) -> bool {
    let Some(o) = origin else { return true };
    if o.is_empty() || o == "null" {
        return true;
    }
    o.starts_with("http://localhost:")
        || o.starts_with("http://127.0.0.1:")
        || o == "http://localhost"
        || o == "http://127.0.0.1"
        || o.starts_with("extension://")
        || o.starts_with("chrome-extension://")
}

fn default_true() -> bool {
    true
}

// ---------------- Config ----------------
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostConfig {
    pub mode: String,
    pub direct_connect: bool,
    pub fps: u32,
    pub jpeg_quality: u8,
    pub stream_scale: u32,
    pub ip_public: String,
    pub permission: String,
    pub language: String,
    pub theme: String,
    #[serde(default)]
    pub download_dir: String,
    #[serde(default = "default_true")]
    pub audio_enabled: bool,
}

impl Default for HostConfig {
    fn default() -> Self {
        Self {
            mode: "both".to_string(),
            direct_connect: false,
            fps: 60,
            jpeg_quality: 90,
            stream_scale: 100,
            ip_public: String::new(),
            permission: "view_only".to_string(),
            language: "auto".to_string(),
            theme: "auto".to_string(),
            download_dir: String::new(),
            audio_enabled: true,
        }
    }
}

impl HostConfig {
    /// Luôn cho phép truyền luồng màn hình (kể cả chế độ Chỉ tay cầm để người chơi nhìn thấy game).
    pub fn allows_screen(&self) -> bool {
        true
    }
    pub fn allows_remote_input(&self) -> bool {
        matches!(self.mode.as_str(), "both" | "remote_only")
    }
    pub fn allows_gamepad(&self) -> bool {
        matches!(self.mode.as_str(), "both" | "console_only")
    }
    pub fn default_controller_mode(&self) -> &'static str {
        if self.mode == "console_only" {
            "gamepad"
        } else {
            "remote"
        }
    }

    pub fn load(path: &PathBuf) -> Self {
        if let Ok(text) = fs::read_to_string(path) {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) {
                let mut cfg = Self::default();
                if let Some(m) = val.get("mode").and_then(|v| v.as_str()) {
                    if matches!(m, "both" | "console_only" | "remote_only") {
                        cfg.mode = m.to_string();
                    }
                }
                if let Some(d) = val.get("direct_connect").and_then(|v| v.as_bool()) {
                    cfg.direct_connect = d;
                }
                if let Some(f) = val.get("fps").and_then(|v| v.as_u64()) {
                    cfg.fps = (f as u32).clamp(1, 60);
                }
                if let Some(q) = val.get("jpeg_quality").and_then(|v| v.as_u64()) {
                    cfg.jpeg_quality = (q as u8).clamp(10, 95);
                }
                if let Some(s) = val.get("stream_scale").and_then(|v| v.as_u64()) {
                    cfg.stream_scale = (s as u32).clamp(25, 150);
                }
                if let Some(ip) = val.get("ip_public").and_then(|v| v.as_str()) {
                    cfg.ip_public = ip.trim().to_string();
                }
                if let Some(p) = val.get("permission").and_then(|v| v.as_str()) {
                    if matches!(p, "full_control" | "view_only") {
                        cfg.permission = p.to_string();
                    }
                }
                if let Some(l) = val.get("language").and_then(|v| v.as_str()) {
                    if matches!(l, "auto" | "vi" | "en") {
                        cfg.language = l.to_string();
                    }
                }
                if let Some(t) = val.get("theme").and_then(|v| v.as_str()) {
                    if matches!(t, "auto" | "dark" | "light") {
                        cfg.theme = t.to_string();
                    }
                }
                if let Some(dir) = val.get("download_dir").and_then(|v| v.as_str()) {
                    cfg.download_dir = crate::files::sanitize_dir_path(dir);
                }
                if let Some(a) = val.get("audio_enabled").and_then(|v| v.as_bool()) {
                    cfg.audio_enabled = a;
                }
                return cfg;
            }
        }
        Self::default()
    }

    pub fn save(&self, path: &PathBuf) {
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, json);
        }
    }
}

// ---------------- Pairing Ticket ----------------
#[derive(Debug, Clone)]
pub struct PairingTicket {
    pub slug: String,
    pub mode: String,
    pub totp_secret: [u8; 20],
    pub created_at: f64,
    pub expires_at: f64,
    pub used: bool,
}

impl PairingTicket {
    pub fn new(mode: &str, ttl_secs: u64) -> Self {
        let mut totp_secret = [0u8; 20];
        rand::thread_rng().fill_bytes(&mut totp_secret);
        let safe_mode = if mode == "remote" { "remote" } else { "local" };
        let created_at = now_secs();
        Self {
            slug: random_slug(24),
            mode: safe_mode.to_string(),
            totp_secret,
            created_at,
            expires_at: created_at + ttl_secs as f64,
            used: false,
        }
    }

    pub fn is_expired(&self) -> bool {
        now_secs() > self.expires_at
    }

    pub fn remaining_seconds(&self) -> u64 {
        (self.expires_at - now_secs()).max(0.0) as u64
    }

    pub fn current_code(&self) -> (String, u64) {
        generate_totp_relative(&self.totp_secret, self.created_at, now_secs())
    }

    pub fn verify(&self, code: &str) -> bool {
        !self.used && !self.is_expired() && verify_totp_relative(&self.totp_secret, self.created_at, code)
    }
}

// ---------------- Pending Approval ----------------
#[derive(Debug, Clone, Serialize)]
pub struct PendingEntry {
    pub session_id: String,
    pub slug: String,
    pub mode: String,
    pub device_label: String,
    pub created_at: f64,
    pub expires_at: f64,
    pub action: Option<String>,
}

// ---------------- Session ----------------
#[derive(Debug, Clone)]
pub struct SessionEntry {
    pub id: String,
    pub number: u32,
    pub device_code: String,
    pub device_slug: String,
    pub client_uid: String,
    pub conn_type: String,
    pub mode: String,
    pub status: String,
    pub created_at: f64,
    pub last_seen: f64,
    pub last_action_at: f64,
    pub secret: String,
    pub permission: String,
    pub direct_connect: bool,
    pub controller_mode: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SessionPublic {
    pub id: String,
    pub number: u32,
    pub player: String,
    pub player_slot: u32,
    pub device_code: String,
    pub device_slug: String,
    #[serde(rename = "type")]
    pub conn_type: String,
    pub mode: String,
    pub controller_mode: String,
    pub status: String,
    pub created_at: f64,
    pub last_seen: f64,
    pub last_action_at: f64,
    pub permission: String,
    pub direct_connect: bool,
}

impl SessionPublic {
    pub fn from_entry(s: &SessionEntry, player_slot: u32) -> Self {
        Self {
            id: s.id.clone(),
            number: s.number,
            player: format!("P{player_slot}"),
            player_slot,
            device_code: s.device_code.clone(),
            device_slug: s.device_slug.clone(),
            conn_type: s.conn_type.clone(),
            mode: s.mode.clone(),
            controller_mode: s.controller_mode.clone(),
            status: s.status.clone(),
            created_at: s.created_at,
            last_seen: s.last_seen,
            last_action_at: s.last_action_at,
            permission: s.permission.clone(),
            direct_connect: s.direct_connect,
        }
    }
}

// ---------------- Rate Limiter ----------------
#[derive(Default)]
pub struct AuthLimiter {
    entries: HashMap<String, (u32, f64)>,
}

impl AuthLimiter {
    fn prune(&mut self, now: f64) {
        self.entries.retain(|_, (_, blocked_until)| *blocked_until == 0.0 || now < *blocked_until);
    }

    pub fn check(&mut self, ip: &str) -> (bool, u64) {
        let now = now_secs();
        self.prune(now);
        if let Some((_, blocked_until)) = self.entries.get(ip) {
            if now < *blocked_until {
                return (false, (*blocked_until - now).max(1.0) as u64);
            }
        }
        (true, 0)
    }

    pub fn record_failure(&mut self, ip: &str) {
        let now = now_secs();
        self.prune(now);
        let entry = self.entries.entry(ip.to_string()).or_insert((0, 0.0));
        entry.0 += 1;
        if entry.0 >= MAX_FAILURES {
            entry.1 = now + BLOCK_SECONDS;
        }
    }

    pub fn reset(&mut self, ip: &str) {
        self.entries.remove(ip);
    }
}

// ---------------- Notifications (delivered to Edge/Chrome extension) ----------------
#[derive(Debug, Clone, Serialize)]
pub struct NotificationEntry {
    pub id: u64,
    pub kind: String,
    pub number: u32,
    pub device_code: String,
    pub conn_type: String,
    pub created_at: f64,
}

// ---------------- Global Store ----------------
pub struct AppStore {
    pub config: HostConfig,
    pub config_path: PathBuf,
    pub pairings: HashMap<String, PairingTicket>,
    pub pending: HashMap<String, PendingEntry>,
    pub sessions: HashMap<String, SessionEntry>,
    pub slug_to_session: HashMap<String, String>,
    pub client_to_session: HashMap<String, String>,
    pub control_tx: HashMap<String, mpsc::UnboundedSender<String>>,
    pub pressed_keys: HashMap<String, HashSet<u16>>,
    pub join_grants: HashMap<String, (String, f64)>,
    pub notifications: Vec<NotificationEntry>,
    pub next_notif_id: u64,
    pub limiter: AuthLimiter,
}

impl AppStore {
    pub fn new(config_path: PathBuf) -> Self {
        let config = HostConfig::load(&config_path);
        config.save(&config_path);
        Self {
            config,
            config_path,
            pairings: HashMap::new(),
            pending: HashMap::new(),
            sessions: HashMap::new(),
            slug_to_session: HashMap::new(),
            client_to_session: HashMap::new(),
            control_tx: HashMap::new(),
            pressed_keys: HashMap::new(),
            join_grants: HashMap::new(),
            notifications: Vec::new(),
            next_notif_id: 1,
            limiter: AuthLimiter::default(),
        }
    }

    /// Cấp mã bàn giao 1 lần (30s) từ `/ws/join` sang `/ws/device` để không bị hỏi duyệt 2 lần.
    pub fn issue_join_grant(&mut self, sid: &str) -> String {
        let now = now_secs();
        self.join_grants.retain(|_, (_, exp)| *exp > now);
        let token = random_slug(18);
        self.join_grants
            .insert(token.clone(), (sid.to_string(), now + 30.0));
        token
    }

    pub fn consume_join_grant(&mut self, grant: &str, sid: &str) -> bool {
        if grant.is_empty() {
            return false;
        }
        let now = now_secs();
        self.join_grants.retain(|_, (_, exp)| *exp > now);
        match self.join_grants.remove(grant) {
            Some((gsid, exp)) => gsid == sid && exp > now,
            None => false,
        }
    }

    /// Tính vị trí Player (P1, P2, P3, ...) theo thứ tự số phiên tăng dần.
    pub fn player_slot_for(&self, sid: &str) -> u32 {
        let mut sorted: Vec<(&String, u32)> = self
            .sessions
            .iter()
            .map(|(id, s)| (id, s.number))
            .collect();
        sorted.sort_by_key(|(_, n)| *n);
        for (idx, (id, _)) in sorted.iter().enumerate() {
            if id.as_str() == sid {
                return (idx + 1) as u32;
            }
        }
        1
    }

    pub fn push_notification(&mut self, kind: &str, number: u32, device_code: &str, conn_type: &str) {
        let id = self.next_notif_id;
        self.next_notif_id += 1;
        self.notifications.push(NotificationEntry {
            id,
            kind: kind.to_string(),
            number,
            device_code: device_code.to_string(),
            conn_type: conn_type.to_string(),
            created_at: now_secs(),
        });
        if self.notifications.len() > 50 {
            let excess = self.notifications.len() - 50;
            self.notifications.drain(0..excess);
        }
    }

    pub fn notifications_after(&self, after_id: u64) -> (Vec<NotificationEntry>, u64) {
        let latest = self.next_notif_id.saturating_sub(1);
        let items = self
            .notifications
            .iter()
            .filter(|n| n.id > after_id)
            .cloned()
            .collect();
        (items, latest)
    }

    pub fn next_session_number(&self) -> u32 {
        let used: HashSet<u32> = self.sessions.values().map(|s| s.number).collect();
        let mut n = 1;
        while used.contains(&n) {
            n += 1;
        }
        n
    }

    pub fn prune_pairings(&mut self) {
        let now = now_secs();
        self.pairings.retain(|_, v| now <= v.expires_at + 60.0);
    }

    pub fn create_or_reuse_session(&mut self, conn_type: &str, client_uid: &str) -> SessionEntry {
        let now = now_secs();
        let secret = random_slug(16);
        if !client_uid.is_empty() {
            if let Some(existing_id) = self.client_to_session.get(client_uid).cloned() {
                if let Some(s) = self.sessions.get_mut(&existing_id) {
                    s.conn_type = conn_type.to_string();
                    s.secret = secret;
                    s.status = "online".to_string();
                    s.last_seen = now;
                    s.last_action_at = now;
                    s.mode = self.config.mode.clone();
                    return s.clone();
                }
            }
        }
        let id = uuid::Uuid::new_v4().to_string();
        let number = self.next_session_number();
        let device_slug = random_slug(18);
        let device_code = make_device_code();
        let entry = SessionEntry {
            id: id.clone(),
            number,
            device_code,
            device_slug: device_slug.clone(),
            client_uid: client_uid.to_string(),
            conn_type: conn_type.to_string(),
            mode: self.config.mode.clone(),
            status: "online".to_string(),
            created_at: now,
            last_seen: now,
            last_action_at: now,
            secret,
            permission: self.config.permission.clone(),
            direct_connect: false,
            controller_mode: self.config.default_controller_mode().to_string(),
        };
        self.slug_to_session.insert(device_slug, id.clone());
        if !client_uid.is_empty() {
            self.client_to_session.insert(client_uid.to_string(), id.clone());
        }
        self.sessions.insert(id, entry.clone());
        entry
    }

    pub fn delete_session(&mut self, sid: &str) -> Option<SessionEntry> {
        let removed = self.sessions.remove(sid)?;
        self.slug_to_session.remove(&removed.device_slug);
        if !removed.client_uid.is_empty()
            && self.client_to_session.get(&removed.client_uid).map(|v| v.as_str()) == Some(sid)
        {
            self.client_to_session.remove(&removed.client_uid);
        }
        self.control_tx.remove(sid);
        self.join_grants.retain(|_, (gsid, _)| gsid != sid);
        Some(removed)
    }

    /// Trả về true nếu thiết bị này đã từng ghép nối và chủ máy bật "Trực tiếp kết nối" cho riêng phiên đó.
    pub fn session_allows_direct_connect(&self, client_uid: &str) -> bool {
        if client_uid.is_empty() {
            return false;
        }
        let Some(sid) = self.client_to_session.get(client_uid) else {
            return false;
        };
        self.sessions
            .get(sid)
            .map(|s| s.direct_connect)
            .unwrap_or(false)
    }

    pub fn list_sessions(&self) -> Vec<SessionPublic> {
        let mut sorted: Vec<&SessionEntry> = self.sessions.values().collect();
        sorted.sort_by_key(|s| s.number);
        sorted
            .into_iter()
            .enumerate()
            .map(|(idx, s)| SessionPublic::from_entry(s, (idx + 1) as u32))
            .collect()
    }

    pub fn list_pending(&mut self) -> Vec<PendingEntry> {
        let now = now_secs();
        let mut out = Vec::new();
        for p in self.pending.values_mut() {
            if now > p.expires_at && p.action.is_none() {
                p.action = Some("expired".to_string());
            }
            if p.action.is_none() || now <= p.expires_at {
                out.push(p.clone());
            }
        }
        out.sort_by(|a, b| {
            b.created_at
                .partial_cmp(&a.created_at)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        out
    }

    pub fn resolve_pending(&mut self, req_id: &str, action: &str) -> bool {
        let now = now_secs();
        let Some(p) = self.pending.get_mut(req_id) else {
            return false;
        };
        if now > p.expires_at && p.action.is_none() {
            p.action = Some("expired".to_string());
        }
        if p.action.is_some() {
            return false;
        }
        p.action = Some(action.to_string());
        true
    }
}
