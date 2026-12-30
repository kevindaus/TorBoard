use crate::{
    Command, Connection, Incoming, Options, Protocol, Sender, Verdict,
    codec::{self, Bytes},
    door::Door,
    home_of,
};
use anyhow::{Result, anyhow};
use futures::{StreamExt, stream::FuturesUnordered};
use libp2p::{
    Multiaddr, PeerId, StreamProtocol, Swarm, SwarmBuilder,
    connection_limits::{self, ConnectionLimits},
    dcutr, gossipsub, identify,
    identity::Keypair,
    kad, mdns,
    multiaddr::Protocol as Part,
    noise, relay,
    request_response::{self, OutboundRequestId, ProtocolSupport, ResponseChannel},
    swarm::{self, ConnectionId, NetworkBehaviour, SwarmEvent, behaviour::toggle::Toggle, dial_opts::DialOpts},
    tcp, yamux,
};
use std::{
    collections::{HashMap, HashSet},
    future::Future,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    pin::Pin,
    time::Duration,
};
use tokio::sync::{mpsc, oneshot};

const NAME: &str = "/torboard/1";
const KAD: StreamProtocol = StreamProtocol::new("/torboard/kad/1");
/// Relays to stay reachable through, for a peer behind a home router.
const MAX_RELAYS: usize = 2;
/// Connections others may have open to this peer.
const MAX_INCOMING: usize = 256;
/// From here on, a new one takes the place of another. The difference leaves
/// room for several that arrive before one has closed.
const CROWDED: usize = 192;
/// Connections one home may have open to this peer, or be opening.
const MAX_FROM_ONE_HOME: usize = 16;
/// Members of each community to stay connected to. With fewer, posts would
/// stop when the one that introduced everybody goes offline.
const MEMBERS_WANTED: usize = 6;
/// Communities another peer may say it follows. What it says is kept in memory.
const MAX_FOLLOWED: usize = 1000;
/// How long a relayed connection stays after a direct one replaced it, so that
/// what is under way on it can finish.
const RELAYED_STAYS: Duration = Duration::from_secs(10);
/// Longest wait for connections to close when stopping.
const GOODBYE: Duration = Duration::from_secs(1);

use behaviour::{Behaviour, BehaviourEvent};

/// On its own so that a warning about generated code can be silenced.
#[allow(unreachable_code)]
mod behaviour {
    use super::*;

    #[derive(NetworkBehaviour)]
    pub struct Behaviour {
        pub door: Door,
        pub limits: connection_limits::Behaviour,
        pub identify: identify::Behaviour,
        pub kad: kad::Behaviour<kad::store::MemoryStore>,
        pub gossip: Gossip,
        pub card: request_response::Behaviour<Bytes>,
        pub sync: request_response::Behaviour<Bytes>,
        pub fetch: request_response::Behaviour<Bytes>,
        pub relay_server: Toggle<relay::Behaviour>,
        pub relay_client: relay::client::Behaviour,
        pub dcutr: dcutr::Behaviour,
        pub mdns: Toggle<mdns::tokio::Behaviour>,
    }
}

type Gossip = gossipsub::Behaviour<
    gossipsub::IdentityTransform,
    gossipsub::MaxCountSubscriptionFilter<gossipsub::AllowAllSubscriptionFilter>,
>;

/// Work that finished outside the network loop.
enum Done {
    Replaced(PeerId),
    Answer(Protocol, ResponseChannel<Vec<u8>>, Option<Vec<u8>>),
    Judged(gossipsub::MessageId, PeerId, Verdict),
}

