//! Motor de transferencia. Una tarea por envío, en cada extremo.

use crate::{
    connection_manager::{DialError, Link},
    device_identity::clean_name,
    file_manager::{self as fm, Manifest},
    integrity::Hasher,
    protocol::{Control, FileMeta, Frame, Offer, PLAN_DONE, PLAN_SKIP, VERSION},
    settings::{Confirm, Duplicates, Settings},
};
use serde::Serialize;
use std::{
    collections::{HashSet, VecDeque},
    future::Future,
    io,
    path::PathBuf,
    pin::Pin,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::{
    fs::File,
    io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt},
    sync::{mpsc, Semaphore},
    time::{sleep, timeout},
};

/// Lo que se conserva tras un corte se borra pasado este tiempo.
const KEEP_PARTIAL: Duration = Duration::from_secs(600);
const ANSWER_WAIT: Duration = Duration::from_secs(300);
const RECONNECT_WAITS: [u64; 4] = [1, 3, 6, 12];
const FILE_ATTEMPTS: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Queued,
    Connecting,
    /// Esperando a que alguien acepte (en el receptor, a esta persona).
    Asking,
    Transferring,
    Paused,
    Reconnecting,
    Completed,
    Rejected,
    Cancelled,
    Failed,
}

impl State {
    pub fn ended(self) -> bool {
        matches!(self, State::Completed | State::Rejected | State::Cancelled | State::Failed)
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct View {
    pub id: String,
    pub sending: bool,
    pub peer_id: String,
    pub peer_name: String,
    pub peer_user: String,
    /// Ya se ha aceptado algo de este equipo.
    pub known: bool,
    pub code: String,
    pub state: State,
    pub message: String,
    pub items: Vec<String>,
    pub items_total: usize,
    pub files_total: usize,
    pub files_done: usize,
    pub skipped: usize,
    pub failed: Vec<String>,
    pub conflicts: usize,
    pub bytes_total: u64,
    pub bytes_done: u64,
    pub file: String,
    pub file_size: u64,
    pub file_done: u64,
    pub speed: f64,
    pub paused_here: bool,
    pub folder: PathBuf,
}

#[derive(Debug)]
pub enum Cmd {
    Decide { accept: bool, policy: Option<Duplicates> },
    Pause,
    Resume,
    Cancel,
    Retry,
}

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Lo que el motor necesita del resto del programa.
pub trait Host: Send + Sync {
    fn emit(&self, view: &View);
    fn settings(&self) -> Settings;
    fn dial<'a>(&'a self, peer_id: &'a str) -> BoxFuture<'a, Result<Link, DialError>>;
    fn is_known(&self, peer_id: &str) -> bool;
    fn remember(&self, peer_id: &str, name: &str);
    fn me(&self) -> (String, String);
    fn slots(&self) -> Arc<Semaphore>;
}

struct Meter {
    at: Instant,
    bytes: u64,
    emitted: Instant,
}

pub struct Transfer {
    pub id: String,
    pub peer_id: String,
    view: Mutex<View>,
    meter: Mutex<Meter>,
    cmd: Mutex<mpsc::UnboundedSender<Cmd>>,
    /// Emisor: lo que hay que enviar. Se conserva para reintentar.
    job: Option<Arc<Manifest>>,
    /// Receptor: por aquí llega la conexión nueva tras un corte.
    attach: Option<mpsc::Sender<(Link, Offer)>>,
}

pub struct Inbox {
    pub cmds: mpsc::UnboundedReceiver<Cmd>,
    pub attach: mpsc::Receiver<(Link, Offer)>,
}

enum Fail {
    Lost(String),
    Cancelled(String),
    Rejected(String),
    Failed(String),
    /// Ha llegado una conexión nueva para esta misma transferencia.
    Switch(Box<(Link, Offer)>),
}

impl From<io::Error> for Fail {
    fn from(e: io::Error) -> Self {
        match e.kind() {
            io::ErrorKind::InvalidData => Fail::Failed("El otro equipo ha enviado datos no válidos.".into()),
            _ => Fail::Lost("Se ha cortado la conexión.".into()),
        }
    }
}

const BY_PEER: &str = "Cancelado en el otro equipo.";
const BY_ME: &str = "Cancelado.";

pub fn new_id() -> String {
    // Dos generadores del sistema bastan: es un identificador, no un secreto.
    use std::hash::{BuildHasher, RandomState};
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
    format!("{:016x}{:016x}", RandomState::new().hash_one(now), RandomState::new().hash_one(!now))
}

impl Transfer {
    fn new(view: View, job: Option<Arc<Manifest>>) -> (Arc<Self>, Inbox) {
        let (cmd, cmds) = mpsc::unbounded_channel();
        let (attach_tx, attach) = mpsc::channel(1);
        let now = Instant::now();
        let t = Self {
            id: view.id.clone(),
            peer_id: view.peer_id.clone(),
            attach: job.is_none().then_some(attach_tx),
            view: Mutex::new(view),
            meter: Mutex::new(Meter { at: now, bytes: 0, emitted: now }),
            cmd: Mutex::new(cmd),
            job,
        };
        (Arc::new(t), Inbox { cmds, attach })
    }

    pub fn sending(peer_id: &str, peer_name: &str, known: bool, m: Manifest) -> (Arc<Self>, Inbox) {
        let view = View {
            id: new_id(),
            sending: true,
            peer_id: peer_id.into(),
            peer_name: peer_name.into(),
            peer_user: String::new(),
            known,
            code: String::new(),
            state: State::Queued,
            message: String::new(),
            items: m.top.iter().take(20).cloned().collect(),
            items_total: m.top.len(),
            files_total: m.files.len(),
            files_done: 0,
            skipped: 0,
            failed: vec![],
            conflicts: 0,
            bytes_total: m.total,
            bytes_done: 0,
            file: String::new(),
            file_size: 0,
            file_done: 0,
            speed: 0.0,
            paused_here: false,
            folder: PathBuf::new(),
        };
        Self::new(view, Some(Arc::new(m)))
    }

    pub fn receiving(link: &Link, offer: &Offer, total: u64, known: bool, folder: PathBuf) -> (Arc<Self>, Inbox) {
        let mut seen = HashSet::new();
        let top: Vec<String> = offer
            .files
            .iter()
            .map(|f| f.path.as_str())
            .chain(offer.dirs.iter().map(String::as_str))
            .map(|p| p.split('/').next().unwrap_or(p))
            .filter(|p| seen.insert(p.to_string()))
            .map(String::from)
            .collect();
        let view = View {
            id: offer.transfer_id.clone(),
            sending: false,
            peer_id: link.peer_id.clone(),
            peer_name: clean_name(&offer.name, "Equipo sin nombre"),
            peer_user: clean_name(&offer.user, ""),
            known,
            code: link.code.clone(),
            state: State::Asking,
            message: String::new(),
            items_total: top.len(),
            items: top.into_iter().take(20).collect(),
            files_total: offer.files.len(),
            files_done: 0,
            skipped: 0,
            failed: vec![],
            conflicts: 0,
            bytes_total: total,
            bytes_done: 0,
            file: String::new(),
            file_size: 0,
            file_done: 0,
            speed: 0.0,
            paused_here: false,
            folder,
        };
        Self::new(view, None)
    }

    pub fn view(&self) -> View {
        self.view.lock().unwrap().clone()
    }

    pub fn is_sending(&self) -> bool {
        self.job.is_some()
    }

    pub fn command(&self, c: Cmd) {
        let _ = self.cmd.lock().unwrap().send(c);
    }

    /// Entrega una conexión nueva; la devuelve si la tarea ya terminó.
    pub async fn attach(&self, link: Link, offer: Offer) -> Result<(), (Link, Offer)> {
        match &self.attach {
            Some(tx) if !self.view().state.ended() => tx.send((link, offer)).await.map_err(|e| e.0),
            _ => Err((link, offer)),
        }
    }

    /// Prepara un envío terminado para volver a intentarlo.
    pub fn rearm(&self, host: &dyn Host) -> Option<Inbox> {
        if !self.is_sending() || !self.view().state.ended() {
            return None;
        }
        let (cmd, cmds) = mpsc::unbounded_channel();
        *self.cmd.lock().unwrap() = cmd;
        self.update(host, |v| {
            v.state = State::Queued;
            v.message.clear();
            v.failed.clear();
        });
        Some(Inbox { cmds, attach: mpsc::channel(1).1 })
    }

    fn update(&self, host: &dyn Host, f: impl FnOnce(&mut View)) {
        let snapshot = {
            let mut v = self.view.lock().unwrap();
            f(&mut v);
            v.clone()
        };
        host.emit(&snapshot);
    }

    /// Avance de bytes: actualiza la velocidad y limita los avisos a 8 por segundo.
    fn advance(&self, host: &dyn Host, n: u64) {
        let mut v = self.view.lock().unwrap();
        v.bytes_done += n;
        v.file_done += n;
        let mut m = self.meter.lock().unwrap();
        m.bytes += n;
        let window = m.at.elapsed().as_secs_f64();
        if window >= 0.5 {
            let now = m.bytes as f64 / window;
            v.speed = if v.speed == 0.0 { now } else { v.speed * 0.6 + now * 0.4 };
            (m.at, m.bytes) = (Instant::now(), 0);
        }
        if m.emitted.elapsed() >= Duration::from_millis(125) {
            m.emitted = Instant::now();
            let snapshot = v.clone();
            drop((v, m));
            host.emit(&snapshot);
        }
    }

    fn reset_speed(&self) {
        self.view.lock().unwrap().speed = 0.0;
        let mut m = self.meter.lock().unwrap();
        (m.at, m.bytes) = (Instant::now(), 0);
    }

    fn end(&self, host: &dyn Host, r: Result<(), Fail>) {
        self.update(host, |v| {
            v.speed = 0.0;
            v.paused_here = false;
            (v.state, v.message) = match r {
                Ok(()) if v.failed.is_empty() => (State::Completed, String::new()),
                Ok(()) => (State::Failed, format!("No se han podido guardar {} de {} archivos.", v.failed.len(), v.files_total)),
                Err(Fail::Cancelled(m)) => (State::Cancelled, m),
                Err(Fail::Rejected(m)) => (State::Rejected, m),
                Err(Fail::Lost(m) | Fail::Failed(m)) => (State::Failed, m),
                Err(Fail::Switch(_)) => (State::Failed, String::new()),
            };
        });
    }
}

// ---------- Pausa: cada lado solo puede reanudar lo que pausó ----------

#[derive(Default)]
struct Pause {
    here: bool,
    there: bool,
}

impl Pause {
    fn on(&self) -> bool {
        self.here || self.there
    }
    fn show(&self, t: &Transfer, host: &dyn Host) {
        t.reset_speed();
        t.update(host, |v| {
            v.paused_here = self.here;
            v.state = if self.on() { State::Paused } else { State::Transferring };
            v.message = if self.there && !self.here { "En pausa en el otro equipo.".into() } else { String::new() };
        });
    }
}

// ---------- Emisor ----------

pub async fn run_send(t: Arc<Transfer>, host: Arc<dyn Host>, mut inbox: Inbox) {
    let job = t.job.clone().expect("solo los envíos llegan aquí");
    let slots = host.slots();
    let mut accepted = false;
    let result = async {
        // Concurrencia controlada: el resto espera su turno.
        let _slot = tokio::select! {
            s = slots.acquire_owned() => s.map_err(|_| Fail::Cancelled(BY_ME.into()))?,
            _ = cancelled(&mut inbox.cmds) => return Err(Fail::Cancelled(BY_ME.into())),
        };
        let mut tries = 0;
        loop {
            let before = t.view().files_done;
            match send_once(&t, &*host, &job, &mut inbox.cmds, &mut accepted).await {
                Err(Fail::Lost(m)) if accepted => {
                    if t.view().files_done > before {
                        tries = 0;
                    }
                    let Some(wait) = RECONNECT_WAITS.get(tries) else { return Err(Fail::Lost(m)) };
                    tries += 1;
                    t.reset_speed();
                    t.update(&*host, |v| {
                        v.state = State::Reconnecting;
                        v.message = "Se ha cortado la conexión. Reintentando…".into();
                    });
                    tokio::select! {
                        _ = sleep(Duration::from_secs(*wait)) => {}
                        _ = cancelled(&mut inbox.cmds) => return Err(Fail::Cancelled(BY_ME.into())),
                    }
                }
                r => return r,
            }
        }
    }
    .await;
    t.end(&*host, result);
}

async fn cancelled(cmds: &mut mpsc::UnboundedReceiver<Cmd>) {
    while !matches!(cmds.recv().await, Some(Cmd::Cancel) | None) {}
}

struct Sending<'a> {
    t: &'a Transfer,
    host: &'a dyn Host,
    cmds: &'a mut mpsc::UnboundedReceiver<Cmd>,
    link: Link,
    pause: Pause,
    files: &'a [FileMeta],
    waiting: HashSet<usize>,
    attempts: Vec<u32>,
    queue: VecDeque<(usize, u64)>,
    finished: bool,
}

async fn send_once(
    t: &Transfer,
    host: &dyn Host,
    job: &Manifest,
    cmds: &mut mpsc::UnboundedReceiver<Cmd>,
    accepted: &mut bool,
) -> Result<(), Fail> {
    if !*accepted {
        t.update(host, |v| v.state = State::Connecting);
    }
    let link = tokio::select! {
        r = host.dial(&t.peer_id) => r.map_err(|e| match e {
            DialError::NoAnswer => Fail::Lost("El equipo no responde. Puede que su firewall lo bloquee, que el router aísle los equipos Wi-Fi entre sí o que se haya desconectado.".into()),
            DialError::Refused => Fail::Lost("NexoDrop no está abierto en el otro equipo.".into()),
            DialError::WrongIdentity => Fail::Failed("Ese equipo no es quien dice ser. No se ha enviado nada.".into()),
            DialError::Other(m) => Fail::Lost(format!("No se ha podido establecer una conexión segura ({m}).")),
        })?,
        _ = cancelled(cmds) => return Err(Fail::Cancelled(BY_ME.into())),
    };
    let (name, user) = host.me();
    let offer = Offer { v: VERSION, transfer_id: t.id.clone(), name, user, files: job.files.clone(), dirs: job.dirs.clone() };
    link.send(Control::Offer(offer)).await?;
    if !*accepted {
        t.update(host, |v| {
            v.state = State::Asking;
            v.code = link.code.clone();
        });
    }
    let mut s = Sending {
        t,
        host,
        cmds,
        link,
        pause: Pause::default(),
        files: &job.files,
        waiting: HashSet::new(),
        attempts: vec![0; job.files.len()],
        queue: VecDeque::new(),
        finished: false,
    };
    let r = s.run(job, accepted).await;
    if !matches!(r, Err(Fail::Lost(_))) {
        s.link.close().await;
    }
    r
}

impl Sending<'_> {
    async fn run(&mut self, job: &Manifest, accepted: &mut bool) -> Result<(), Fail> {
        let plan = self.answer().await?;
        if plan.len() != self.files.len() {
            return Err(io::Error::from(io::ErrorKind::InvalidData).into());
        }
        *accepted = true;
        let (mut skipped, mut total, mut done, mut files_done) = (0, 0u64, 0u64, 0);
        for (i, (&p, f)) in plan.iter().zip(self.files).enumerate() {
            match p {
                PLAN_SKIP => skipped += 1,
                PLAN_DONE => {
                    total += f.size;
                    done += f.size;
                    files_done += 1;
                }
                at if at >= 0 && at as u64 <= f.size => {
                    total += f.size;
                    done += at as u64;
                    self.queue.push_back((i, at as u64));
                }
                _ => return Err(io::Error::from(io::ErrorKind::InvalidData).into()),
            }
        }
        self.host.remember(&self.t.peer_id, &self.t.view().peer_name);
        self.t.update(self.host, |v| {
            (v.skipped, v.bytes_total, v.bytes_done, v.files_done) = (skipped, total, done, files_done);
            v.state = State::Transferring;
            v.message.clear();
        });
        self.t.reset_speed();
        let mut buf_size = self.host.settings().buffer_kb as usize * 1024;
        buf_size = buf_size.clamp(64 * 1024, crate::protocol::MAX_DATA as usize);
        loop {
            if let Some((i, at)) = self.queue.pop_front() {
                self.file(i, at, &job.sources[i], buf_size).await?;
            } else if !self.waiting.is_empty() {
                self.event().await?;
            } else {
                break;
            }
        }
        self.link.send(Control::Finish).await?;
        while !self.finished {
            self.event().await?;
        }
        Ok(())
    }

