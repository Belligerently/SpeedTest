//! Speed Test: how fast the 3DS itself receives and sends, against
//! Cloudflare's speed test servers (the ones speed.cloudflare.com uses).
//!
//! Every number is measured on the console: download counts the bytes this
//! app reads off its TCP connection, upload the bytes the console takes from
//! it to send, ping the round trip of an HTTP request on an open connection.
#![no_std]

extern crate alloc;

use aurora::g2d::{self, Canvas};
use aurora::math::{self, PI, cos, sin};
use aurora::net::TcpStream;
use aurora::{fs, net, system, *};

aurora::main!(main);

const HOST: &str = "speed.cloudflare.com";
const PINGS: usize = 10;
/// Seconds each transfer runs; the first is TCP warming up and not counted.
const RUN_S: f32 = 10.0;
const WARMUP_S: f32 = 1.0;
const DOWN_BYTES: u64 = 50_000_000;
const UP_BYTES: u64 = 20_000_000;
/// How long a frame spends on the network while a transfer runs: the
/// console's receive window is 32 KB, so the app keeps draining it.
const WORK_US: u64 = 40_000;

const BG: Color = Color::rgb(16, 18, 24);
const PANEL: Color = Color::rgb(30, 34, 44);
const DIM: Color = Color::rgb(130, 137, 152);
const TEXT: Color = Color::rgb(230, 233, 240);
const DOWN: Color = Color::rgb(88, 200, 222);
const UP: Color = Color::rgb(190, 140, 240);
const PING: Color = Color::rgb(222, 193, 132);
const BAD: Color = Color::rgb(240, 130, 130);

fn now_s() -> f32 {
    system::micros() as f32 / 1e6
}

fn mbps(bytes: u64, seconds: f32) -> f32 {
    if seconds <= 0.0 { 0.0 } else { bytes as f32 * 8.0 / 1e6 / seconds }
}

/// An HTTP/1.1 connection to the test server, kept open between requests.
struct Conn {
    tcp: TcpStream,
    buf: Vec<u8>,
}

struct Head {
    status: u16,
    colo: Option<String>,
}

impl Conn {
    fn open() -> Result<Conn> {
        let tcp = TcpStream::connect(HOST, 80)?;
        tcp.set_read_timeout(Some(8000))?;
        tcp.set_write_timeout(Some(8000))?;
        Ok(Conn { tcp, buf: Vec::new() })
    }

    /// Sends a request's head and waits for the reply's head; anything of the
    /// body that came with it stays in `buf`.
    fn exchange(&mut self, request: &str) -> Result<Head> {
        self.tcp.write_all(request.as_bytes())?;
        self.read_head()
    }

    fn read_head(&mut self) -> Result<Head> {
        let mut chunk = [0u8; 2048];
        loop {
            if let Some(end) = self.buf.windows(4).position(|w| w == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&self.buf[..end]).into_owned();
                self.buf.drain(..end + 4);
                let status = head.split(' ').nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
                let colo = head.split("\r\n").find_map(|l| {
                    let (n, v) = l.split_once(':')?;
                    n.trim().eq_ignore_ascii_case("cf-meta-colo").then(|| v.trim().into())
                });
                return Ok(Head { status, colo });
            }
            match self.tcp.read(&mut chunk)? {
                0 => return Err(Error("the server closed the connection".into())),
                n => self.buf.extend_from_slice(&chunk[..n]),
            }
        }
    }
}

/// Bytes moved over time, for the live speed and the result.
struct Transfer {
    conn: Conn,
    start: f32,
    total: u64,
    /// (seconds since start, total bytes), once a frame.
    samples: Vec<(f32, u64)>,
    peak: f32,
}

impl Transfer {
    fn new(conn: Conn, already: u64) -> Transfer {
        Transfer { conn, start: now_s(), total: already, samples: vec![(0.0, 0)], peak: 0.0 }
    }
    fn elapsed(&self) -> f32 {
        now_s() - self.start
    }
    fn sample(&mut self) {
        let t = self.elapsed();
        self.samples.push((t, self.total));
        let live = self.live();
        if t > WARMUP_S {
            self.peak = self.peak.max(live);
        }
    }
    /// Over the last half second.
    fn live(&self) -> f32 {
        let &(t1, b1) = self.samples.last().unwrap();
        let &(t0, b0) = self.samples.iter().rev().find(|s| t1 - s.0 >= 0.5).unwrap_or(&self.samples[0]);
        mbps(b1 - b0, t1 - t0)
    }
    /// Everything after the warm-up.
    fn result(&self) -> f32 {
        let &(t1, b1) = self.samples.last().unwrap();
        match self.samples.iter().find(|s| s.0 >= WARMUP_S) {
            Some(&(t0, b0)) if t1 - t0 > 0.5 => mbps(b1 - b0, t1 - t0),
            _ => mbps(b1, t1),
        }
    }
}

