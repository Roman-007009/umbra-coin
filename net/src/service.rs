//!

use std::{io, net::SocketAddr, sync::{Arc, Mutex}, time::Duration};

use futures::{AsyncReadExt, AsyncWriteExt, StreamExt};
use libp2p::{
    core::{
        multiaddr::Protocol,
        transport::Transport as _,
        upgrade::Version,
        ConnectedPoint, Multiaddr, PeerId,
    },
    identity,
    identify,
    noise,
    ping,
    request_response::{self, Codec, ProtocolSupport},
    swarm::{
        self,
        dial_opts::DialOpts,
        NetworkBehaviour, Swarm, SwarmEvent,
    },
    tcp, yamux,
};
use storage::Db;
use tokio::sync::mpsc;

use consensus::{mempool::Mempool, tx::Transaction, validate::validate_tx};

use crate::{
    protocol::{Message, MAX_MSG_BYTES},
    Error,
};

pub const PROTOCOL: &str = "/obsidian/msg/1.0.0";

const REQ_TIMEOUT: Duration = Duration::from_secs(10);

const MAX_SYNC_BATCH: u64 = 500;

// Как часто запрашиваем у всех подключённых пиров актуальную высоту цепи.
// Нужно обеим сторонам соединения: GetInfo отправляется только инициатору
// dial-соединения, а высота головы меняется независимо от того, кто позвонил.
const INFO_REFRESH: Duration = Duration::from_secs(30);

// ---------------------------------------------------------------------------
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub struct MsgCodec;

impl MsgCodec {
    fn to_io_err(e: impl std::error::Error + Send + Sync + 'static) -> io::Error {
        io::Error::new(io::ErrorKind::InvalidData, e)
    }
}

impl Codec for MsgCodec {
    type Protocol = String;
    type Request = Message;
    type Response = Message;

    fn read_request<T>(
        &mut self,
        _protocol: &Self::Protocol,
        io: &mut T,
    ) -> impl std::future::Future<Output = io::Result<Self::Request>> + Send
    where
        T: futures::io::AsyncRead + Unpin + Send,
    {
        async move {
            let payload = read_framed(io).await?;
            Message::decode(&payload).map_err(MsgCodec::to_io_err)
        }
    }

    fn read_response<T>(
        &mut self,
        _protocol: &Self::Protocol,
        io: &mut T,
    ) -> impl std::future::Future<Output = io::Result<Self::Response>> + Send
    where
        T: futures::io::AsyncRead + Unpin + Send,
    {
        async move {
            let payload = read_framed(io).await?;
            Message::decode(&payload).map_err(MsgCodec::to_io_err)
        }
    }

    fn write_request<T>(
        &mut self,
        _protocol: &Self::Protocol,
        io: &mut T,
        req: Self::Request,
    ) -> impl std::future::Future<Output = io::Result<()>> + Send
    where
        T: futures::io::AsyncWrite + Unpin + Send,
    {
        async move { write_framed(io, &req.encode()).await }
    }

    fn write_response<T>(
        &mut self,
        _protocol: &Self::Protocol,
        io: &mut T,
        res: Self::Response,
    ) -> impl std::future::Future<Output = io::Result<()>> + Send
    where
        T: futures::io::AsyncWrite + Unpin + Send,
    {
        async move { write_framed(io, &res.encode()).await }
    }
}

async fn read_framed<T: futures::io::AsyncRead + Unpin>(io: &mut T) -> io::Result<Vec<u8>> {
    let mut len_buf = [0u8; 4];
    io.read_exact(&mut len_buf).await?;
    let len = u32::from_le_bytes(len_buf) as usize;
    if len > MAX_MSG_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, Error::TooLarge(len)));
    }
    let mut buf = vec![0u8; len];
    io.read_exact(&mut buf).await?;
    Ok(buf)
}