    async fn answer(&mut self) -> Result<Vec<i64>, Fail> {
        loop {
            tokio::select! {
                f = self.link.rx.recv() => match f.unwrap_or(Err(io::ErrorKind::UnexpectedEof.into()))? {
                    Frame::Control(Control::Answer { accepted: true, plan, .. }) => return Ok(plan),
                    Frame::Control(Control::Answer { reason, .. }) => {
                        return Err(Fail::Rejected(match reason {
                            Some(r) => clean_reason(&r),
                            None => "El otro equipo ha rechazado el envío.".into(),
                        }))
                    }
                    Frame::Control(Control::Cancel) => return Err(Fail::Cancelled(BY_PEER.into())),
                    _ => return Err(io::Error::from(io::ErrorKind::InvalidData).into()),
                },
                c = self.cmds.recv() => self.command(c).await?,
            }
        }
    }

    async fn file(&mut self, i: usize, at: u64, path: &std::path::Path, buf_size: usize) -> Result<(), Fail> {
        let meta = &self.files[i];
        self.t.update(self.host, |v| (v.file, v.file_size, v.file_done) = (meta.path.clone(), meta.size, at));
        self.waiting.insert(i);
        self.push(Frame::Control(Control::FileStart { index: i, offset: at })).await?;
        let mut hash = Hasher::default();
        let opened = async {
            let mut f = File::open(path).await?;
            if at > 0 {
                hash.update_from(&mut f, at).await?;
                f.seek(io::SeekFrom::Start(at)).await?;
            }
            io::Result::Ok(f)
        };
        let mut file = match opened.await {
            Ok(f) => f,
            Err(e) => return self.abort(i, at, fm::explain(&e)).await,
        };
        let mut left = meta.size - at;
        while left > 0 {
            let mut buf = vec![0u8; buf_size.min(left as usize)];
            let n = match file.read(&mut buf).await {
                Ok(0) => return self.abort(i, meta.size - left, "ha cambiado mientras se enviaba".into()).await,
                Ok(n) => n,
                Err(e) => return self.abort(i, meta.size - left, fm::explain(&e)).await,
            };
            buf.truncate(n);
            hash.update(&buf);
            self.push(Frame::Data(buf)).await?;
            left -= n as u64;
            self.t.advance(self.host, n as u64);
        }
        self.push(Frame::Control(Control::FileEnd { index: i, sha256: hash.finish() })).await
    }