#[derive(Clone, Default)]
struct Results {
    colo: Option<String>,
    ping: Option<f32>,
    jitter: Option<f32>,
    down: Option<f32>,
    down_peak: Option<f32>,
    up: Option<f32>,
}

enum Phase {
    Idle,
    Connecting,
    Ping { conn: Conn, times: Vec<f32> },
    Download(Transfer),
    Upload(Transfer),
    Done,
    Failed(String),
}

struct App {
    phase: Phase,
    results: Results,
    history: Vec<String>,
    /// The needle, eased towards the live speed.
    needle: f32,
    scale: f32,
}

fn history_path() -> String {
    format!("{}/history.txt", system::app_dir())
}

fn load_history() -> Vec<String> {
    fs::read_to_string(&history_path()).map(|s| s.lines().filter(|l| !l.is_empty()).map(String::from).collect()).unwrap_or_default()
}

fn opt(v: Option<f32>, digits: usize) -> String {
    v.map_or("-".into(), |v| format!("{v:.digits$}"))
}

impl App {
    fn start(&mut self) {
        self.results = Results::default();
        self.needle = 0.0;
        self.scale = 10.0;
        self.phase = Phase::Connecting;
    }

    /// One frame's worth of the test.
    fn step(&mut self) -> Result<()> {
        let phase = core::mem::replace(&mut self.phase, Phase::Idle);
        self.phase = match phase {
            Phase::Connecting => {
                net::on_wait(Some(joining));
                let joined = net::connect();
                net::on_wait(None);
                joined?;
                Phase::Ping { conn: Conn::open()?, times: Vec::new() }
            }
            Phase::Ping { mut conn, mut times } => {
                let t0 = system::micros();
                let head = conn.exchange(&format!("GET /__down?bytes=0 HTTP/1.1\r\nHost: {HOST}\r\n\r\n"))?;
                let ms = (system::micros() - t0) as f32 / 1000.0;
                if head.status != 200 {
                    return Err(Error(format!("the server answered {}", head.status)));
                }
                if self.results.colo.is_none() {
                    self.results.colo = head.colo;
                }
                times.push(ms);
                // The first warms the connection up; the rest count.
                let counted = &times[1.min(times.len())..];
                if !counted.is_empty() {
                    let mut sorted = counted.to_vec();
                    sorted.sort_by(|a, b| a.total_cmp(b));
                    self.results.ping = Some(sorted[sorted.len() / 2]);
                    let diffs: f32 = counted.windows(2).map(|w| (w[1] - w[0]).abs()).sum();
                    self.results.jitter = Some(if counted.len() > 1 { diffs / (counted.len() - 1) as f32 } else { 0.0 });
                }
                if times.len() > PINGS {
                    let head = conn.exchange(&format!("GET /__down?bytes={DOWN_BYTES} HTTP/1.1\r\nHost: {HOST}\r\n\r\n"))?;
                    if head.status != 200 {
                        return Err(Error(format!("the download answered {}", head.status)));
                    }
                    let already = conn.buf.len() as u64;
                    conn.buf.clear();
                    Phase::Download(Transfer::new(conn, already))
                } else {
                    Phase::Ping { conn, times }
                }
            }
            Phase::Download(mut tr) => {
                let mut chunk = [0u8; 16384];
                let until = system::micros() + WORK_US;
                let mut ended = false;
                while system::micros() < until && tr.total < DOWN_BYTES {
                    match tr.conn.tcp.try_read(&mut chunk)? {
                        Some(0) => {
                            ended = true;
                            break;
                        }
                        Some(n) => tr.total += n as u64,
                        None => {}
                    }
                }
                tr.sample();
                if ended || tr.total >= DOWN_BYTES || tr.elapsed() >= RUN_S {
                    self.results.down = Some(tr.result());
                    self.results.down_peak = Some(tr.peak);
                    // The server is still sending: reset rather than wait for it.
                    tr.conn.tcp.abort();
                    let mut conn = Conn::open()?;
                    conn.tcp.write_all(
                        format!("POST /__up HTTP/1.1\r\nHost: {HOST}\r\nContent-Type: application/octet-stream\r\nContent-Length: {UP_BYTES}\r\n\r\n").as_bytes(),
                    )?;
                    self.needle = 0.0;
                    self.scale = 10.0;
                    Phase::Upload(Transfer::new(conn, 0))
                } else {
                    Phase::Download(tr)
                }
            }
            Phase::Upload(mut tr) => {
                let zeros = [0u8; 4096];
                let until = system::micros() + WORK_US;
                while system::micros() < until && tr.total < UP_BYTES {
                    let n = (UP_BYTES - tr.total).min(zeros.len() as u64) as usize;
                    if let Some(sent) = tr.conn.tcp.try_write(&zeros[..n])? {
                        tr.total += sent as u64;
                    }
                }
                tr.sample();
                if tr.total >= UP_BYTES || tr.elapsed() >= RUN_S {
                    self.results.up = Some(tr.result());
                    tr.conn.tcp.abort();
                    self.save();
                    Phase::Done
                } else {
                    Phase::Upload(tr)
                }
            }
            other => other,
        };
        Ok(())
    }

