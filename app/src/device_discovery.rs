//! Descubrimiento: mDNS/DNS-SD como vía principal y un saludo UDP por difusión
//! como complemento. Nunca se recorre la red: solo se pregunta por los equipos
//! que ya se han anunciado.

use crate::{device_identity::clean_name, security::is_local};
use mdns_sd::{IfKind, ServiceDaemon, ServiceEvent, ServiceInfo};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, HashMap},
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{net::UdpSocket, sync::mpsc, task::JoinSet};

const SERVICE: &str = "_nexodrop._tcp.local.";
const CHECK_EVERY: Duration = Duration::from_secs(10);
const MAX_MISSES: u32 = 3;
/// Tope de equipos en la lista, para que nadie la llene con anuncios falsos.
const MAX_PEERS: usize = 64;

#[derive(Clone, Debug, Serialize)]
pub struct Peer {
    pub id: String,
    pub name: String,
    pub user: String,
}

struct Entry {
    peer: Peer,
    addrs: BTreeSet<IpAddr>,
    port: u16,
    udp: u16,
    misses: u32,
    mdns: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Packet {
    app: String,
    t: String,
    id: String,
    name: String,
    user: String,
    port: u16,
}

pub struct Announce {
    pub id: String,
    pub name: String,
    pub user: String,
    pub port: u16,
    pub udp_port: u16,
    pub loopback: bool,
}

struct Shared {
    me: Announce,
    peers: Mutex<HashMap<String, Entry>>,
    changed: mpsc::UnboundedSender<()>,
}

pub struct Discovery {
    shared: Arc<Shared>,
    socket: Arc<UdpSocket>,
    mdns: Option<(ServiceDaemon, String)>,
    tasks: Mutex<JoinSet<()>>,
}

fn valid_id(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

impl Shared {
    fn packet(&self, t: &str) -> Vec<u8> {
        serde_json::to_vec(&Packet {
            app: "nexodrop1".into(),
            t: t.into(),
            id: self.me.id.clone(),
            name: self.me.name.clone(),
            user: self.me.user.clone(),
            port: self.me.port,
        })
        .unwrap_or_default()
    }

    #[allow(clippy::too_many_arguments)]
    fn seen(&self, id: &str, name: &str, user: &str, addrs: Vec<IpAddr>, port: u16, udp: u16, mdns: Option<String>) {
        let addrs: Vec<_> = addrs.into_iter().filter(|a| a.is_ipv4() && is_local(*a)).collect();
        if id == self.me.id || !valid_id(id) || port == 0 || addrs.is_empty() {
            return;
        }
        let peer = Peer { id: id.into(), name: clean_name(name, "Equipo sin nombre"), user: clean_name(user, "") };
        let mut peers = self.peers.lock().unwrap();
        if !peers.contains_key(id) && peers.len() >= MAX_PEERS {
            return;
        }
        let news = !peers.get(id).is_some_and(|e| e.peer.name == peer.name && e.peer.user == peer.user);
        let e = peers.entry(id.into()).or_insert(Entry {
            peer: peer.clone(),
            addrs: BTreeSet::new(),
            port,
            udp,
            misses: 0,
            mdns: None,
        });
        // mDNS da la lista completa de direcciones; UDP confirma una que funciona.
        if mdns.is_some() {
            e.addrs = addrs.into_iter().collect();
            e.mdns = mdns;
        } else {
            e.addrs.extend(addrs);
        }
        (e.peer, e.port, e.udp, e.misses) = (peer, port, udp, 0);
        drop(peers);
        if news {
            let _ = self.changed.send(());
        }
    }

    fn remove(&self, gone: impl Fn(&Entry) -> bool) {
        let mut peers = self.peers.lock().unwrap();
        let before = peers.len();
        peers.retain(|_, e| !gone(e));
        if peers.len() != before {
            let _ = self.changed.send(());
        }
    }
}

impl Discovery {
    pub async fn start(me: Announce, changed: mpsc::UnboundedSender<()>) -> std::io::Result<Self> {
        let ip = if me.loopback { Ipv4Addr::LOCALHOST } else { Ipv4Addr::UNSPECIFIED };
        let socket = match UdpSocket::bind((ip, me.udp_port)).await {
            Ok(s) => s,
            Err(_) => UdpSocket::bind((ip, 0)).await?,
        };
        socket.set_broadcast(true)?;
        let socket = Arc::new(socket);
        // Si mDNS no arranca (otro programa lo bloquea), queda la vía UDP.
        let mdns = if me.loopback { None } else { start_mdns(&me, socket.local_addr()?.port()).ok() };
        let shared = Arc::new(Shared { me, peers: Mutex::default(), changed });

        let mut tasks = JoinSet::new();
        tasks.spawn(listen(shared.clone(), socket.clone()));
        tasks.spawn(check(shared.clone(), socket.clone(), mdns.as_ref().map(|m| m.0.clone())));
        if let Some((daemon, _)) = &mdns {
            if let Ok(events) = daemon.browse(SERVICE) {
                let shared = shared.clone();
                tasks.spawn(async move {
                    while let Ok(event) = events.recv_async().await {
                        match event {
                            ServiceEvent::ServiceResolved(s) => {
                                let txt = |k| s.get_property_val_str(k).unwrap_or("").to_string();
                                shared.seen(
                                    &txt("id"),
                                    &txt("name"),
                                    &txt("user"),
                                    s.get_addresses_v4().into_iter().map(IpAddr::V4).collect(),
                                    s.get_port(),
                                    txt("udp").parse().unwrap_or(0),
                                    Some(s.get_fullname().to_string()),
                                );
                            }
                            ServiceEvent::ServiceRemoved(_, name) => {
                                shared.remove(|e| e.mdns.as_deref() == Some(name.as_str()));
                            }
                            _ => {}
                        }
                    }
                });
            }
        }
        let me = Self { shared, socket, mdns, tasks: Mutex::new(tasks) };
        me.refresh();
        Ok(me)
    }

    pub fn peers(&self) -> Vec<Peer> {
        let mut all: Vec<_> = self.shared.peers.lock().unwrap().values().map(|e| e.peer.clone()).collect();
        all.sort_by_key(|p| (p.name.to_lowercase(), p.id.clone()));
        all
    }

    pub fn udp_addr(&self) -> Option<SocketAddr> {
        self.socket.local_addr().ok()
    }

    /// Consulta de direcciones independiente: sirve aunque cambie la IP.
    pub fn address_book(&self) -> Box<dyn Fn(&str) -> Vec<SocketAddr> + Send> {
        let shared = self.shared.clone();
        Box::new(move |id| {
            let peers = shared.peers.lock().unwrap();
            peers.get(id).map(|e| e.addrs.iter().map(|a| SocketAddr::new(*a, e.port)).collect()).unwrap_or_default()
        })
    }

    /// Saluda a la red: al abrir y cuando cambia la conexión.
    pub fn refresh(&self) {
        let (shared, socket) = (self.shared.clone(), self.socket.clone());
        self.tasks.lock().unwrap().spawn(async move {
            for wait in [0, 1, 3] {
                tokio::time::sleep(Duration::from_secs(wait)).await;
                shout(&shared, &socket, "hello").await;
            }
        });
    }

    /// Se despide, retira el anuncio mDNS y cierra los sockets.
    pub async fn stop(self) {
        shout(&self.shared, &self.socket, "bye").await;
        for (addr, _) in known_udp(&self.shared) {
            let _ = self.socket.send_to(&self.shared.packet("bye"), addr).await;
        }
        let mut tasks = std::mem::take(&mut *self.tasks.lock().unwrap());
        tasks.shutdown().await;
        if let Some((daemon, name)) = &self.mdns {
            let limit = Duration::from_millis(800);
            if let Ok(done) = daemon.unregister(name) {
                let _ = tokio::time::timeout(limit, done.recv_async()).await;
            }
            if let Ok(done) = daemon.shutdown() {
                let _ = tokio::time::timeout(limit, done.recv_async()).await;
            }
        }
    }
}

fn start_mdns(me: &Announce, udp: u16) -> Result<(ServiceDaemon, String), mdns_sd::Error> {
    let daemon = ServiceDaemon::new()?;
    daemon.disable_interface(vec![IfKind::IPv6, IfKind::LoopbackV4, IfKind::LoopbackV6])?;
    let udp = udp.to_string();
    let props = [("v", "1"), ("id", &me.id), ("name", &me.name), ("user", &me.user), ("udp", &udp)];
    let short = &me.id[..16];
    let info = ServiceInfo::new(SERVICE, short, &format!("nexodrop-{short}.local."), "", me.port, &props[..])?
        .enable_addr_auto();
    let name = info.get_fullname().to_string();
    daemon.register(info)?;
    Ok((daemon, name))
}

async fn shout(shared: &Shared, socket: &UdpSocket, t: &str) {
    let packet = shared.packet(t);
    let targets: Vec<Ipv4Addr> = if shared.me.loopback {
        vec![Ipv4Addr::LOCALHOST]
    } else {
        if_addrs::get_if_addrs()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|i| match i.addr {
                if_addrs::IfAddr::V4(a) if !a.ip.is_loopback() => a.broadcast,
                _ => None,
            })
            .collect()
    };
    for ip in targets {
        let _ = socket.send_to(&packet, (ip, shared.me.udp_port)).await;
    }
}

async fn listen(shared: Arc<Shared>, socket: Arc<UdpSocket>) {
    let mut buf = [0u8; 1500];
    loop {
        // En Windows un envío a un puerto cerrado aparece aquí como error: se ignora.
        let Ok((n, from)) = socket.recv_from(&mut buf).await else {
            tokio::time::sleep(Duration::from_millis(50)).await;
            continue;
        };
        let Ok(p) = serde_json::from_slice::<Packet>(&buf[..n]) else { continue };
        if p.app != "nexodrop1" || p.id == shared.me.id || !is_local(from.ip()) {
            continue;
        }
        if p.t == "bye" {
            shared.remove(|e| e.peer.id == p.id && e.addrs.contains(&from.ip()));
            continue;
        }
        shared.seen(&p.id, &p.name, &p.user, vec![from.ip()], p.port, from.port(), None);
        if p.t != "here" {
            let _ = socket.send_to(&shared.packet("here"), from).await;
        }
    }
}

fn known_udp(shared: &Shared) -> Vec<(SocketAddr, String)> {
    let peers = shared.peers.lock().unwrap();
    peers
        .values()
        .filter(|e| e.udp != 0)
        .flat_map(|e| e.addrs.iter().map(|a| (SocketAddr::new(*a, e.udp), e.peer.id.clone())))
        .collect()
}

/// Pregunta a los equipos visibles si siguen ahí y retira los que no.
async fn check(shared: Arc<Shared>, socket: Arc<UdpSocket>, mdns: Option<ServiceDaemon>) {
    loop {
        tokio::time::sleep(CHECK_EVERY).await;
        for (addr, _) in known_udp(&shared) {
            let _ = socket.send_to(&shared.packet("ping"), addr).await;
        }
        let mut doubtful = Vec::new();
        for e in shared.peers.lock().unwrap().values_mut() {
            e.misses += 1;
            if e.misses == MAX_MISSES {
                doubtful.extend(e.mdns.clone());
            }
        }
        // Si solo falla UDP, mDNS tiene la última palabra y avisa con ServiceRemoved.
        if let Some(d) = &mdns {
            for name in doubtful {
                let _ = d.verify(name, Duration::from_secs(4));
            }
        }
        shared.remove(|e| e.misses >= MAX_MISSES && e.mdns.is_none());
    }
}