    async fn abort(&mut self, i: usize, sent: u64, why: String) -> Result<(), Fail> {
        self.waiting.remove(&i);
        let line = format!("{}: {why}", self.files[i].path);
        self.t.update(self.host, |v| {
            v.failed.push(line);
            v.bytes_done = v.bytes_done.saturating_sub(sent);
        });
        self.push(Frame::Control(Control::FileAbort { index: i, error: why })).await
    }

    /// Encola una trama atendiendo mientras tanto a la persona y al otro equipo.
    async fn push(&mut self, frame: Frame) -> Result<(), Fail> {
        let tx = self.link.tx.clone();
        let mut frame = Some(frame);
        while let Some(f) = frame.take() {
            if self.pause.on() {
                frame = Some(f);
                self.event().await?;
                continue;
            }
            tokio::select! {
                biased;
                got = self.link.rx.recv() => { frame = Some(f); self.received(got)? }
                c = self.cmds.recv() => { frame = Some(f); self.command(c).await? }
                slot = tx.reserve() => match slot {
                    Ok(slot) => slot.send(f),
                    Err(_) => return Err(io::Error::from(io::ErrorKind::BrokenPipe).into()),
                },
            }
        }
        Ok(())
    }

    async fn event(&mut self) -> Result<(), Fail> {
        tokio::select! {
            got = self.link.rx.recv() => self.received(got),
            c = self.cmds.recv() => self.command(c).await,
        }
    }

