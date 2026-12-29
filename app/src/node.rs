//! Une todo y controla el ciclo de vida. Mientras está parado no hay ningún
//! socket, tarea ni anuncio.

use crate::{
    connection_manager::{self as cm, DialError, Link},
    device_discovery::{Announce, Discovery, Peer},
    device_identity::{user_name, Identity},
    file_manager as fm,
    network_monitor::{self, NetworkMonitor},
    protocol::{Control, Frame, VERSION},
    security,
    settings::{HistoryEntry, Settings, Store},
    transfer_engine::{run_receive, run_send, BoxFuture, Cmd, Host, State, Transfer, View},
};
use serde::Serialize;
use std::{
    collections::HashMap,
    io,
    net::Ipv4Addr,
    path::PathBuf,
    sync::{Arc, Mutex, Weak},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::{mpsc, Semaphore},
    task::JoinSet,
    time::timeout,
};
use tokio_rustls::TlsAcceptor;

pub const PORT: u16 = 47654;
const MAX_SENDS: usize = 3;
/// Conexiones a medio negociar y solicitudes sin responder a la vez.
const MAX_HANDSHAKES: usize = 16;
const MAX_ASKING: usize = 5;

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", content = "data", rename_all = "lowercase")]
pub enum Event {
    Peers(Vec<Peer>),
    Transfer(Box<View>),
    /// `sharing`: visible y disponible. `network`: hay red local.
    Status { sharing: bool, network: bool },
}

pub struct Config {
    pub data_dir: PathBuf,
    pub default_download: PathBuf,
    pub port: u16,
    /// Solo este equipo: para pruebas y capturas, sin tocar la red.
    pub loopback: bool,
}

struct Running {
    discovery: Discovery,
    tasks: JoinSet<()>,
    _monitor: Option<NetworkMonitor>,
}

pub struct Node {
    weak: Weak<Node>,
    cfg: Config,
    identity: Identity,
    store: Store,
    settings: Mutex<Settings>,
    known: Mutex<HashMap<String, String>>,
    events: mpsc::UnboundedSender<Event>,
    running: tokio::sync::Mutex<Option<Running>>,
    /// Copia barata para consultas síncronas de direcciones.
    addresses: Mutex<Option<AddressBook>>,
    transfers: Mutex<HashMap<String, Arc<Transfer>>>,
    transfer_tasks: Mutex<JoinSet<()>>,
    slots: Arc<Semaphore>,
}

type AddressBook = Box<dyn Fn(&str) -> Vec<std::net::SocketAddr> + Send>;

impl Node {
    pub fn new(cfg: Config, events: mpsc::UnboundedSender<Event>) -> io::Result<Arc<Self>> {
        let store = Store::new(cfg.data_dir.clone())?;
        let identity = Identity::load_or_create(&cfg.data_dir)?;
        let settings = store.settings().cleaned(&cfg.default_download);
        fm::clean_leftovers(&settings.download_dir);
        Ok(Arc::new_cyclic(|weak| Self {
            weak: weak.clone(),
            identity,
            settings: Mutex::new(settings),
            known: Mutex::new(store.known()),
            store,
            events,
            running: Default::default(),
            addresses: Default::default(),
            transfers: Default::default(),
            transfer_tasks: Default::default(),
            slots: Arc::new(Semaphore::new(MAX_SENDS)),
            cfg,
        }))
    }

    fn arc(&self) -> Arc<Self> {
        self.weak.upgrade().expect("se llama desde un Arc vivo")
    }