pub struct Driver {
    swarm: Swarm<Behaviour>,
    commands: mpsc::Receiver<Command>,
    incoming: mpsc::Sender<Incoming>,
    public: bool,
    /// Keep this computer's own addresses to itself.
    hides_addresses: bool,
    requests: HashMap<OutboundRequestKey, oneshot::Sender<Result<Vec<u8>>>>,
    dials: HashMap<ConnectionId, oneshot::Sender<Result<()>>>,
    lookups: HashMap<kad::QueryId, (HashSet<PeerId>, oneshot::Sender<Vec<PeerId>>)>,
    /// Searches for more members to connect to, and how many are still wanted.
    meetings: HashMap<kad::QueryId, usize>,
    connections: HashMap<ConnectionId, Connection>,
    /// The connections that others opened.
    visitors: HashSet<ConnectionId>,
    relays: HashSet<PeerId>,
    advertised: HashSet<Vec<u8>>,
    /// The listings others hold are missing or out of date.
    listings_stale: bool,
    outside: FuturesUnordered<Pin<Box<dyn Future<Output = Done> + Send>>>,
}

type OutboundRequestKey = (Protocol, OutboundRequestId);

fn requests(protocol: StreamProtocol, seconds: u64) -> request_response::Behaviour<Bytes> {
    let config = request_response::Config::default().with_request_timeout(Duration::from_secs(seconds));
    request_response::Behaviour::with_codec(Bytes, [(protocol, ProtocolSupport::Full)], config)
}

fn is_relayed(address: &Multiaddr) -> bool {
    address.iter().any(|part| part == Part::P2pCircuit)
}

pub(crate) fn ip_of(address: &Multiaddr) -> Option<IpAddr> {
    address.iter().find_map(|part| match part {
        Part::Ip4(ip) => Some(ip.into()),
        Part::Ip6(ip) => Some(ip.into()),
        _ => None,
    })
}

/// Homes that are close to each other on the internet, and so more likely to
/// have the same owner.
fn neighbourhood(ip: IpAddr) -> IpAddr {
    match home_of(ip) {
        IpAddr::V4(ip) => Ipv4Addr::from_bits(ip.to_bits() >> 16 << 16).into(),
        IpAddr::V6(ip) => Ipv6Addr::from_bits(ip.to_bits() >> 96 << 96).into(),
    }
}

/// The newest connection from the most crowded home, or among equal ones the
/// most crowded neighbourhood. Relayed ones count as one home, since nothing
/// more is known about them, but only a quarter: many may be honest.
fn most_crowded<Id: Ord + Copy>(places: &[(Id, Option<IpAddr>)]) -> Option<Id> {
    let mut homes = HashMap::<_, usize>::new();
    let mut neighbourhoods = HashMap::<_, usize>::new();
    for (_, ip) in places {
        *homes.entry(ip.map(home_of)).or_default() += 1;
        *neighbourhoods.entry(ip.map(neighbourhood)).or_default() += 1;
    }
    let share = |ip: Option<IpAddr>, count: usize| if ip.is_some() { count } else { count.div_ceil(4) };
    let crowd =
        |ip: Option<IpAddr>| (share(ip, homes[&ip.map(home_of)]), share(ip, neighbourhoods[&ip.map(neighbourhood)]));
    places.iter().max_by_key(|(id, ip)| (crowd(*ip), *id)).map(|(id, _)| *id)
}

/// The library's defaults expect a steady stream of messages and lower the score
/// of members of a quiet community. Here only broken messages count, and a
/// sender of about five in a minute is ignored for a while.
fn topic_scoring() -> gossipsub::TopicScoreParams {
    gossipsub::TopicScoreParams {
        time_in_mesh_weight: 0.0,
        first_message_deliveries_weight: 0.0,
        mesh_message_deliveries_weight: 0.0,
        mesh_failure_penalty_weight: 0.0,
        invalid_message_deliveries_weight: -10.0,
        invalid_message_deliveries_decay: 0.995,
        ..Default::default()
    }
}

fn swarm_config(config: swarm::Config) -> swarm::Config {
    config.with_idle_connection_timeout(Duration::from_secs(5 * 60))
}