    fn received(&mut self, got: Option<io::Result<Frame>>) -> Result<(), Fail> {
        match got.unwrap_or(Err(io::ErrorKind::UnexpectedEof.into()))? {
            Frame::Control(Control::FileResult { index, ok, error }) => {
                if !self.waiting.remove(&index) {
                    return Err(io::Error::from(io::ErrorKind::InvalidData).into());
                }
                let f = &self.files[index];
                if ok {
                    self.t.update(self.host, |v| v.files_done += 1);
                    return Ok(());
                }
                self.attempts[index] += 1;
                let again = self.attempts[index] < FILE_ATTEMPTS;
                self.t.update(self.host, |v| {
                    v.bytes_done = v.bytes_done.saturating_sub(f.size);
                    if !again {
                        v.failed.push(format!("{}: {}", f.path, clean_reason(&error.unwrap_or_default())));
                    }
                });
                if again {
                    self.queue.push_back((index, 0));
                }
            }
            Frame::Control(Control::Pause) => {
                self.pause.there = true;
                self.pause.show(self.t, self.host);
            }
            Frame::Control(Control::Resume) => {
                self.pause.there = false;
                self.pause.show(self.t, self.host);
            }
            Frame::Control(Control::Cancel) => return Err(Fail::Cancelled(BY_PEER.into())),
            Frame::Control(Control::Finish) => self.finished = true,
            _ => return Err(io::Error::from(io::ErrorKind::InvalidData).into()),
        }
        Ok(())
    }