async fn write_framed<T: futures::io::AsyncWrite + Unpin>(io: &mut T, payload: &[u8]) -> io::Result<()> {
    if payload.len() > MAX_MSG_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            Error::TooLarge(payload.len()),
        ));
    }
    io.write_all(&(payload.len() as u32).to_le_bytes()).await?;
    io.write_all(payload).await?;
    io.flush().await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Behaviour
// ---------------------------------------------------------------------------

#[derive(NetworkBehaviour)]
#[behaviour(out_event = "P2pEvent")]
pub struct P2p {
    rr: request_response::Behaviour<MsgCodec>,
    identify: identify::Behaviour,
    ping: ping::Behaviour,
}

pub enum P2pEvent {
    Rr(request_response::Event<Message, Message>),
    Identify(identify::Event),
    Ping(ping::Event),
}

impl From<request_response::Event<Message, Message>> for P2pEvent {
    fn from(e: request_response::Event<Message, Message>) -> Self {
        P2pEvent::Rr(e)
    }
}

impl From<identify::Event> for P2pEvent {
    fn from(e: identify::Event) -> Self {
        P2pEvent::Identify(e)
    }
}

impl From<ping::Event> for P2pEvent {
    fn from(e: ping::Event) -> Self {
        P2pEvent::Ping(e)
    }
}

// ---------------------------------------------------------------------------
// ---------------------------------------------------------------------------

pub enum Command {
    Dial(Multiaddr),
    RequestInfo(PeerId),
    BroadcastTx(Transaction),
    BroadcastBlock(Vec<u8>),
}

#[derive(Clone)]
pub struct P2pHandle {
    pub local_peer_id: PeerId,
    tx: mpsc::UnboundedSender<Command>,
}

impl P2pHandle {
    pub fn dial(&self, addr: Multiaddr) {
        let _ = self.tx.send(Command::Dial(addr));
    }

    pub fn request_info(&self, peer: PeerId) {
        let _ = self.tx.send(Command::RequestInfo(peer));
    }

    pub fn broadcast_tx(&self, tx: Transaction) {
        let _ = self.tx.send(Command::BroadcastTx(tx));
    }

    pub fn broadcast_block(&self, block_bytes: Vec<u8>) {
        let _ = self.tx.send(Command::BroadcastBlock(block_bytes));
    }
}

// ---------------------------------------------------------------------------
// ---------------------------------------------------------------------------

fn multiaddr_for(listen: SocketAddr) -> Multiaddr {
    let mut addr = Multiaddr::empty();
    match listen.ip() {
        std::net::IpAddr::V4(ip) => addr.push(Protocol::Ip4(ip)),
        std::net::IpAddr::V6(ip) => addr.push(Protocol::Ip6(ip)),
    }
    addr.push(Protocol::Tcp(listen.port()));
    addr
}

pub fn parse_multiaddr(s: &str) -> std::result::Result<Multiaddr, Error> {
    s.parse().map_err(|e| Error::Io(format!("multiaddr {s:?}: {e}")))
}

// ---------------------------------------------------------------------------
// ---------------------------------------------------------------------------

pub fn load_or_create_identity(path: &std::path::Path) -> std::result::Result<identity::Keypair, Error> {
    if let Ok(raw) = std::fs::read(path) {
        let text = String::from_utf8_lossy(&raw);
        let bytes = hex_decode(text.trim())
            .ok_or_else(|| Error::Io(format!("идентичность {}: не hex", path.display())))?;
        identity::Keypair::from_protobuf_encoding(&bytes)
            .map_err(|e| Error::Io(format!("идентичность {}: {e}", path.display())))
    } else {
        let kp = identity::Keypair::generate_ed25519();
        let encoded = kp
            .to_protobuf_encoding()
            .map_err(|e| Error::Io(e.to_string()))?;
        if let Some(dir) = path.parent() {
            if !dir.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(dir);
            }
        }
        std::fs::write(path, hex_encode(&encoded))
            .map_err(|e| Error::Io(format!("запись {}: {e}", path.display())))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        }
        println!("[p2p] создана новая идентичность: {}", path.display());
        Ok(kp)
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        s.push(DIGITS[(b >> 4) as usize] as char);
        s.push(DIGITS[(b & 0xf) as usize] as char);
    }
    s
}