fn behaviour(
    key: &Keypair,
    relay_client: relay::client::Behaviour,
    options: &Options,
) -> Result<Behaviour, Box<dyn std::error::Error + Send + Sync>> {
    let me = key.public().to_peer_id();
    let public = !options.public.is_empty();

    let mut kad_config = kad::Config::new(KAD);
    kad_config.set_query_timeout(Duration::from_secs(20));
    let mut kad = kad::Behaviour::with_config(me, kad::store::MemoryStore::new(me), kad_config);
    // Only peers that others can reach should hold the shared index.
    kad.set_mode(Some(if public { kad::Mode::Server } else { kad::Mode::Client }));

    // Messages carry no sender. Records are signed by their author,
    // and naming the network peer too would tie it to the account.
    let gossip_config = gossipsub::ConfigBuilder::default()
        .validation_mode(gossipsub::ValidationMode::Anonymous)
        .validate_messages()
        .message_id_fn(|m| gossipsub::MessageId::from(torboard_core::id::sha256(&m.data).0.to_vec()))
        .max_transmit_size(64 * 1024)
        .build()?;
    let filter = gossipsub::MaxCountSubscriptionFilter {
        filter: gossipsub::AllowAllSubscriptionFilter {},
        max_subscribed_topics: MAX_FOLLOWED,
        max_subscriptions_per_request: MAX_FOLLOWED,
    };
    let mut gossip =
        Gossip::new_with_subscription_filter(gossipsub::MessageAuthenticity::Anonymous, gossip_config, filter)?;
    gossip.with_peer_score(Default::default(), Default::default())?;

    let relay_config = relay::Config {
        max_circuit_bytes: 8 * 1024 * 1024,
        max_circuit_duration: Duration::from_secs(10 * 60),
        // Most are only held for the seconds it takes to connect directly.
        max_circuits: 128,
        max_circuits_per_peer: 8,
        ..Default::default()
    };
    let limits = ConnectionLimits::default()
        .with_max_pending_incoming(Some(MAX_INCOMING as u32))
        .with_max_established_incoming(Some(MAX_INCOMING as u32))
        .with_max_established_per_peer(Some(4));
    Ok(Behaviour {
        door: Door::new(MAX_FROM_ONE_HOME),
        limits: connection_limits::Behaviour::new(limits),
        identify: identify::Behaviour::new(
            identify::Config::new(NAME.into(), key.public())
                // The computer's other addresses include the one the owner hides.
                .with_hide_listen_addrs(options.device.is_some()),
        ),
        kad,
        gossip,
        card: requests(codec::CARD, 10),
        sync: requests(codec::SYNC, 20),
        fetch: requests(codec::FETCH, 60),
        relay_server: public.then(|| relay::Behaviour::new(me, relay_config)).into(),
        relay_client,
        dcutr: dcutr::Behaviour::new(me),
        mdns: (options.local_discovery && options.device.is_none())
            .then(|| mdns::tokio::Behaviour::new(Default::default(), me))
            .transpose()?
            .into(),
    })
}

impl Driver {
    pub fn new(
        key: Keypair,
        options: Options,
        commands: mpsc::Receiver<Command>,
        incoming: mpsc::Sender<Incoming>,
    ) -> Result<Self> {
        let public = !options.public.is_empty();
        let builder = SwarmBuilder::with_existing_identity(key).with_tokio();
        // Dials to TCP addresses other peers claim would escape the device, so
        // TCP is left out completely rather than just not listened on.
        let mut swarm = if let Some(device) = &options.device {
            builder
                .with_quic_config(|mut config| {
                    config.bind_device = Some(device.clone());
                    config
                })
                .with_relay_client(noise::Config::new, yamux::Config::default)?
                .with_behaviour(|key, relay_client| behaviour(key, relay_client, &options))?
                .with_swarm_config(swarm_config)
                .build()
        } else {
            builder
                .with_tcp(tcp::Config::default().nodelay(true), noise::Config::new, yamux::Config::default)?
                .with_quic()
                .with_relay_client(noise::Config::new, yamux::Config::default)?
                .with_behaviour(|key, relay_client| behaviour(key, relay_client, &options))?
                .with_swarm_config(swarm_config)
                .build()
        };
        for address in options.listen {
            swarm.listen_on(address)?;
        }
        for address in options.public {
            swarm.add_external_address(address);
        }
        Ok(Self {
            swarm,
            commands,
            incoming,
            public,
            hides_addresses: options.device.is_some(),
            requests: HashMap::new(),
            dials: HashMap::new(),
            lookups: HashMap::new(),
            meetings: HashMap::new(),
            connections: HashMap::new(),
            visitors: HashSet::new(),
            relays: HashSet::new(),
            advertised: HashSet::new(),
            listings_stale: false,
            outside: FuturesUnordered::new(),
        })
    }