    async fn command(&mut self, c: Option<Cmd>) -> Result<(), Fail> {
        match c {
            Some(Cmd::Cancel) | None => {
                let _ = self.link.send(Control::Cancel).await;
                Err(Fail::Cancelled(BY_ME.into()))
            }
            Some(Cmd::Pause) if self.t.view().state == State::Transferring || self.pause.there => {
                self.pause.here = true;
                self.link.send(Control::Pause).await?;
                self.pause.show(self.t, self.host);
                Ok(())
            }
            Some(Cmd::Resume) if self.pause.here => {
                self.pause.here = false;
                self.link.send(Control::Resume).await?;
                self.pause.show(self.t, self.host);
                Ok(())
            }
            _ => Ok(()),
        }
    }
}

/// Texto del otro equipo que se va a mostrar aquí.
fn clean_reason(r: &str) -> String {
    r.chars().filter(|c| !c.is_control()).take(200).collect()
}

// ---------- Receptor ----------

#[derive(Clone, Copy, PartialEq)]
enum Slot {
    Pending,
    Done,
    Skipped,
    Failed,
}

struct Receiving {
    offer: Offer,
    root: PathBuf,
    tmp: PathBuf,
    policy: Duplicates,
    slots: Vec<Slot>,
}

pub async fn run_receive(t: Arc<Transfer>, host: Arc<dyn Host>, mut inbox: Inbox, mut link: Link, offer: Offer) {
    let root = t.view().folder;
    let asked = ask(&t, &*host, &mut inbox, &mut link, &offer, &root).await;
    let result = match asked {
        Err(e) => {
            if !matches!(e, Fail::Lost(_)) {
                link.close().await;
            }
            Err(e)
        }
        Ok((policy, skip)) => {
            host.remember(&t.peer_id, &t.view().peer_name);
            match fm::make_tmp(&root, &t.id) {
                Err(e) => {
                    let why = format!("No se puede guardar en la carpeta de destino: {}.", fm::explain(&e));
                    let reason = Some("El otro equipo no puede guardar en su carpeta de destino.".into());
                    let _ = link.send(Control::Answer { accepted: false, reason, plan: vec![] }).await;
                    link.close().await;
                    Err(Fail::Failed(why))
                }
                Ok(tmp) => {
                    let slots = (0..offer.files.len())
                        .map(|i| if skip.contains(&i) { Slot::Skipped } else { Slot::Pending })
                        .collect();
                    let mut r = Receiving { offer, root, tmp, policy, slots };
                    let out = r.run(&t, &*host, &mut inbox, link).await;
                    let tmp = r.tmp.clone();
                    let _ = tokio::task::spawn_blocking(move || fm::remove_tmp(&tmp)).await;
                    out
                }
            }
        }
    };
    t.end(&*host, result);
}