fn hex_decode(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(s.len() / 2);
    let b = s.as_bytes();
    for pair in b.chunks(2) {
        let hi = (pair[0] as char).to_digit(16)? as u8;
        let lo = (pair[1] as char).to_digit(16)? as u8;
        out.push(hi << 4 | lo);
    }
    Some(out)
}

pub fn spawn(
    db: Arc<Db>,
    mempool: Arc<Mutex<Mempool>>,
    keypair: identity::Keypair,
    listen: SocketAddr,
    bootstrap: Vec<Multiaddr>,
) -> std::result::Result<(P2pHandle, impl std::future::Future<Output = ()> + Send), Error> {
    let local_peer_id = PeerId::from_public_key(&keypair.public());
    let (tx, rx) = mpsc::unbounded_channel();
    let handle = P2pHandle { local_peer_id, tx };
    let fut = async move {
        if let Err(e) = run(db, mempool, keypair, listen, bootstrap, rx).await {
            eprintln!("[p2p] остановлен: {e}");
        }
    };
    Ok((handle, fut))
}

const BOOTSTRAP_RETRY: Duration = Duration::from_secs(5);

///
fn dial_opts(addr: Multiaddr) -> DialOpts {
    DialOpts::unknown_peer_id()
        .address(addr)
        .allocate_new_port()
        .build()
}