    pub async fn run(mut self) {
        let mut refresh = tokio::time::interval(Duration::from_secs(5 * 60));
        let mut soon = tokio::time::interval(Duration::from_secs(2));
        loop {
            tokio::select! {
                command = self.commands.recv() => match command {
                    Some(Command::Stop(done)) => {
                        self.say_goodbye().await;
                        drop(self);
                        _ = done.send(());
                        return;
                    }
                    Some(command) => self.command(command),
                    None => return,
                },
                event = self.swarm.select_next_some() => self.event(event),
                Some(done) = self.outside.next() => self.done(done),
                _ = refresh.tick() => {
                    // Fails until the first peer is known.
                    _ = self.swarm.behaviour_mut().kad.bootstrap();
                    self.listings_stale = true;
                }
                _ = soon.tick(), if self.listings_stale => self.advertise_all(),
            }
        }
    }

    /// Without this, others only notice after a while that this peer is gone.
    async fn say_goodbye(&mut self) {
        let peers: Vec<_> = self.swarm.connected_peers().copied().collect();
        for peer in peers {
            _ = self.swarm.disconnect_peer_id(peer);
        }
        let closed = async {
            while self.swarm.network_info().num_peers() > 0 {
                self.swarm.select_next_some().await;
            }
        };
        _ = tokio::time::timeout(GOODBYE, closed).await;
    }

    fn requests_for(&mut self, protocol: Protocol) -> &mut request_response::Behaviour<Bytes> {
        let behaviour = self.swarm.behaviour_mut();
        match protocol {
            Protocol::Card => &mut behaviour.card,
            Protocol::Sync => &mut behaviour.sync,
            Protocol::Fetch => &mut behaviour.fetch,
        }
    }

    fn command(&mut self, command: Command) {
        match command {
            Command::Stop(_) => unreachable!("handled by the loop"),
            Command::Dial(address, reply) => {
                let options = DialOpts::from(address);
                let id = options.connection_id();
                match self.swarm.dial(options) {
                    Ok(()) => _ = self.dials.insert(id, reply),
                    Err(error) => _ = reply.send(Err(error.into())),
                }
            }
            Command::Request { to, protocol, bytes, reply } => {
                let id = self.requests_for(protocol).send_request(&to, bytes);
                self.requests.insert((protocol, id), reply);
            }
            Command::Join(topic) => {
                let topic = gossipsub::IdentTopic::new(topic);
                let gossip = &mut self.swarm.behaviour_mut().gossip;
                if let Err(error) = gossip.set_topic_params(topic.clone(), topic_scoring()) {
                    tracing::warn!(%error, "could not set up scoring");
                }
                if let Err(error) = gossip.subscribe(&topic) {
                    tracing::warn!(%error, "could not join a topic");
                }
            }
            Command::Publish { topic, bytes, reply } => {
                let topic = gossipsub::IdentTopic::new(topic);
                let sent = self.swarm.behaviour_mut().gossip.publish(topic, bytes);
                _ = reply.send(sent.inspect_err(|error| tracing::debug!(%error, "not published")).is_ok());
            }
            Command::Advertise(key) => {
                self.advertised.insert(key);
                self.listings_stale = true;
            }
            Command::Withdraw(key) => {
                self.advertised.remove(&key);
                self.swarm.behaviour_mut().kad.stop_providing(&key.into());
            }
            Command::Find(key, reply) => {
                let id = self.swarm.behaviour_mut().kad.get_providers(key.into());
                self.lookups.insert(id, (HashSet::new(), reply));
            }
            Command::Meet { topic, key } => {
                let topic = gossipsub::IdentTopic::new(topic).hash();
                let gossip = &self.swarm.behaviour().gossip;
                let connected = gossip.all_peers().filter(|(_, topics)| topics.contains(&&topic)).count();
                if connected < MEMBERS_WANTED {
                    let id = self.swarm.behaviour_mut().kad.get_providers(key.into());
                    self.meetings.insert(id, MEMBERS_WANTED - connected);
                }
            }
            Command::Connections(reply) => _ = reply.send(self.connections.values().cloned().collect()),
            Command::Addresses(reply) => {
                let me = *self.swarm.local_peer_id();
                let own = self.swarm.listeners().filter(|a| !self.hides_addresses || is_relayed(a));
                let all: HashSet<_> = self.swarm.external_addresses().chain(own).cloned().collect();
                let named = |a: Multiaddr| a.with_p2p(me).unwrap_or_else(|a| a);
                _ = reply.send(all.into_iter().map(named).collect());
            }
        }
    }