/// Comprueba lo que se puede saber de antemano y pregunta a la persona.
async fn ask(
    t: &Transfer,
    host: &dyn Host,
    inbox: &mut Inbox,
    link: &mut Link,
    offer: &Offer,
    root: &std::path::Path,
) -> Result<(Duplicates, HashSet<usize>), Fail> {
    let settings = host.settings();
    let total = t.view().bytes_total;
    let refusal = if settings.max_gb > 0 && total > settings.max_gb.saturating_mul(1 << 30) {
        Some(("Supera el tamaño máximo que permites recibir.", "Supera el tamaño máximo que admite el otro equipo."))
    } else if fm::free_space(root).is_some_and(|free| free < total.saturating_add(64 << 20)) {
        Some(("No hay espacio suficiente en tu disco.", "El otro equipo no tiene espacio suficiente."))
    } else {
        None
    };
    if let Some((here, there)) = refusal {
        link.send(Control::Answer { accepted: false, reason: Some(there.into()), plan: vec![] }).await?;
        return Err(Fail::Rejected(here.into()));
    }

    let (r, files) = (root.to_path_buf(), offer.files.clone());
    let clash = tokio::task::spawn_blocking(move || fm::conflicts(&r, &files)).await.unwrap_or_default();
    let must_ask = settings.confirm == Confirm::Always
        || !host.is_known(&t.peer_id)
        || (settings.duplicates == Duplicates::Ask && !clash.is_empty());
    let mut policy = settings.duplicates;
    if must_ask {
        t.update(host, |v| v.conflicts = if settings.duplicates == Duplicates::Ask { clash.len() } else { 0 });
        let limit = sleep(ANSWER_WAIT);
        tokio::pin!(limit);
        loop {
            tokio::select! {
                c = inbox.cmds.recv() => match c {
                    Some(Cmd::Decide { accept: true, policy: chosen }) => {
                        policy = chosen.unwrap_or(policy);
                        break;
                    }
                    Some(Cmd::Decide { accept: false, .. }) => {
                        link.send(Control::Answer { accepted: false, reason: None, plan: vec![] }).await?;
                        return Err(Fail::Rejected("Has rechazado este envío.".into()));
                    }
                    Some(Cmd::Cancel) | None => {
                        let _ = link.send(Control::Cancel).await;
                        return Err(Fail::Cancelled(BY_ME.into()));
                    }
                    _ => {}
                },
                f = link.rx.recv() => match f {
                    Some(Ok(Frame::Control(Control::Cancel))) => return Err(Fail::Cancelled(BY_PEER.into())),
                    Some(Ok(_)) => return Err(io::Error::from(io::ErrorKind::InvalidData).into()),
                    _ => return Err(Fail::Cancelled("El otro equipo se ha desconectado antes de tu respuesta.".into())),
                },
                _ = &mut limit => {
                    let reason = Some("Nadie ha respondido en el otro equipo.".into());
                    link.send(Control::Answer { accepted: false, reason, plan: vec![] }).await?;
                    return Err(Fail::Rejected("Ha caducado sin respuesta.".into()));
                }
            }
        }
    }
    if policy == Duplicates::Ask {
        policy = Duplicates::Rename; // lo seguro si aparece un duplicado después
    }
    let skip = if policy == Duplicates::Skip { clash.into_iter().collect() } else { HashSet::new() };
    Ok((policy, skip))
}