async fn run(
    db: Arc<Db>,
    mempool: Arc<Mutex<Mempool>>,
    keypair: identity::Keypair,
    listen: SocketAddr,
    bootstrap: Vec<Multiaddr>,
    mut cmds: mpsc::UnboundedReceiver<Command>,
) -> std::result::Result<(), Error> {
    let local_peer_id = PeerId::from_public_key(&keypair.public());
    let listen_addr = multiaddr_for(listen);

    let noise_cfg = noise::Config::new(&keypair).map_err(|e| Error::Io(e.to_string()))?;
    let transport = tcp::tokio::Transport::default()
        .upgrade(Version::V1Lazy)
        .authenticate(noise_cfg)
        .multiplex(yamux::Config::default())
        .timeout(Duration::from_secs(10))
        .boxed();

    let rr = request_response::Behaviour::with_codec(
        MsgCodec,
        [(PROTOCOL.to_string(), ProtocolSupport::Full)],
        request_response::Config::default().with_request_timeout(REQ_TIMEOUT),
    );

    let identify_cfg = identify::Config::new("/obsidian/id/1.0.0".to_string(), keypair.public());
    let identify = identify::Behaviour::new(identify_cfg);

    let ping = ping::Behaviour::new(ping::Config::new());

    let swarm_cfg = swarm::Config::with_tokio_executor()
        .with_idle_connection_timeout(Duration::from_secs(3600));

    let mut swarm = Swarm::new(
        transport,
        P2p { rr, identify, ping },
        local_peer_id,
        swarm_cfg,
    );
    swarm
        .listen_on(listen_addr)
        .map_err(|e| Error::Io(e.to_string()))?;
    println!("[p2p] слушаем, peer-id = {local_peer_id}");

    let mut connected = 0usize;
    // Последняя известная высота цепи каждого пира (для продолжения синка батчами).
    let mut peer_heads: std::collections::HashMap<PeerId, u64> = std::collections::HashMap::new();
    let mut dial_idx = 0usize;
    let mut retry = tokio::time::interval(BOOTSTRAP_RETRY);
    retry.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut info_tick = tokio::time::interval(INFO_REFRESH);
    info_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // Пропускаем первый мгновенный тик, чтобы не спамить сразу после старта.
    info_tick.tick().await;

    loop {
        tokio::select! {
            _ = retry.tick() => {
                if connected == 0 && !bootstrap.is_empty() {
                    let addr = bootstrap[dial_idx % bootstrap.len()].clone();
                    dial_idx = dial_idx.wrapping_add(1);
                    println!("[p2p] bootstrap: подключаемся к {addr}");
                    if let Err(e) = swarm.dial(dial_opts(addr.clone())) {
                        eprintln!("[p2p] dial {addr}: {e}");
                    }
                }
            }
            _ = info_tick.tick() => {
                // Периодический refresh высоты цепи у всех пиров: запускает
                // догрузку батчами, если мы отстали (см. handle_response/Info).
                let peers: Vec<PeerId> = swarm.connected_peers().copied().collect();
                for p in peers {
                    swarm.behaviour_mut().rr.send_request(&p, Message::GetInfo);
                }
            }
            cmd = cmds.recv() => {
                match cmd {
                    None => break,
                    Some(Command::Dial(addr)) => {
                        if let Err(e) = swarm.dial(dial_opts(addr.clone())) {
                            eprintln!("[p2p] dial {addr}: {e}");
                        }
                    }
                    Some(Command::RequestInfo(peer)) => {
                        swarm.behaviour_mut().rr.send_request(&peer, Message::GetInfo);
                    }
                    Some(Command::BroadcastTx(tx)) => {
                        let peers: Vec<PeerId> = swarm.connected_peers().copied().collect();
                        for p in peers {
                            swarm.behaviour_mut().rr.send_request(&p, Message::NewTx(tx.to_bytes()));
                        }
                    }
                    Some(Command::BroadcastBlock(bytes)) => {
                        let peers: Vec<PeerId> = swarm.connected_peers().copied().collect();
                        for p in peers {
                            swarm.behaviour_mut().rr.send_request(&p, Message::NewBlock(bytes.clone()));
                        }
                    }
                }
            }
            event = swarm.select_next_some() => {
                match event {
                    SwarmEvent::ConnectionEstablished { peer_id, endpoint, .. } => {
                        connected += 1;
                        println!("[p2p] соединение с {peer_id}");
                        if matches!(endpoint, ConnectedPoint::Dialer { .. }) {
                            swarm.behaviour_mut().rr.send_request(&peer_id, Message::GetInfo);
                        }
                    }
                    SwarmEvent::ConnectionClosed { peer_id, cause, num_established, .. } => {
                        connected = connected.saturating_sub(1);
                        peer_heads.remove(&peer_id);
                        println!("[p2p] соединение с {peer_id} закрыто (cause={cause:?}, est={num_established})");
                    }
                    SwarmEvent::Behaviour(P2pEvent::Rr(request_response::Event::Message { peer, message, .. })) => {
                        match message {
                            request_response::Message::Request { request, channel, .. } => {
                                let relay = match &request {
                                    Message::NewTx(bytes) => accept_new_tx(&db, &mempool, bytes, peer),
                                    _ => None,
                                };
                                if let Some(resp) = handle_request(&db, &mempool, request) {
                                    let _ = swarm.behaviour_mut().rr.send_response(channel, resp);
                                }
                                if let Some(tx) = relay {
                                    let bytes = tx.to_bytes();
                                    let peers: Vec<PeerId> = swarm.connected_peers().copied().collect();
                                    for p in peers {
                                        if p != peer {
                                            swarm.behaviour_mut().rr.send_request(&p, Message::NewTx(bytes.clone()));
                                        }
                                    }
                                }
                            }
                            request_response::Message::Response { response, .. } => {
                                handle_response(&db, &mempool, &mut swarm, &mut peer_heads, peer, response);
                            }
                        }
                    }
                    SwarmEvent::Behaviour(P2pEvent::Rr(request_response::Event::OutboundFailure { peer, error, .. })) => {
                        eprintln!("[p2p] сбой запроса к {peer}: {error:?}");
                    }
                    SwarmEvent::Behaviour(P2pEvent::Identify(identify::Event::Received { peer_id, info, .. })) => {
                        println!("[p2p] identify {peer_id}: agent={}", info.agent_version);
                    }
                    SwarmEvent::Behaviour(P2pEvent::Identify(_)) => {}
                    SwarmEvent::Behaviour(P2pEvent::Ping(ping_event)) => {
                        if let Err(failure) = ping_event.result {
                            eprintln!("[p2p] ping не прошёл: {peer} ({failure:?}) — разрываем соединение", peer = ping_event.peer);
                            swarm.close_connection(ping_event.connection);
                        }
                    }
                    SwarmEvent::OutgoingConnectionError { peer_id, error, .. } => {
                        eprintln!("[p2p] сбой исходящего соединения {peer_id:?}: {error:?}");
                    }
                    SwarmEvent::IncomingConnectionError { error, .. } => {
                        eprintln!("[p2p] сбой входящего соединения: {error:?}");
                    }
                    SwarmEvent::Behaviour(P2pEvent::Rr(request_response::Event::InboundFailure { .. })) => {}
                    SwarmEvent::Behaviour(P2pEvent::Rr(request_response::Event::ResponseSent { .. })) => {}
                    _ => {}
                }
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// ---------------------------------------------------------------------------

fn accept_new_tx(db: &Db, mempool: &Mutex<Mempool>, bytes: &[u8], peer: PeerId) -> Option<Transaction> {
    let tx = match Transaction::from_bytes(bytes) {
        Ok(tx) => tx,
        Err(e) => {
            eprintln!("[p2p] NewTx от {peer}: ошибка разбора: {e}");
            return None;
        }
    };
    let head = match db.head().ok().flatten() {
        Some(h) => h,
        None => {
            eprintln!("[p2p] NewTx от {peer}: цепь пуста, tx отклонена");
            return None;
        }
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Err(e) = validate_tx(&tx, head.height + 1, now) {
        eprintln!("[p2p] NewTx от {peer} отклонена валидацией: {e}");
        return None;
    }
    for input in &tx.inputs {
        match db.is_key_image_spent(&input.key_image) {
            Ok(true) => {
                eprintln!("[p2p] NewTx от {peer}: key image уже потрачен");
                return None;
            }
            Ok(false) => {}
            Err(e) => {
                eprintln!("[p2p] NewTx от {peer}: is_key_image_spent: {e}");
                return None;
            }
        }
    }
    let mut mp = mempool.lock().unwrap_or_else(|e| e.into_inner());
    match mp.insert(&tx) {
        Ok(()) => {
            println!("[p2p] принята tx от {peer}: {}", hex16(&tx.txid()));
            Some(tx)
        }
        Err(e) => {
            println!("[p2p] NewTx от {peer} не принята mempool: {e}");
            None
        }
    }
}

// ---------------------------------------------------------------------------
// ---------------------------------------------------------------------------

fn handle_request(db: &Db, mempool: &Mutex<Mempool>, req: Message) -> Option<Message> {
    match req {
        Message::GetInfo => {
            let head = db.head().ok().flatten();
            Some(match head {
                Some(h) => Message::Info { height: h.height, head_id: h.id },
                None => Message::Info { height: 0, head_id: [0u8; 32] },
            })
        }
        Message::GetBlocks { start, count } => {
            let head_height = db.head().ok().flatten().map(|h| h.height).unwrap_or(0);
            let end = head_height.min(start.saturating_add(count.saturating_sub(1)));
            let mut blocks = Vec::new();
            for h in start..=end {
                match db.block_at(h) {
                    Ok(Some(b)) => blocks.push(b.to_bytes()),
                    Ok(None) => break,
                    Err(e) => {
                        eprintln!("[p2p] block_at({h}): {e}");
                        break;
                    }
                }
            }
            Some(Message::Blocks(blocks))
        }
        Message::NewBlock(bytes) => {
            match consensus::block::Block::from_bytes(&bytes) {
                Ok(block) => {
                    if let Err(e) = db.apply_block(&block) {
                        eprintln!("[p2p] NewBlock отклонён: {e}");
                    } else {
                        if let Ok(mut mp) = mempool.lock() {
                            mp.remove_txs(&block.txs);
                        }
                    }
                }
                Err(e) => eprintln!("[p2p] NewBlock: ошибка разбора: {e}"),
            }
            None
        }
        Message::GetTx(txid) => match db.get_tx(&txid) {
            Ok(Some(tx)) => Some(Message::Tx(tx.to_bytes())),
            Ok(None) => None,
            Err(e) => {
                eprintln!("[p2p] get_tx: {e}");
                None
            }
        },
        Message::NewTx(_) => {
            None
        }
        Message::Info { .. } | Message::Blocks(_) | Message::Tx(_) => None,
    }
}

// ---------------------------------------------------------------------------
// ---------------------------------------------------------------------------

fn handle_response(
    db: &Db,
    mempool: &Mutex<Mempool>,
    swarm: &mut Swarm<P2p>,
    peer_heads: &mut std::collections::HashMap<PeerId, u64>,
    peer: PeerId,
    resp: Message,
) {
    match resp {
        Message::Info { height, head_id } => {
            peer_heads.insert(peer, height);
            let our = db.head().ok().flatten().map(|h| h.height);
            let our_str = match our {
                Some(h) => h.to_string(),
                None => "нет genesis".to_string(),
            };
            println!("[p2p] {peer}: голова height={height} {} (наша {our_str})", hex16(&head_id));
            let (start, need) = match our {
                Some(h) if height > h => (h + 1, height - h),
                None => (0, height + 1),
                _ => (0, 0),
            };
            if need > 0 {
                let count = need.min(MAX_SYNC_BATCH);
                swarm.behaviour_mut().rr.send_request(
                    &peer,
                    Message::GetBlocks { start, count },
                );
            }
        }
        Message::Blocks(blocks) => {
            let total = blocks.len();
            let mut applied = 0usize;
            for bytes in &blocks {
                match consensus::block::Block::from_bytes(bytes) {
                    Ok(block) => match db.apply_block(&block) {
                        Ok(()) => {
                            applied += 1;
                            if let Ok(mut mp) = mempool.lock() {
                                mp.remove_txs(&block.txs);
                            }
                        }
                        Err(e) => {
                            eprintln!("[p2p] блок отклонён: {e}");
                            break;
                        }
                    },
                    Err(e) => {
                        eprintln!("[p2p] блок: ошибка разбора: {e}");
                        break;
                    }
                }
            }
            println!("[p2p] синхронизация: применено {applied}/{total}");
            // Если после батча мы всё ещё позади известной высоты пира —
            // запрашиваем следующий батч (синк идёт порциями по MAX_SYNC_BATCH).
            // Только если применён хотя бы один блок: иначе при отклонении
            // блока будем вечно перезапрашивать тот же диапазон (повтор
            // сделает периодический GetInfo через INFO_REFRESH).
            if applied > 0 {
                if let Some(&peer_height) = peer_heads.get(&peer) {
                    if let Some(our) = db.head().ok().flatten().map(|h| h.height) {
                        if peer_height > our {
                            let start = our + 1;
                            let count = (peer_height - our).min(MAX_SYNC_BATCH);
                            swarm.behaviour_mut().rr.send_request(
                                &peer,
                                Message::GetBlocks { start, count },
                            );
                        }
                    }
                }
            }
        }
        Message::Tx(bytes) => {
            println!("[p2p] tx от пира: {} байт", bytes.len());
        }
        other => eprintln!("[p2p] неожиданный ответ: {other:?}"),
    }
}

fn hex16(bytes: &[u8; 32]) -> String {
    bytes.iter().take(8).map(|b| format!("{b:02x}")).collect()
}