    /// Listings carry this peer's addresses, so they are sent again whenever
    /// those change or more peers can hold them.
    fn advertise_all(&mut self) {
        self.listings_stale = false;
        for key in &self.advertised {
            if let Err(error) = self.swarm.behaviour_mut().kad.start_providing(key.clone().into()) {
                tracing::warn!(%error, "could not advertise");
            }
        }
    }

    fn done(&mut self, done: Done) {
        match done {
            Done::Replaced(peer) => {
                if self.connections.values().any(|c| c.peer == peer && !c.relayed) {
                    let relayed =
                        self.connections.iter().filter(|(_, c)| c.peer == peer && c.relayed).map(|(id, _)| *id);
                    for id in relayed.collect::<Vec<_>>() {
                        self.swarm.close_connection(id);
                    }
                }
            }
            Done::Answer(protocol, channel, Some(bytes)) => {
                _ = self.requests_for(protocol).send_response(channel, bytes);
            }
            Done::Answer(_, _, None) => {}
            Done::Judged(id, from, verdict) => {
                let verdict = match verdict {
                    Verdict::Accept => gossipsub::MessageAcceptance::Accept,
                    Verdict::Ignore => gossipsub::MessageAcceptance::Ignore,
                    Verdict::Reject => gossipsub::MessageAcceptance::Reject,
                };
                self.swarm.behaviour_mut().gossip.report_message_validation_result(&id, &from, verdict);
            }
        }
    }

    fn event(&mut self, event: SwarmEvent<BehaviourEvent>) {
        match event {
            SwarmEvent::ConnectionEstablished { peer_id, connection_id, endpoint, .. } => {
                let address = endpoint.get_remote_address().clone();
                let relayed = endpoint.is_relayed();
                tracing::info!(peer = %peer_id, %address, relayed, "connected");
                let ip = if relayed { None } else { ip_of(&address) };
                if let Some(home) = ip.map(home_of).filter(|_| endpoint.is_listener()) {
                    let open = self.connections.values().filter(|c| c.ip.map(home_of) == Some(home)).count();
                    if open >= MAX_FROM_ONE_HOME {
                        tracing::debug!(%address, "too many connections from one place");
                        self.swarm.close_connection(connection_id);
                        return;
                    }
                }
                let first = !self.connections.values().any(|c| c.peer == peer_id);
                self.connections.insert(connection_id, Connection { peer: peer_id, ip, address, relayed });
                if endpoint.is_listener() {
                    self.make_room();
                    self.visitors.insert(connection_id);
                }
                if let Some(reply) = self.dials.remove(&connection_id) {
                    _ = reply.send(Ok(()));
                }
                if first {
                    self.pass_on(Incoming::Connected(Sender { peer: peer_id, ip }));
                }
            }
            SwarmEvent::ConnectionClosed { connection_id, peer_id, num_established, .. } => {
                self.connections.remove(&connection_id);
                self.visitors.remove(&connection_id);
                if num_established == 0 {
                    self.relays.remove(&peer_id);
                }
            }
            SwarmEvent::OutgoingConnectionError { connection_id, error, .. } => {
                tracing::debug!(%error, "could not connect");
                if let Some(reply) = self.dials.remove(&connection_id) {
                    _ = reply.send(Err(error.into()));
                }
            }
            SwarmEvent::NewListenAddr { address, .. } => tracing::info!(%address, "listening"),
            SwarmEvent::ExternalAddrConfirmed { address } => {
                tracing::info!(%address, "reachable");
                self.listings_stale = true;
            }
            SwarmEvent::Behaviour(event) => self.behaviour_event(event),
            _ => {}
        }
    }