    fn save(&mut self) {
        let r = &self.results;
        let when = system::now().map_or("?".into(), |d| format!("{}-{:02}-{:02} {:02}:{:02}", d.year, d.month, d.day, d.hour, d.minute));
        let line = format!("{when},{},{},{},{},{}", r.colo.as_deref().unwrap_or("?"), opt(r.ping, 0), opt(r.jitter, 0), opt(r.down, 1), opt(r.up, 1));
        self.history.push(line);
        let keep = self.history.len().saturating_sub(100);
        self.history.drain(..keep);
        let mut text = self.history.join("\n");
        text.push('\n');
        let _ = fs::write(&history_path(), &text);
    }

    fn live(&self) -> Option<(f32, Color, &'static str)> {
        match &self.phase {
            Phase::Download(t) => Some((t.live(), DOWN, "Download")),
            Phase::Upload(t) => Some((t.live(), UP, "Upload")),
            _ => None,
        }
    }
}

/// While joining Wi-Fi, which can take 25 seconds the first time.
fn joining(ms: u32) {
    let s = Screen::Top;
    s.clear(BG);
    s.print(140, 100, Font::Title, TEXT, "Joining Wi-Fi");
    let dots = ".".repeat((ms / 400 % 4) as usize);
    s.print(140, 130, Font::Regular, DIM, &format!("{} s{dots}", ms / 1000));
    present();
}

const SCALES: [f32; 6] = [5.0, 10.0, 25.0, 50.0, 100.0, 250.0];

fn main() {
    let mut app = App { phase: Phase::Idle, results: Results::default(), history: load_history(), needle: 0.0, scale: 10.0 };
    g2d::background(BG);
    while app_loop() {
        let down = keys_down();
        if down.contains(Keys::START) {
            break;
        }
        let busy = !matches!(app.phase, Phase::Idle | Phase::Done | Phase::Failed(_));
        let t = touch();
        let pressed = down.contains(Keys::A) || (t.down && t.x >= 60 && t.x < 260 && t.y >= 86 && t.y < 130);
        if pressed && !busy {
            app.start();
        }
        if down.contains(Keys::B) && busy {
            app.phase = Phase::Failed("Stopped".into());
        }
        if let Err(e) = app.step() {
            app.phase = Phase::Failed(e.0);
        }
        if let Some((v, _, _)) = app.live() {
            app.needle += (v - app.needle) * 0.25;
            while app.scale < 250.0 && app.needle > app.scale * 0.95 {
                app.scale = SCALES.iter().copied().find(|&s| s > app.scale).unwrap_or(250.0);
            }
        } else if !matches!(app.phase, Phase::Ping { .. } | Phase::Connecting) {
            app.needle *= 0.85;
        }
        draw_top(&app);
        draw_bottom(&app);
    }
}

fn centred(c: &mut Canvas, font: Font, scale: f32, cx: f32, y: f32, color: Color, s: &str) {
    let w = text_width(font, s) as f32 * scale;
    c.text_scaled(font, cx - w / 2.0, y, scale, color, 255, s);
}