struct Current {
    index: usize,
    file: File,
    hash: Hasher,
    got: u64,
    error: Option<String>,
}

impl Receiving {
    fn part(&self, i: usize) -> PathBuf {
        self.tmp.join(format!("{i}.part"))
    }

    async fn run(&mut self, t: &Transfer, host: &dyn Host, inbox: &mut Inbox, mut link: Link) -> Result<(), Fail> {
        loop {
            let mut cur = None;
            let r = self.link(t, host, inbox, &mut link, &mut cur).await;
            // Lo ya recibido debe quedar en disco: de su longitud depende reanudar.
            if let Some(mut c) = cur.take() {
                let _ = c.file.flush().await;
            }
            let (next, offer) = match r {
                Ok(()) => {
                    for d in &self.offer.dirs {
                        if let Err(e) = fm::ensure_dirs(&self.root, d) {
                            t.update(host, |v| v.failed.push(format!("{d}: {e}")));
                        }
                    }
                    link.close().await;
                    return Ok(());
                }
                Err(Fail::Switch(next)) => *next,
                Err(Fail::Lost(m)) => {
                    t.reset_speed();
                    t.update(host, |v| {
                        v.state = State::Reconnecting;
                        v.message = "Se ha cortado la conexión. Esperando al otro equipo…".into();
                    });
                    tokio::select! {
                        n = timeout(KEEP_PARTIAL, inbox.attach.recv()) => match n {
                            Ok(Some(n)) => n,
                            _ => return Err(Fail::Lost(m)),
                        },
                        _ = cancelled(&mut inbox.cmds) => return Err(Fail::Cancelled(BY_ME.into())),
                    }
                }
                Err(e) => {
                    link.close().await;
                    return Err(e);
                }
            };
            // Solo continúa sin preguntar si es exactamente lo que se aceptó.
            if offer.files != self.offer.files || offer.dirs != self.offer.dirs {
                let reason = Some("El contenido ha cambiado. Vuelve a enviarlo.".into());
                let _ = next.send(Control::Answer { accepted: false, reason, plan: vec![] }).await;
                next.close().await;
                return Err(Fail::Failed("El otro equipo ha cambiado el contenido.".into()));
            }
            link = next;
        }
    }