    /// Somebody with many computers could otherwise take every place and keep
    /// all others out. Closes the newest connection from wherever most come
    /// from, so members who have been here for long keep theirs.
    fn make_room(&mut self) {
        if self.visitors.len() < CROWDED {
            return;
        }
        let places: Vec<_> = self.visitors.iter().map(|id| (*id, self.connections[id].ip)).collect();
        if let Some(id) = most_crowded(&places) {
            tracing::info!(peer = %self.connections[&id].peer, "closed a connection to make room");
            // Forgotten at once, so the next newcomer does not pick it again.
            self.visitors.remove(&id);
            self.swarm.close_connection(id);
        }
    }

    fn behaviour_event(&mut self, event: BehaviourEvent) {
        match event {
            BehaviourEvent::Identify(identify::Event::Received { peer_id, info, .. }) => self.identified(peer_id, info),
            BehaviourEvent::Identify(event) => tracing::debug!(?event, "identify"),
            BehaviourEvent::Card(event) => self.request_event(Protocol::Card, event),
            BehaviourEvent::Sync(event) => self.request_event(Protocol::Sync, event),
            BehaviourEvent::Fetch(event) => self.request_event(Protocol::Fetch, event),
            BehaviourEvent::Gossip(gossipsub::Event::Message { propagation_source, message_id, message }) => {
                let (verdict, judged) = oneshot::channel();
                self.outside.push(Box::pin(async move {
                    let verdict = judged.await.unwrap_or(Verdict::Ignore);
                    Done::Judged(message_id, propagation_source, verdict)
                }));
                let from = self.sender(propagation_source);
                self.pass_on(Incoming::Message {
                    from,
                    topic: message.topic.into_string(),
                    bytes: message.data,
                    verdict,
                });
            }
            BehaviourEvent::Kad(kad::Event::OutboundQueryProgressed {
                id,
                result: kad::QueryResult::GetProviders(result),
                step,
                ..
            }) => {
                let me = *self.swarm.local_peer_id();
                // Their addresses are only known while the search goes on.
                if let (Some(wanted), Ok(kad::GetProvidersOk::FoundProviders { providers, .. })) =
                    (self.meetings.get_mut(&id), &result)
                {
                    tracing::debug!(found = providers.len(), wanted, "looked for more members");
                    for peer in providers.iter().filter(|p| **p != me) {
                        if *wanted == 0 || self.swarm.is_connected(peer) {
                            continue;
                        }
                        match self.swarm.dial(*peer) {
                            Ok(()) => *wanted -= 1,
                            Err(error) => tracing::debug!(%peer, %error, "could not connect to a member"),
                        }
                    }
                }
                if step.last {
                    self.meetings.remove(&id);
                }
                if let (Some((found, _)), Ok(kad::GetProvidersOk::FoundProviders { providers, .. })) =
                    (self.lookups.get_mut(&id), result)
                {
                    found.extend(providers.into_iter().filter(|p| *p != me));
                }
                if step.last
                    && let Some((found, reply)) = self.lookups.remove(&id)
                {
                    _ = reply.send(found.into_iter().collect());
                }
            }
            BehaviourEvent::Kad(kad::Event::RoutingUpdated { is_new_peer: true, .. }) => self.listings_stale = true,
            BehaviourEvent::Mdns(mdns::Event::Discovered(found)) => {
                for (peer, address) in found {
                    if !self.swarm.is_connected(&peer) {
                        _ = self.swarm.dial(address);
                    }
                }
            }
            BehaviourEvent::Dcutr(event) => match event.result {
                Ok(_) => {
                    let peer = event.remote_peer_id;
                    tracing::info!(%peer, "direct connection made through the router");
                    self.outside.push(Box::pin(async move {
                        tokio::time::sleep(RELAYED_STAYS).await;
                        Done::Replaced(peer)
                    }));
                    self.pass_on(Incoming::Direct(event.remote_peer_id));
                }
                Err(error) => tracing::info!(peer = %event.remote_peer_id, %error, "no direct connection"),
            },
            BehaviourEvent::RelayClient(event) => tracing::debug!(?event, "relay"),
            _ => {}
        }
    }