    pub fn id(&self) -> &str {
        &self.identity.id
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    // ---------- Ciclo de vida ----------

    pub async fn start(&self) -> io::Result<()> {
        let mut running = self.running.lock().await;
        if running.is_some() {
            return Ok(());
        }
        let ip = if self.cfg.loopback { Ipv4Addr::LOCALHOST } else { Ipv4Addr::UNSPECIFIED };
        let listener = match TcpListener::bind((ip, self.cfg.port)).await {
            Ok(l) => l,
            Err(_) => TcpListener::bind((ip, 0)).await?,
        };
        let port = listener.local_addr()?.port();
        let acceptor = TlsAcceptor::from(security::server_config(&self.identity).map_err(io::Error::other)?);
        let (changed_tx, mut changed) = mpsc::unbounded_channel();
        let announce = Announce {
            id: self.identity.id.clone(),
            name: self.settings().device_name,
            user: user_name(),
            port,
            udp_port: self.cfg.port,
            loopback: self.cfg.loopback,
        };
        let discovery = Discovery::start(announce, changed_tx).await?;
        *self.addresses.lock().unwrap() = Some(discovery.address_book());

        let mut tasks = JoinSet::new();
        tasks.spawn(accept_loop(self.arc(), listener, acceptor));
        let (net_tx, mut net) = mpsc::unbounded_channel();
        let me = self.arc();
        tasks.spawn(async move {
            loop {
                tokio::select! {
                    Some(()) = changed.recv() => me.emit_peers().await,
                    Some(()) = net.recv() => {
                        // Al cambiar de Wi-Fi llegan varios avisos seguidos: uno basta.
                        tokio::time::sleep(Duration::from_millis(1500)).await;
                        while net.try_recv().is_ok() {}
                        if let Some(r) = me.running.lock().await.as_ref() {
                            r.discovery.refresh();
                        }
                        me.emit_status(true);
                    }
                    else => break,
                }
            }
        });
        let monitor = if self.cfg.loopback { None } else { NetworkMonitor::start(net_tx) };
        *running = Some(Running { discovery, tasks, _monitor: monitor });
        drop(running);
        self.emit_status(true);
        Ok(())
    }

    /// Cancela lo que esté en marcha, se despide y cierra todos los sockets.
    pub async fn stop(&self) {
        let Some(mut r) = self.running.lock().await.take() else { return };
        *self.addresses.lock().unwrap() = None;
        r.tasks.shutdown().await;
        for t in self.transfers.lock().unwrap().values() {
            t.command(Cmd::Cancel);
        }
        let mut transfers = std::mem::take(&mut *self.transfer_tasks.lock().unwrap());
        let _ = timeout(Duration::from_secs(4), async { while transfers.join_next().await.is_some() {} }).await;
        transfers.shutdown().await;
        r.discovery.stop().await;
        fm::clean_leftovers(&self.settings().download_dir);
        let _ = self.events.send(Event::Peers(vec![]));
        self.emit_status(false);
    }

    pub async fn sharing(&self) -> bool {
        self.running.lock().await.is_some()
    }

    pub async fn peers(&self) -> Vec<Peer> {
        self.running.lock().await.as_ref().map(|r| r.discovery.peers()).unwrap_or_default()
    }

    /// Dirección UDP donde se escuchan los saludos.
    pub async fn udp_addr(&self) -> Option<std::net::SocketAddr> {
        self.running.lock().await.as_ref().and_then(|r| r.discovery.udp_addr())
    }

    async fn emit_peers(&self) {
        let peers = self.peers().await;
        let _ = self.events.send(Event::Peers(peers));
    }

    fn emit_status(&self, sharing: bool) {
        let network = self.cfg.loopback || network_monitor::connected();
        let _ = self.events.send(Event::Status { sharing, network });
    }

    pub fn network(&self) -> bool {
        self.cfg.loopback || network_monitor::connected()
    }

    // ---------- Ajustes ----------

    pub fn settings(&self) -> Settings {
        self.settings.lock().unwrap().clone()
    }

    pub async fn set_settings(&self, new: Settings) -> io::Result<Settings> {
        let new = new.cleaned(&self.cfg.default_download);
        let renamed = {
            let mut s = self.settings.lock().unwrap();
            let renamed = s.device_name != new.device_name;
            *s = new.clone();
            renamed
        };
        self.store.save_settings(&new)?;
        // El nombre va en el anuncio: hay que volver a anunciarse. Con algo en
        // marcha se deja para la próxima vez, para no cortar la transferencia.
        if renamed && self.sharing().await && !self.busy() {
            self.stop().await;
            self.start().await?;
        }
        Ok(new)
    }

    // ---------- Transferencias ----------

    pub fn busy(&self) -> bool {
        self.transfers.lock().unwrap().values().any(|t| !t.view().state.ended())
    }

    pub fn views(&self) -> Vec<View> {
        self.transfers.lock().unwrap().values().map(|t| t.view()).collect()
    }

    pub fn view(&self, id: &str) -> Option<View> {
        self.transfers.lock().unwrap().get(id).map(|t| t.view())
    }

    pub async fn send(&self, peer_id: &str, paths: Vec<PathBuf>) -> Result<String, String> {
        let peer = self
            .peers()
            .await
            .into_iter()
            .find(|p| p.id == peer_id)
            .ok_or("Ese equipo ya no está disponible.")?;
        let manifest = tokio::task::spawn_blocking(move || fm::build_manifest(&paths))
            .await
            .map_err(|_| "No se han podido leer los archivos.".to_string())??;
        let (t, inbox) = Transfer::sending(&peer.id, &peer.name, self.is_known(&peer.id), manifest);
        let id = t.id.clone();
        self.transfers.lock().unwrap().insert(id.clone(), t.clone());
        self.emit(&t.view());
        self.transfer_tasks.lock().unwrap().spawn(run_send(t, self.arc(), inbox));
        Ok(id)
    }

    pub fn command(&self, id: &str, cmd: Cmd) {
        let Some(t) = self.transfers.lock().unwrap().get(id).cloned() else { return };
        if matches!(cmd, Cmd::Retry) {
            if let Some(inbox) = t.rearm(self) {
                self.transfer_tasks.lock().unwrap().spawn(run_send(t, self.arc(), inbox));
            }
        } else {
            t.command(cmd);
        }
    }

    pub fn forget_ended(&self) {
        self.transfers.lock().unwrap().retain(|_, t| !t.view().state.ended());
    }

    async fn incoming(self: Arc<Self>, tcp: TcpStream, acceptor: TlsAcceptor) {
        let Ok(mut link) = cm::accept(acceptor, tcp).await else { return };
        let Ok(Some(Ok(Frame::Control(Control::Offer(offer))))) =
            timeout(Duration::from_secs(20), link.rx.recv()).await
        else {
            return;
        };
        let refuse = |link: Link, why: String| async move {
            let _ = link.send(Control::Answer { accepted: false, reason: Some(why), plan: vec![] }).await;
            link.close().await;
        };
        if offer.v != VERSION {
            return refuse(link, "Los dos equipos necesitan la misma versión de NexoDrop.".into()).await;
        }
        let total = match fm::check_offer(&offer) {
            Ok(t) => t,
            Err(e) => return refuse(link, format!("El otro equipo no admite este envío: {e}.")).await,
        };
        let old = self.transfers.lock().unwrap().get(&offer.transfer_id).cloned();
        let (link, offer) = match old {
            // Nadie puede ocupar ni continuar la transferencia de otro equipo.
            Some(t) if t.peer_id != link.peer_id || t.is_sending() => return,
            Some(t) => match t.attach(link, offer).await {
                Ok(()) => return,
                Err(back) => back,
            },
            None => (link, offer),
        };
        let known = self.is_known(&link.peer_id);
        let (t, inbox) = Transfer::receiving(&link, &offer, total, known, self.settings().download_dir);
        let full = {
            let mut all = self.transfers.lock().unwrap();
            let asking = all.values().filter(|t| !t.is_sending() && t.view().state == State::Asking).count();
            if asking < MAX_ASKING {
                all.insert(t.id.clone(), t.clone());
            }
            asking >= MAX_ASKING
        };
        if full {
            return refuse(link, "El otro equipo tiene demasiadas solicitudes pendientes.".into()).await;
        }
        self.emit(&t.view());
        let me: Arc<Node> = self.clone();
        self.transfer_tasks.lock().unwrap().spawn(run_receive(t, me, inbox, link, offer));
    }
}

async fn accept_loop(node: Arc<Node>, listener: TcpListener, acceptor: TlsAcceptor) {
    let gate = Arc::new(Semaphore::new(MAX_HANDSHAKES));
    let mut pending = JoinSet::new();
    loop {
        let Ok((tcp, from)) = listener.accept().await else {
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        };
        while pending.try_join_next().is_some() {}
        let Ok(permit) = gate.clone().try_acquire_owned() else { continue };
        if security::is_local(from.ip()) {
            let (node, acceptor) = (node.clone(), acceptor.clone());
            pending.spawn(async move {
                node.incoming(tcp, acceptor).await;
                drop(permit);
            });
        }
    }
}

impl Host for Node {
    fn emit(&self, view: &View) {
        if view.state.ended() {
            let extra = view.items_total.saturating_sub(1);
            let first = view.items.first().cloned().unwrap_or_default();
            let _ = self.store.add_history(HistoryEntry {
                when: SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64),
                sent: view.sending,
                peer: view.peer_name.clone(),
                title: if extra > 0 { format!("{first} y {extra} más") } else { first },
                files: view.files_done,
                bytes: view.bytes_done,
                state: format!("{:?}", view.state).to_lowercase(),
            });
        }
        let _ = self.events.send(Event::Transfer(Box::new(view.clone())));
    }

    fn settings(&self) -> Settings {
        Node::settings(self)
    }

    fn dial<'a>(&'a self, peer_id: &'a str) -> BoxFuture<'a, Result<Link, DialError>> {
        let addrs = self.addresses.lock().unwrap().as_ref().map(|f| f(peer_id)).unwrap_or_default();
        Box::pin(cm::dial(&self.identity, peer_id, addrs))
    }

    fn is_known(&self, peer_id: &str) -> bool {
        self.known.lock().unwrap().contains_key(peer_id)
    }

    fn remember(&self, peer_id: &str, name: &str) {
        let mut known = self.known.lock().unwrap();
        if known.insert(peer_id.into(), name.into()).as_deref() != Some(name) {
            let _ = self.store.save_known(&known);
        }
    }

    fn me(&self) -> (String, String) {
        (self.settings().device_name, user_name())
    }

    fn slots(&self) -> Arc<Semaphore> {
        self.slots.clone()
    }
}