fn draw_top(app: &App) {
    let Ok(mut f) = g2d::begin(Screen::Top) else {
        Screen::Top.clear(BG);
        Screen::Top.print(20, 100, Font::Bold, TEXT, "Speed Test needs the GPU:");
        Screen::Top.print(20, 124, Font::Regular, DIM, "start it from the Home Menu.");
        return;
    };
    f.rect_gradient(0.0, 0.0, 400.0, 240.0, Color::rgb(26, 30, 40), BG, 255);
    f.text(Font::Bold, 12.0, 10.0, TEXT, "Speed Test");
    let server = app.results.colo.as_deref().map_or("Cloudflare".into(), |c| format!("Cloudflare {c}"));
    let w = text_width(Font::Small, &server) as f32;
    f.text(Font::Small, 388.0 - w, 13.0, DIM, &server);

    let (live, color, label) = app.live().unwrap_or((0.0, DOWN, ""));
    let (cx, cy, r) = (200.0, 136.0, 92.0);
    let (a0, sweep) = (0.75 * PI, 1.5 * PI);
    let point = |frac: f32, rad: f32| {
        let a = a0 + sweep * frac;
        (cx + cos(a) * rad, cy + sin(a) * rad)
    };
    let fill = (app.needle / app.scale).clamp(0.0, 1.0);
    let n = 60;
    for i in 0..n {
        let (s, e) = (i as f32 / n as f32, (i + 1) as f32 / n as f32);
        let lit = e <= fill + 0.0001;
        f.line(point(s, r), point(e + 0.004, r), 12.0, if lit { color } else { PANEL }, 255);
    }
    for k in 0..=4 {
        let frac = k as f32 / 4.0;
        let (x, y) = point(frac, r - 22.0);
        let v = app.scale * frac;
        let s = if v == math::floor(v) { format!("{v:.0}") } else { format!("{v:.1}") };
        centred(&mut f, Font::Small, 1.0, x, y - 6.0, DIM, &s);
    }
    if app.live().is_some() || app.needle > 0.05 {
        let (nx, ny) = point(fill, r - 34.0);
        f.line((cx, cy), (nx, ny), 3.0, TEXT, 255);
        f.rect(cx - 5.0, cy - 5.0, 10.0, 10.0, TEXT, 255);
    }

    let (big, caption, cap_color) = match &app.phase {
        Phase::Idle => ("-".into(), "Press A or touch Start".into(), DIM),
        Phase::Connecting => ("-".into(), "Connecting".into(), DIM),
        Phase::Ping { .. } => (opt(app.results.ping, 0), "Ping, ms".into(), PING),
        Phase::Download(_) | Phase::Upload(_) => (format!("{live:.1}"), format!("{label}, Mbps"), color),
        Phase::Done => (opt(app.results.down, 1), "Download, Mbps".into(), DOWN),
        Phase::Failed(_) => ("!".into(), "See below".into(), BAD),
    };
    centred(&mut f, Font::Title, 2.0, cx, cy + 22.0, TEXT, &big);
    centred(&mut f, Font::Small, 1.0, cx, cy + 66.0, cap_color, &caption);
    let _ = f.end();
}

fn card(s: Screen, x: i32, title: &str, value: &str, unit: &str, extra: &str, color: Color) {
    s.round_rect(x, 8, 96, 70, 8, PANEL);
    s.print(x + 8, 14, Font::Small, color, title);
    s.print(x + 8, 32, Font::Title, TEXT, value);
    s.print(x + 8 + text_width(Font::Title, value) + 4, 40, Font::Small, DIM, unit);
    s.print(x + 8, 60, Font::Small, DIM, extra);
}

fn draw_bottom(app: &App) {
    let s = Screen::Bottom;
    s.clear(BG);
    let r = &app.results;
    card(s, 8, "Ping", &opt(r.ping, 0), "ms", &r.jitter.map_or(String::new(), |j| format!("jitter {j:.0} ms")), PING);
    let down_extra = r.down_peak.map_or(String::new(), |p| format!("peak {p:.1}"));
    card(s, 112, "Download", &opt(r.down, 1), "Mbps", &down_extra, DOWN);
    card(s, 216, "Upload", &opt(r.up, 1), "Mbps", "", UP);

    let busy = !matches!(app.phase, Phase::Idle | Phase::Done | Phase::Failed(_));
    let (label, fill) = match app.phase {
        Phase::Idle => ("Start", system::accent()),
        _ if busy => ("Testing   B stops", PANEL),
        _ => ("Run again", system::accent()),
    };
    s.round_rect(60, 86, 200, 44, 22, fill);
    let w = text_width(Font::Bold, label);
    s.print(160 - w / 2, 100, Font::Bold, if busy { DIM } else { BG }, label);

    if let Phase::Failed(msg) = &app.phase {
        s.print(12, 140, Font::Small, BAD, msg);
    }
    s.print(12, 156, Font::Small, DIM, "Recent         ping   down    up");
    for (i, line) in app.history.iter().rev().take(4).enumerate() {
        let f: Vec<&str> = line.split(',').collect();
        if f.len() >= 6 {
            let y = 172 + i as i32 * 15;
            let when = f[0].get(5..).unwrap_or(f[0]);
            s.print(12, y, Font::Small, TEXT, when);
            s.print(110, y, Font::Small, TEXT, f[2]);
            s.print(150, y, Font::Small, TEXT, f[4]);
            s.print(196, y, Font::Small, TEXT, f[5]);
            s.print(240, y, Font::Small, DIM, f[1]);
        }
    }
    s.print(12, 228, Font::Small, DIM, "Mbps, measured on this console   START quits");
}