    fn identified(&mut self, peer: PeerId, info: identify::Info) {
        if !info.protocols.contains(&KAD) && !info.protocols.contains(&relay::HOP_PROTOCOL_NAME) {
            return;
        }
        // Only addresses the peer claims, so a wrong one costs a failed attempt.
        for address in info.listen_addrs.iter().filter(|a| !is_relayed(a)) {
            self.swarm.behaviour_mut().kad.add_address(&peer, address.clone());
        }
        if !info.protocols.contains(&relay::HOP_PROTOCOL_NAME) || self.public || self.relays.len() >= MAX_RELAYS {
            return;
        }
        let Some(address) = self.connections.values().find(|c| c.peer == peer && !c.relayed).map(|c| c.address.clone())
        else {
            return;
        };
        if self.relays.insert(peer) {
            let address = address.with_p2p(peer).unwrap_or_else(|a| a).with(Part::P2pCircuit);
            tracing::info!(%address, "asking to be reachable through a relay");
            if let Err(error) = self.swarm.listen_on(address) {
                tracing::warn!(%error, "relay refused");
                self.relays.remove(&peer);
            }
        }
    }

    fn request_event(&mut self, protocol: Protocol, event: request_response::Event<Vec<u8>, Vec<u8>>) {
        match event {
            request_response::Event::Message { peer, message, .. } => match message {
                request_response::Message::Request { request, channel, .. } => {
                    let (reply, answer) = oneshot::channel();
                    self.outside.push(Box::pin(async move { Done::Answer(protocol, channel, answer.await.ok()) }));
                    self.pass_on(Incoming::Request { from: self.sender(peer), protocol, bytes: request, reply });
                }
                request_response::Message::Response { request_id, response } => {
                    if let Some(reply) = self.requests.remove(&(protocol, request_id)) {
                        _ = reply.send(Ok(response));
                    }
                }
            },
            request_response::Event::OutboundFailure { request_id, error, .. } => {
                if let Some(reply) = self.requests.remove(&(protocol, request_id)) {
                    _ = reply.send(Err(anyhow!(error)));
                }
            }
            _ => {}
        }
    }

    /// Goes by a direct connection if there is one.
    fn sender(&self, peer: PeerId) -> Sender {
        Sender { peer, ip: self.connections.values().filter(|c| c.peer == peer).find_map(|c| c.ip) }
    }

    /// Never waits. When the application falls behind, new work is refused
    /// instead of piling up.
    fn pass_on(&self, incoming: Incoming) {
        if self.incoming.try_send(incoming).is_err() {
            tracing::warn!("too busy, dropped a message");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places(ips: &[&str]) -> Vec<(usize, Option<IpAddr>)> {
        ips.iter().map(|ip| ip.parse().ok()).enumerate().collect()
    }

    #[test]
    fn the_crowd_makes_room_first() {
        let chosen = |ips: &[&str]| most_crowded(&places(ips));
        assert_eq!(chosen(&[]), None);
        // Most from one home, and the newest of those.
        assert_eq!(chosen(&["10.0.0.1", "10.0.0.2", "10.0.0.2", "10.0.0.3"]), Some(2));
        // Equal homes, but two are close to each other.
        assert_eq!(chosen(&["10.1.0.1", "10.2.0.1", "10.2.7.1", "10.3.0.1"]), Some(2));
        // One IPv6 home can use many addresses.
        assert_eq!(chosen(&["2001:db8::1", "2001:db8::2", "10.0.0.1"]), Some(1));
        // Four relayed ones weigh as much as one that is not.
        assert_eq!(chosen(&["10.0.0.1", "10.0.0.1", "relay", "relay", "relay", "relay"]), Some(1));
        assert_eq!(chosen(&["10.0.0.1", "relay", "relay", "relay", "relay", "relay"]), Some(5));
    }
}