    async fn link(
        &mut self,
        t: &Transfer,
        host: &dyn Host,
        inbox: &mut Inbox,
        link: &mut Link,
        cur: &mut Option<Current>,
    ) -> Result<(), Fail> {
        let mut plan = Vec::with_capacity(self.slots.len());
        let (mut total, mut done, mut files_done, mut skipped) = (0u64, 0u64, 0, 0);
        for i in 0..self.slots.len() {
            let size = self.offer.files[i].size;
            if self.slots[i] == Slot::Skipped {
                skipped += 1;
                plan.push(PLAN_SKIP);
                continue;
            }
            total += size;
            if self.slots[i] == Slot::Done {
                done += size;
                files_done += 1;
                plan.push(PLAN_DONE);
                continue;
            }
            self.slots[i] = Slot::Pending;
            let have = std::fs::metadata(self.part(i)).map_or(0, |m| m.len()).min(size);
            done += have;
            plan.push(have as i64);
        }
        link.send(Control::Answer { accepted: true, reason: None, plan: plan.clone() }).await?;
        t.reset_speed();
        t.update(host, |v| {
            (v.skipped, v.bytes_total, v.bytes_done, v.files_done) = (skipped, total, done, files_done);
            v.state = State::Transferring;
            v.message.clear();
            v.failed.clear();
        });
        let mut pause = Pause::default();
        loop {
            let frame = tokio::select! {
                biased;
                c = inbox.cmds.recv() => {
                    match c {
                        Some(Cmd::Cancel) | None => {
                            let _ = link.send(Control::Cancel).await;
                            return Err(Fail::Cancelled(BY_ME.into()));
                        }
                        Some(Cmd::Pause) if !pause.here => {
                            pause.here = true;
                            link.send(Control::Pause).await?;
                            pause.show(t, host);
                        }
                        Some(Cmd::Resume) if pause.here => {
                            pause.here = false;
                            link.send(Control::Resume).await?;
                            pause.show(t, host);
                        }
                        _ => {}
                    }
                    continue;
                }
                n = inbox.attach.recv() => match n {
                    Some(n) => return Err(Fail::Switch(Box::new(n))),
                    None => return Err(Fail::Lost("Se ha cortado la conexión.".into())),
                },
                f = link.rx.recv() => f.unwrap_or(Err(io::ErrorKind::UnexpectedEof.into()))?,
            };
            let invalid = || Fail::from(io::Error::from(io::ErrorKind::InvalidData));
            match frame {
                Frame::Control(Control::FileStart { index, offset }) => {
                    if cur.is_some() || self.slots.get(index) != Some(&Slot::Pending) || (offset != 0 && offset as i64 != plan[index]) {
                        return Err(invalid());
                    }
                    let meta = &self.offer.files[index];
                    t.update(host, |v| (v.file, v.file_size, v.file_done) = (meta.path.clone(), meta.size, offset));
                    *cur = Some(self.open(index, offset).await.map_err(|e| {
                        Fail::Failed(format!("No se puede escribir en la carpeta de destino: {}.", fm::explain(&e)))
                    })?);
                }
                Frame::Data(data) => {
                    let c = cur.as_mut().ok_or_else(invalid)?;
                    c.got += data.len() as u64;
                    if c.got > self.offer.files[c.index].size {
                        return Err(invalid());
                    }
                    if c.error.is_none() {
                        c.hash.update(&data);
                        if let Err(e) = c.file.write_all(&data).await {
                            c.error = Some(fm::explain(&e));
                        }
                    }
                    t.advance(host, data.len() as u64);
                }
                Frame::Control(Control::FileEnd { index, sha256 }) => {
                    let c = cur.take().filter(|c| c.index == index).ok_or_else(invalid)?;
                    let size = self.offer.files[index].size;
                    let error = self.finish(c, &sha256).await.err();
                    self.slots[index] = if error.is_none() { Slot::Done } else { Slot::Pending };
                    t.update(host, |v| match &error {
                        None => v.files_done += 1,
                        Some(_) => v.bytes_done = v.bytes_done.saturating_sub(size),
                    });
                    link.send(Control::FileResult { index, ok: error.is_none(), error }).await?;
                }
                Frame::Control(Control::FileAbort { index, error }) => {
                    let c = cur.take().filter(|c| c.index == index).ok_or_else(invalid)?;
                    let got = c.got;
                    drop(c);
                    let _ = tokio::fs::remove_file(self.part(index)).await;
                    self.slots[index] = Slot::Failed;
                    let line = format!("{}: {}", self.offer.files[index].path, clean_reason(&error));
                    t.update(host, |v| {
                        v.failed.push(line);
                        v.bytes_done = v.bytes_done.saturating_sub(got);
                    });
                }
                Frame::Control(Control::Pause) => {
                    pause.there = true;
                    pause.show(t, host);
                }
                Frame::Control(Control::Resume) => {
                    pause.there = false;
                    pause.show(t, host);
                }
                Frame::Control(Control::Cancel) => return Err(Fail::Cancelled(BY_PEER.into())),
                Frame::Control(Control::Finish) => {
                    if cur.is_some() {
                        return Err(invalid());
                    }
                    let missing: Vec<_> = (0..self.slots.len()).filter(|i| self.slots[*i] == Slot::Pending).collect();
                    t.update(host, |v| {
                        for i in missing {
                            v.failed.push(format!("{}: no se ha podido guardar", self.offer.files[i].path));
                        }
                    });
                    link.send(Control::Finish).await?;
                    return Ok(());
                }
                _ => return Err(invalid()),
            }
        }
    }

    async fn open(&self, index: usize, offset: u64) -> io::Result<Current> {
        let mut file = tokio::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(offset == 0)
            .open(self.part(index))
            .await?;
        let mut hash = Hasher::default();
        if offset > 0 {
            hash.update_from(&mut file, offset).await?;
            file.set_len(offset).await?;
            file.seek(io::SeekFrom::Start(offset)).await?;
        }
        Ok(Current { index, file, hash, got: offset, error: None })
    }

    /// Solo un archivo completo y con el SHA-256 correcto llega a su sitio.
    async fn finish(&self, mut c: Current, sha256: &str) -> Result<(), String> {
        let meta = self.offer.files[c.index].clone();
        let tmp = self.part(c.index);
        let checked = match c.error.take() {
            Some(e) => Err(e),
            None => match c.file.flush().await {
                Err(e) => Err(fm::explain(&e)),
                Ok(()) if c.got != meta.size || c.hash.finish() != sha256 => {
                    Err("ha llegado dañado (SHA-256 no coincide)".into())
                }
                Ok(()) => Ok(()),
            },
        };
        drop(c.file.into_std().await);
        let (root, policy) = (self.root.clone(), self.policy);
        tokio::task::spawn_blocking(move || {
            let r = checked.and_then(|()| fm::place(&tmp, &root, &meta, policy));
            if r.is_err() {
                let _ = std::fs::remove_file(&tmp);
            }
            r
        })
        .await
        .unwrap_or_else(|_| Err("error interno".into()))
    }
}
